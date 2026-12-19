use super::*;

#[test]
fn the_captured_wake_orders_timers_around_the_posted_press() {
    use RecordedInput::*;
    for presses in [1, 16] {
        let start = std::time::Instant::now();
        let mut expected = vec![Timer(5.)];
        expected.extend((0..presses).map(|_| Press(8.)));
        expected.push(Timer(9.));
        let observed = captured_order(Dispatch::Wake, presses);
        assert_eq!(
            observed,
            (expected, None),
            "the second wake must run the later timer and leave no deadline"
        );
        eprintln!("{presses} presses: {observed:?} in {:?}", start.elapsed());
    }
}

#[test]
fn the_captured_press_runs_earlier_due_work_without_a_wake() {
    use RecordedInput::*;
    assert_eq!(
        captured_order(Dispatch::Press, 1),
        (vec![Timer(5.), Press(8.)], Some(9.)),
        "the press runs earlier work and leaves later work to the wake"
    );
}

#[cfg(exact_native)]
#[test]
fn an_editor_can_publish_a_timer_without_committing_text_or_commit_text_after_a_refusal() {
    for (at, timer, delivered, ok) in [
        (4., "enabled = false", true, true),
        (6., "enabled = false", false, true),
        (6., "divisor = 1 / (divisor - divisor)", true, false),
    ] {
        let source = format!(
            r#"component App:
  state enabled = true
  state divisor = 1
  state draft = ""
  action tick:
    {timer}
  action edit(value: string):
    draft = value
  task alarm mount:
    after(5, tick)
  view:
    input disabled=(!enabled) value=draft change=edit testId="field" aria-label="Edit"
"#
        );
        let (mut session, identity, target, _) = field_reader_plan(&source, None);
        let clock = fixture_clock(&mut session, 0.);
        let raw = (&mut session as *mut SelectedSession).cast();
        let _arm = deadline(raw, 0.).unwrap().0;
        clock.set(at);
        let mut queued = false;
        assert!(
            unsafe {
                captured::both::text(raw, &target, &identity, b"abc".as_ptr(), 3, &mut queued)
            } && queued
        );
        clock.set(10.);
        let (mut publish, mut edited) = (false, !delivered);
        assert_eq!(
            unsafe { captured::both::run_shown_with_delivery(raw, &mut publish, &mut edited) },
            ok
        );
        assert!(publish);
        assert_eq!(edited, delivered);
        let engine = &mut session.engine().unwrap().engine;
        assert_eq!(
            engine.state(&["draft".into()]).unwrap(),
            [if delivered { r#""abc""# } else { r#""""# }]
        );
        assert!(session.take().is_some());
    }
}

#[cfg(exact_native)]
#[test]
fn a_refused_timer_keeps_the_separate_result_of_the_press() {
    let source = r#"component App
  state divisor = 1
  state sent = false
  action fail
    divisor = 1 / (divisor - divisor)
  action send
    sent = true
  task alarm mount
    after(5, fail)
  view
    button "Send" press=send testId="field"
"#;
    for stale in [true, false] {
        let (mut session, identity, mut target, _) = field_reader_plan(source, None);
        session.keep_turns();
        let before = session.engine().unwrap().engine.next_turn_index();
        let clock = fixture_clock(&mut session, 0.);
        let raw = (&mut session as *mut SelectedSession).cast();
        let _arm = deadline(raw, 0.).unwrap().0;
        let (mut queued, mut ran, mut delivered) = (false, false, stale);
        if stale {
            target.generation += 1;
        }
        clock.set(6.);
        let shown = std::ptr::from_ref(&identity).cast();
        assert!(unsafe { exact_clock_shown_press(raw, &target, shown, &mut queued) } && queued);
        clock.set(10.);
        assert!(!unsafe { captured::both::run_shown_with_delivery(raw, &mut ran, &mut delivered) });
        assert!(ran);
        let engine = &mut session.engine().unwrap().engine;
        let turns = engine.turns(before);
        assert_eq!(turns[0].verdict, Verdict::CommitRefused);
        assert_eq!(turns.len(), if stale { 1 } else { 2 });
        if !stale {
            assert_eq!(turns[1].verdict, Verdict::Accepted);
        }
        assert_eq!(
            engine.state(&["sent".into()]).unwrap(),
            [(!stale).to_string()]
        );
        assert_eq!(delivered, !stale);
    }
}

#[cfg(exact_native)]
#[test]
fn a_dropped_return_still_publishes_the_timer_that_removed_its_field() {
    let (mut session, identity, target, _) = field_reader_plan(
        r#"component App
  state open = true
  state sent = false
  action remove
    open = false
  action send
    sent = true
  task alarm mount
    after(5, remove)
  view
    column
      if open
        input submit=send testId="field" aria-label="Send"
"#,
        None,
    );
    session.keep_turns();
    let engine = &mut session.engine().unwrap().engine;
    engine.install_field_submit();
    let before = engine.next_turn_index();
    let clock = fixture_clock(&mut session, 0.);
    let raw = (&mut session as *mut SelectedSession).cast();
    let arm = deadline(raw, 0.).unwrap().0;
    let (mut queued, mut ran) = (false, false);
    clock.set(6.);
    let shown = std::ptr::from_ref(&identity).cast();
    assert!(unsafe { exact_clock_shown_submit(raw, &target, shown, &mut queued) } && queued);
    clock.set(10.);
    let mut delivered = true;
    assert!(unsafe { captured::both::run_shown_with_delivery(raw, &mut ran, &mut delivered) });
    assert!(
        !delivered,
        "the field retired before Return could be delivered"
    );
    let engine = &mut session.engine().unwrap().engine;
    assert_eq!(engine.next_turn_index(), before + 1);
    assert!(matches!(
        engine.latest_turn().unwrap().cause,
        Cause::ClockFired(_)
    ));
    assert_eq!(
        engine.state(&["open".into(), "sent".into()]).unwrap(),
        ["false", "false"]
    );
    assert!(ran, "UIKit needs to take the timer's revision");
    assert!(session.take().is_some());
    assert!(unsafe { fire(raw, &arm, clock.get(), &mut ran) } && !ran);
}

#[test]
fn a_retired_wake_does_not_acquire_the_later_timer() {
    use RecordedInput::*;
    assert_eq!(
        captured_order(Dispatch::RetiredWake, 1),
        (vec![Timer(5.), Press(8.)], Some(9.)),
        "a retired arm must leave the later timer to a fresh wake"
    );
}

#[test]
fn a_press_aborted_in_the_wake_drain_leaves_no_queued_wake() {
    use RecordedInput::*;
    assert_eq!(
        captured_order(Dispatch::AbortedWake, 1),
        (vec![Timer(5.), Press(8.)], Some(9.)),
        "a refused drain must leave the later timer to a new wake"
    );
}

#[cfg(exact_native)]
#[test]
fn callbacks_for_synchronously_drained_presses_leave_later_posts_queued() {
    let source = r#"component App:
  state taps = 0
  state ticks = 0
  action add:
    taps = taps + 1
  action tick:
    ticks = ticks + 1
  task alarm mount:
    after(5, tick)
  view:
    column:
      button "Add" press=add testId="field"
      list virtualized=true width="100%" height=240 estimated-item-height=48 reachend=tick testId="list":
        for i in range(12) key=i:
          text `Row ${i}` height=48
      text `${ticks} ${taps}`
"#;
    for drain in ["resize", "wake", "scroll", "none"] {
        let (mut session, identity, target, ack) = field_reader_plan(source, None);
        let engine = session.engine().unwrap();
        let Answered::Node(Some(node)) = engine
            .sync(Question::Find {
                test_id: "list".into(),
            })
            .unwrap()
        else {
            panic!("missing list")
        };
        let list = Target::new(
            target.revision,
            node,
            engine.engine.node_generation(node).unwrap(),
        );
        let clock = fixture_clock(&mut session, 0.);
        let raw = (&mut session as *mut SelectedSession).cast();
        let arm = deadline(raw, 0.).unwrap().0;
        let shown = std::ptr::from_ref(&identity).cast();
        let post = || {
            let mut queued = false;
            assert!(unsafe { exact_clock_shown_press(raw, &target, shown, &mut queued) } && queued);
        };
        post();
        post();
        assert!(unsafe { captured::both::has_posted_run(raw, 2) });
        match drain {
            "resize" => session.resize(380., 810., 17.).unwrap(),
            "wake" => {
                clock.set(6.);
                assert!(unsafe { fire(raw, &arm, clock.get(), &mut false) });
            }
            "scroll" => assert!(report_scroll(&mut session, ack, &list, 12.)),
            _ => {}
        }
        post();
        for runs in [3, 2, 1] {
            let pending = unsafe { captured::both::has_posted_run(raw, runs) };
            assert_eq!(pending, drain == "none" || runs == 1, "{drain} {runs}");
            if pending {
                let (mut ran, mut delivered) = (false, false);
                assert!(unsafe {
                    captured::both::run_shown_with_delivery(raw, &mut ran, &mut delivered)
                });
                assert!(ran && delivered);
            }
        }
        assert!(!unsafe { captured::both::has_posted_run(raw, 1) });
        let engine = &session.engine().unwrap().engine;
        assert_eq!(engine.state(&["taps".into()]).unwrap(), ["3"], "{drain}");
    }
}

#[cfg(exact_native)]
#[test]
fn back_and_modal_dismissal_each_reserve_exactly_one_callback_or_none() {
    let source = r#"component App:
  state taps = 0
  action add:
    taps = taps + 1
  view:
    button "Add" press=add testId="field"
"#;
    for count in [None, Some(1), Some(3)] {
        for before in [0, 15, 16] {
            let (mut session, identity, target, _) = field_reader_plan(source, None);
            let raw = (&mut session as *mut SelectedSession).cast();
            let shown = std::ptr::from_ref(&identity).cast();
            for _ in 0..before {
                let mut queued = false;
                assert!(
                    unsafe { exact_clock_shown_press(raw, &target, shown, &mut queued) } && queued
                );
            }
            let accepted = unsafe {
                match count {
                    None => captured::both::exact_session_back(raw),
                    Some(n) => captured::both::exact_session_dismiss_modal(raw, 7, n),
                }
            };
            assert_eq!(
                accepted,
                before < 16,
                "queued {before}, dismissal {count:?}"
            );
            let expected = before + usize::from(accepted);
            assert_eq!(session.engine().unwrap().engine.posted_len(), expected);
            for remaining in (1..=expected).rev() {
                assert!(unsafe { captured::both::has_posted_run(raw, remaining) });
                assert!(!unsafe { captured::both::has_posted_run(raw, remaining + 1) });
                assert!(unsafe { captured::both::exact_session_run(raw) });
            }
            let engine = &session.engine().unwrap().engine;
            assert_eq!(
                engine.state(&["taps".into()]).unwrap(),
                [before.to_string()]
            );
            if accepted {
                let cause = &engine.latest_turn().unwrap().cause;
                assert!(matches!(
                    (count, cause),
                    (None, Cause::Event(Event::Back))
                        | (
                            Some(_),
                            Cause::Event(Event::DismissModal {
                                modal_root_visit: 7
                            })
                        )
                ));
            }
        }
    }
}

#[cfg(exact_native)]
#[test]
fn drained_link_menu_keeps_its_delivery_without_running_the_next_input() {
    let source = r#"component App:
  state aimed = false
  state taps = 0
  state divisor = 1
  action aim:
    if taps == 2:
      divisor = 1 / (divisor - divisor)
    aimed = true
  action count:
    taps = taps + 1
  view:
    button "More" press=count contextmenu=aim testId="field"
"#;
    let (mut session, shown, target, _) = field_reader_plan(source, None);
    session.keep_turns();
    let raw = (&mut session as *mut SelectedSession).cast();
    let post = |target: &Target, request| {
        let mut queued = false;
        assert!(
            unsafe {
                captured::both::exact_session_native(
                    raw,
                    target,
                    &shown,
                    exact_scene::NativeEvent::Contextmenu as u32,
                    request,
                    b"".as_ptr(),
                    0,
                    &mut queued,
                )
            } && queued
        );
    };
    for request in [1, 2] {
        post(&target, request);
        session.resize(380., 810., 17.).unwrap();
        let mut queued = false;
        assert!(
            unsafe {
                exact_clock_shown_press(
                    raw,
                    &target,
                    std::ptr::from_ref(&shown).cast(),
                    &mut queued,
                )
            } && queued
        );
        let mut delivered = false;
        assert!(!unsafe { captured::both::has_posted_run(raw, 2) });
        let receipt = |r| unsafe { captured::exact_clock_shown_take_menu_delivery(raw, r) };
        assert!(!receipt(0) && !receipt(request + 1));
        assert!(receipt(request), "request {request} ran in resize");
        assert!(!receipt(request));
        let engine = &session.engine().unwrap().engine;
        assert_eq!(
            engine.state(&["aimed".into(), "taps".into()]).unwrap(),
            ["true".to_string(), (request - 1).to_string()]
        );
        assert!(
            unsafe { captured::both::run_shown_with_delivery(raw, &mut false, &mut delivered) }
                && delivered
        );
    }
    let before = session.engine().unwrap().engine.next_turn_index();
    post(&target, 3);
    session.resize(375., 800., 17.).unwrap();
    assert!(!unsafe { captured::exact_clock_shown_take_menu_delivery(raw, 3) });
    assert!(session
        .engine()
        .unwrap()
        .engine
        .turns(before)
        .iter()
        .any(|turn| turn.verdict == Verdict::CommitRefused));
    let stale = Target::new(target.revision, target.node, target.generation + 1);
    post(&stale, 4);
    session.resize(360., 800., 17.).unwrap();
    assert!(!unsafe { captured::exact_clock_shown_take_menu_delivery(raw, 4) });
}
