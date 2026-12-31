//! The first answers on either side of a change of login.
#![cfg(all(
    target_vendor = "apple",
    exact_wall_clock,
    exact_bundle_version,
    exact_page
))]
mod support;
use exact_apple_account_origin::{
    exact_account_view_free, exact_account_view_live_clock, exact_account_view_refresh_wall_clock,
    AccountOrigin, Startup,
};
use exact_engine_api::{Answered, Engine as _, Event, Question, Verdict};
use exact_plan::Value;
use support::*;

fn clock_world() -> World {
    World::local().with(true, &[
        ("  epochAtZero: number,", "  timeZone: string,\n  locale: string,\n  firstDayOfWeek: number,\n"),
        ("type Clock =", "type Build = { version: string, buildNumber: string }\n"),
        ("  resource wall =", "  resource binary = exactDelivery() as shape Build\n"),
        ("      if !signedIn && !pending", "      text binary.version + binary.buildNumber + wall.timeZone + wall.locale + wall.firstDayOfWeek.toString()\n"),
    ])
}

#[test]
fn activation_ignores_elapsed_time_between_device_samples() {
    let world = clock_world();
    let mut device = world.launch(Startup::Active);
    let origin = device.engine().wall_time().epoch_at_zero;
    assert!(origin > 0.);
    device.engine().set_wall_clock(|facts| {
        let (epoch, offset) = exact_apple_session::wall_clock(facts)?;
        Ok((epoch + 86_400_000., offset))
    });
    let view = unsafe { AccountOrigin::view(std::ptr::NonNull::from(&mut device.origin)) };
    let wakes = device.signal.count();
    unsafe {
        assert_eq!(exact_account_view_refresh_wall_clock(view, false), 0);
        assert_eq!(exact_account_view_refresh_wall_clock(view, false), 0);
        exact_account_view_free(view);
    }
    assert_eq!(device.signal.count(), wakes);
    assert_eq!(device.engine().wall_time().epoch_at_zero, origin);
}

fn queue_draft(host: &mut Host, text: &str) {
    let Ok(Answered::Node(Some(node))) = host.engine().sync(Question::Find {
        test_id: "draft".into(),
    }) else {
        panic!("the draft field is missing");
    };
    let edit = Event::Text {
        node,
        text: text.into(),
    };
    assert_eq!(host.engine().post(edit), Verdict::Queued);
}

fn notify(host: &mut Host) -> i32 {
    unsafe {
        let view = AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin));
        let changed = exact_account_view_refresh_wall_clock(view, true);
        exact_account_view_free(view);
        changed
    }
}

#[test]
fn a_clock_notification_without_a_timer_uses_the_host_clock() {
    const EPOCH: f64 = 1_700_000_000_000.;
    let world = clock_world();
    let mut host = world.launch(Startup::Active);
    host.sign_in("acct-a");
    extern "C" fn uptime() -> f64 {
        exact_apple_session::running_ms()
    }
    unsafe {
        let view = AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin));
        assert!(exact_account_view_live_clock(view, uptime));
        exact_account_view_free(view);
    }
    host.engine().set_wall_clock(|facts| {
        facts.time_zone = "America/Chicago".into();
        facts.locale = "en-US".into();
        facts.format_locale = "en-US".into();
        Ok((EPOCH - 86_400_000., -360.))
    });
    assert_eq!(notify(&mut host), 1);
    host.engine().set_wall_clock(|facts| {
        facts.time_zone = "Europe/Berlin".into();
        facts.locale = "de-DE".into();
        facts.format_locale = "de-DE".into();
        Ok((EPOCH, 60.))
    });
    let before = host.engine().sample_elapsed();
    assert_eq!(notify(&mut host), 1);
    let origin = host.engine().wall_time().epoch_at_zero;
    let elapsed = EPOCH - origin;
    let after = host.engine().sample_elapsed();
    assert_eq!(
        host.engine().resource("wall"),
        Some(&Value::record(vec![
            Value::str("Europe/Berlin"),
            Value::str("de-DE"),
            Value::Number(1.),
            Value::Number(origin)
        ]))
    );
    // Subtracting Unix milliseconds can round by a fraction of a millisecond.
    assert!(
        after > before && (before - 0.001..=after + 0.001).contains(&elapsed),
        "elapsed {elapsed} outside {before}..={after}"
    );
}

#[test]
fn a_clock_notification_samples_elapsed_time_after_pending_input() {
    const START: f64 = 1_700_000_000_000.;
    const NEXT_DAY: f64 = START + 86_400_000.;
    const ELAPSED: f64 = 3_600_080.;
    let world = World::local();
    let mut launch = world.launching();
    launch.product.prepare = |engine| engine.set_wall_clock(|_| Ok((START, 0.)));
    let mut host = world.launch_with(Startup::Active, launch);
    host.sign_in("acct-a");
    let clock = |epoch| Value::record(vec![Value::Number(epoch)]);
    assert_eq!(host.engine().resource("wall"), Some(&clock(START)));

    // The edit starts an hour after launch and takes 80 ms before the wall reading.
    queue_draft(&mut host, "2027-01-03");
    let mut now = 3_600_000.;
    let elapsed = move || std::mem::replace(&mut now, ELAPSED);
    assert_eq!(
        host.engine().live_clock(Box::new(elapsed)),
        Verdict::Accepted
    );
    host.engine()
        .set_wall_clock(|_| Ok((NEXT_DAY + ELAPSED, 0.)));
    assert_eq!(notify(&mut host), 1);
    assert_eq!(host.engine().resource("wall"), Some(&clock(NEXT_DAY)));
    let wakes = host.signal.count();
    assert_eq!(notify(&mut host), 0);
    assert_eq!(host.signal.count(), wakes);
    host.settle();
    assert_eq!(host.draft(), "2027-01-03");
}

#[test]
fn the_clock_and_bundle_reach_every_mount() {
    let world = clock_world();
    let mut launch = world.launching();
    launch.product.prepare = |engine| {
        engine.set_wall_clock(|facts| {
            facts.time_zone = "Asia/Tokyo".into();
            facts.locale = "en-US".into();
            facts.format_locale = "en-US-u-fw-mon".into();
            Ok((1700000000000., 540.))
        })
    };
    let monday = launch.product.prepare;
    launch.product.delivery.version = "2.7.1".into();
    launch.product.delivery.build_number = "427".into();
    let mut host = world.launch_with(Startup::Active, launch);
    for account in [None, Some("acct-a"), Some("acct-b")] {
        if let Some(id) = account {
            host.sign_in(id);
            assert_eq!(host.account().1, id);
        }
        assert_eq!(
            host.engine().resource("binary"),
            Some(&Value::record(vec![Value::str("2.7.1"), Value::str("427")]))
        );
        let clock = |locale: &str, day| {
            Value::record(vec![
                Value::str("Asia/Tokyo"),
                Value::str(locale),
                Value::Number(day),
                Value::Number(1700000000000.),
            ])
        };
        assert_eq!(host.engine().resource("wall"), Some(&clock("en-US", 1.)));
        if let Some(id) = account {
            host.type_draft("2027-01-03");
            host.engine().set_wall_clock(|facts| {
                facts.locale = "en-US".into();
                facts.format_locale = "en-US".into();
                Ok((1700000000000., 540.))
            });
            activate(&mut host);
            assert_eq!(host.engine().resource("wall"), Some(&clock("en-US", 7.)));
            let locale = if id == "acct-a" {
                host.engine().set_wall_clock(|facts| {
                    facts.locale = "de-DE".into();
                    facts.format_locale = "de-DE".into();
                    Ok((1700000000000., 540.))
                });
                "de-DE"
            } else {
                monday(host.engine());
                "en-US"
            };
            activate(&mut host);
            assert_eq!(host.engine().resource("wall"), Some(&clock(locale, 1.)));
            assert_eq!(host.draft(), "2027-01-03");
            host.engine().set_wall_clock(|_| Err("clock unavailable"));
            queue_draft(&mut host, "2027-01-04");
            let view = unsafe { AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin)) };
            let wakes = host.signal.count();
            unsafe {
                assert_eq!(exact_account_view_refresh_wall_clock(view, false), -1);
                exact_account_view_free(view);
            }
            assert!(host.signal.count() > wakes);
            host.settle();
            assert_eq!(host.draft(), "2027-01-04");
            host.press("sign-out");
        }
    }
}

fn activate(host: &mut Host) {
    // The view borrows this mount until freed, before the host pumps again.
    unsafe {
        let view = AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin));
        assert_eq!(exact_account_view_refresh_wall_clock(view, false), 1);
        let wakes = host.signal.count();
        assert_eq!(exact_account_view_refresh_wall_clock(view, false), 0);
        assert_eq!(host.signal.count(), wakes);
        exact_account_view_free(view);
    }
    host.settle();
}

#[test]
fn a_hidden_account_pauses_live_work() {
    let world = World::new().with(
        false,
        &[
            (
                "type Clock =",
                "type Page = { visibilityState: string, hasFocus: bool }\n",
            ),
            (
                "  resource wall =",
                "  resource page = exactPage() as shape Page\n",
            ),
            ("  header \"Authorization\"", "  live\n"),
            (
                "      if !signedIn && !pending",
                "      text page.visibilityState + page.hasFocus.toString()\n",
            ),
        ],
    );
    let mut launch = world.launching();
    launch.product.prepare = |engine| engine.set_initial_page(|_| (false, true));
    let mut host = world.launch_with(Startup::Active, launch);
    host.sign_in("acct-a");
    assert_eq!(
        host.engine().resource("page"),
        Some(&Value::record(vec![
            Value::str("hidden"),
            Value::Bool(false)
        ]))
    );
    assert_eq!(host.carrier.bearers().len(), 0);
    use exact_apple_account_origin::{
        exact_account_view_free, exact_account_view_window_visibility, AccountOrigin,
    };
    for (focus, hidden, count) in [
        (true, false, 1),
        (false, false, 1),
        (false, true, 1),
        (false, false, 2),
        (true, false, 2),
    ] {
        // The view borrows this mount until freed, before the host pumps again.
        let view = unsafe { AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin)) };
        let send = || unsafe { exact_account_view_window_visibility(view, focus, hidden) };
        assert_eq!(send(), 1);
        assert!(unsafe { exact_apple_account_origin::exact_account_view_wake(view, 0.) });
        assert_eq!(send(), 0);
        unsafe { exact_account_view_free(view) };
        host.settle();
        let state = if hidden { "hidden" } else { "visible" };
        assert_eq!(
            host.engine().resource("page"),
            Some(&Value::record(vec![Value::str(state), Value::Bool(focus)]))
        );
        assert_eq!(host.carrier.bearers().len(), count, "{focus} {hidden}");
    }
}

#[test]
fn the_clock_and_bundle_open_each_partition_in_the_second_language() {
    // Core Foundation reads the process arguments before the first test runs.
    let name = "the_clock_and_bundle_open_each_partition_in_the_second_language";
    if !std::env::args().any(|arg| arg == "-AppleLanguages") {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                name,
                "--",
                "-AppleLanguages",
                "(ja, de-AT)",
                "-AppleLocale",
                "en_US",
                "-AppleFirstWeekday",
                "{gregorian = 1;}",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut world = World::local();
    let text = source(world.port, true)
        .replace(
            "  epochAtZero: number,",
            "  formatLocale: string,\n  resolvedLocale: string,\n  epochAtZero: number,",
        )
        .replacen(
            "    column gap=8:",
            "    column gap=8:\n      text t(\"greeting\") + wall.formatLocale + wall.resolvedLocale",
            1,
        );
    world.app = compile_with_strings(
        world.port,
        text,
        &[
            ("en", r#"{"greeting":"Hello"}"#),
            ("de", r#"{"greeting":"Hallo"}"#),
        ],
    );
    let mut host = world.launch(Startup::Active);
    let german = "Halloen-USde";
    let expect = |view: &First, expected: &str| {
        assert!(
            view.frame.iter().any(|text| text == expected),
            "{:?}",
            view.frame
        );
    };
    expect(&host.first[0], german);
    host.engine().set_wall_clock(|facts| {
        facts.preferred_languages = vec!["en-US".into()];
        facts.format_locale = "en-GB".into();
        Ok((1700000000000., 0.))
    });
    host.first.clear();
    activate(&mut host);
    expect(&host.first[0], "Helloen-GBen");

    host.engine().set_wall_clock(|_| Err("clock unavailable"));
    let view = unsafe { AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin)) };
    let wakes = host.signal.count();
    assert_eq!(
        unsafe { exact_account_view_refresh_wall_clock(view, false) },
        -1
    );
    assert_eq!(host.signal.count(), wakes);

    // Read the device again on the signed-out mount, then retire that view at sign-in.
    host.engine()
        .set_wall_clock(exact_apple_session::wall_clock);
    host.first.clear();
    assert_eq!(
        unsafe { exact_account_view_refresh_wall_clock(view, false) },
        1
    );
    host.settle();
    host.sign_in("acct-a");
    let wakes = host.signal.count();
    unsafe {
        assert_eq!(exact_account_view_refresh_wall_clock(view, false), -1);
        exact_account_view_free(view);
    }
    assert_eq!(host.signal.count(), wakes);
    assert_eq!(host.first.len(), 2);
    for view in host.first {
        expect(&view, german);
    }
}
