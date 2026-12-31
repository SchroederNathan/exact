use super::*;
use exact_engine_api::DepartureAnswer::{Discard, KeepEditing, Saved};

const NOTES: &str = r#"
routes nav:
  list "/" split Sidebar width=240 minWidth=600:
    note "/notes/:id: uint" Editor

component App:
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      outlet

component Sidebar:
  action pick(id: number):
    nav = open(nav, path("note", id))
  view:
    column:
      button "A" testId="a" press=pick(1)
      button "B" testId="b" press=pick(2)

component Editor(id: number):
  state draft = ""
  view:
    column -exact-confirm-leave=(draft != ""):
      input testId="title" bind=draft aria-label="Title"
"#;

fn editor(source: &str) -> (CoreEngine, u64) {
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    let mut engine = CoreEngine::new(&plan, 1, host(900.0)).unwrap();
    engine.open("/notes/1").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    apply_entries(&mut scene, &take_and_ack(&mut engine));
    let visit = engine.back_top_visit().unwrap();
    assert!(sorted_entries(&scene).iter().any(|e| e.visit == visit));
    (engine, visit)
}

fn send(engine: &mut CoreEngine, event: Event) {
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
}

fn press(engine: &mut CoreEngine, name: &str) {
    let node = find_node(engine, name);
    send(engine, Event::Press { node });
}

fn edit(engine: &mut CoreEngine, text: &str) {
    let node = find_node(engine, "title");
    send(
        engine,
        Event::Text {
            node,
            text: text.into(),
        },
    );
    take_and_ack(engine);
}

#[test]
fn only_replacing_a_dirty_visit_asks() {
    let (mut engine, visit) = editor(NOTES);
    edit(&mut engine, "Draft");
    press(&mut engine, "a");
    assert_eq!(engine.back_top_visit(), Some(visit));
    assert!(engine.departing_visits().is_empty());
    press(&mut engine, "b");
    assert_eq!(engine.url(), "/notes/1");
    assert_eq!(engine.departing_visits(), &[visit]);
    edit(&mut engine, "");
    press(&mut engine, "b");
    assert_eq!(engine.url(), "/notes/2");
    assert!(engine.departing_visits().is_empty());
}

#[test]
fn a_second_move_cannot_replace_the_first_request() {
    let (mut engine, visit) = editor(NOTES);
    edit(&mut engine, "Draft");
    press(&mut engine, "b");
    let first = engine.departure_ticket().unwrap();
    assert_eq!(
        engine.answer_departure(first, KeepEditing),
        Verdict::Accepted
    );
    assert_eq!(engine.back_top_visit(), Some(visit));
    assert!(engine.departing_visits().is_empty());
    press(&mut engine, "b");
    let second = engine.departure_ticket().unwrap();
    assert_eq!(engine.answer_departure(first, Discard), Verdict::Dropped);
    send(&mut engine, Event::Back);
    assert_eq!(engine.departing_visits(), &[visit]);
    assert_eq!(engine.url(), "/notes/1");
    assert!(engine.take_revision().unwrap().is_none());
    assert_eq!(engine.answer_departure(second, Discard), Verdict::Accepted);
    assert_eq!(engine.url(), "/notes/2");
    take_and_ack(&mut engine);
    assert_eq!(engine.answer_departure(second, Discard), Verdict::Dropped);
    assert!(engine.take_revision().unwrap().is_none());
}

#[test]
fn save_rechecks_the_departing_visit() {
    let (mut engine, visit) = editor(NOTES);
    edit(&mut engine, "Draft");
    press(&mut engine, "b");
    let ticket = engine.departure_ticket().unwrap();
    assert_eq!(engine.answer_departure(ticket, Saved), Verdict::Accepted);
    assert_eq!(engine.back_top_visit(), Some(visit));
    let next = engine.departure_ticket().unwrap();
    assert_ne!(ticket, next);
    edit(&mut engine, "");
    assert_eq!(engine.answer_departure(next, Saved), Verdict::Accepted);
    assert_eq!(engine.url(), "/notes/2");
    assert!(engine.departure_ticket().is_none());
}

#[test]
fn compact_back_removes_the_editor_but_resize_keeps_it() {
    let (mut engine, visit) = editor(NOTES);
    edit(&mut engine, "Draft");
    assert_eq!(engine.resize(host(390.).viewport), Verdict::Accepted);
    take_and_ack(&mut engine);
    assert!(engine.departing_visits().is_empty());
    send(&mut engine, Event::Back);
    assert_eq!(engine.departing_visits(), &[visit]);
    assert_eq!(engine.back_top_visit(), Some(visit));
    let ticket = engine.departure_ticket().unwrap();
    assert_eq!(engine.reset("/"), Verdict::Accepted);
    assert_eq!(engine.answer_departure(ticket, Discard), Verdict::Dropped);
    assert!(engine.departing_visits().is_empty());
    assert_eq!(engine.url(), "/");
}

#[test]
fn the_same_visit_number_in_another_window_is_independent() {
    let app = ExactApp::new(contract::compile(NOTES).unwrap());
    let mut first = CoreEngine::new(app.plan(), 1, host(900.)).unwrap();
    let mut second = CoreEngine::new(app.plan(), 2, host(900.)).unwrap();
    for window in [&mut first, &mut second] {
        window.attach_app(app.clone(), true, || {});
        window.open("/notes/1").unwrap();
        take_and_ack(window);
    }
    let visit = first.back_top_visit().unwrap();
    assert_eq!(second.back_top_visit(), Some(visit));
    edit(&mut first, "Draft");
    press(&mut first, "b");
    press(&mut second, "b");
    assert_eq!(second.url(), "/notes/2");
    assert!(second.departing_visits().is_empty());
    assert_eq!(first.url(), "/notes/1");
    assert_eq!(first.departing_visits(), &[visit]);
}

#[test]
fn another_tab_covers_the_editor() {
    let (_, components) = NOTES.split_once("component Sidebar:").unwrap();
    let tabs = String::from(
        r#"
routes nav:
  tab list "/" split Sidebar width=240 minWidth=600:
    note "/notes/:id: uint" Editor
  tab other "/other" Other

component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        outlet
      row role="tablist":
        button "Notes" role="tab" aria-controls="panel-list" aria-selected=(nav.tab == "list") press=pick("list") testId="notes"
        button "Other" role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other") testId="other"

component Other:
  view:
    text "Other"

component Sidebar:"#,
    ) + components;
    let (mut engine, visit) = editor(&tabs);
    edit(&mut engine, "Draft");
    press(&mut engine, "other");
    assert_eq!(engine.url(), "/other");
    assert!(engine.departing_visits().is_empty());
    take_and_ack(&mut engine);
    press(&mut engine, "notes");
    assert_eq!(engine.back_top_visit(), Some(visit));
    take_and_ack(&mut engine);
    press(&mut engine, "b");
    assert_eq!(engine.departing_visits(), &[visit]);
}

#[test]
fn departure_requires_a_boolean_on_the_routed_root() {
    let condition = r#" -exact-confirm-leave=(draft != "")"#;
    for invalid in [
        NOTES.replace(condition, " -exact-confirm-leave=draft"),
        NOTES
            .replace(condition, "")
            .replace("input testId", &format!("input{condition} testId")),
        NOTES.replace(condition, "").replace(
            "main navigationKey",
            "main -exact-confirm-leave=true navigationKey",
        ),
    ] {
        assert!(contract::compile(&invalid).is_err(), "{invalid}");
    }
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, NOTES).unwrap();
    for &target in contract::MODULE_TARGETS {
        for sites in [Some(&map), None] {
            let result = contract::check_plan_target(&plan, target, sites, path);
            if matches!(target, "ios" | "macos") {
                result.unwrap();
                continue;
            }
            let errors = result.unwrap_err();
            assert!(
                errors[0].message.contains("-exact-confirm-leave"),
                "{target}: {errors:?}"
            );
            assert!(errors[0].message.contains("root"));
        }
    }
}

#[test]
fn only_participating_plans_link_the_check() {
    use exact_plan::code_links::CONFIRM_LEAVE;
    let plain = NOTES.replace(r#" -exact-confirm-leave=(draft != "")"#, "");
    for (source, selected) in [(NOTES, true), (plain.as_str(), false)] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(
            exact_core_link::archive_code(&plan).links(CONFIRM_LEAVE),
            selected
        );
        for emit in [exact_core_link::emit_appkit, exact_core_link::emit_uikit] {
            let links = emit(&plan, false, false, true, true).unwrap();
            assert_eq!(links.contains(CONFIRM_LEAVE), selected);
        }
    }
}

#[test]
fn withheld_move_publishes_nothing_and_rolls_back_sibling_writes() {
    let source = NOTES
        .replace("  action pick", "  state picks = 0\n  action pick")
        .replace("    nav =", "    picks = picks + 1\n    nav =")
        .replace(
            "      button \"A\"",
            "      text `${picks}` testId=\"count\"\n      button \"A\"",
        );
    let (mut engine, visit) = editor(&source);
    edit(&mut engine, "Draft");
    press(&mut engine, "b");
    assert_eq!(engine.departing_visits(), &[visit]);
    assert!(engine.take_revision().unwrap().is_none());
    assert!(engine.take_host_commands().is_empty());
    assert!(engine.turns(0).last().unwrap().writes.is_empty());
    press(&mut engine, "a");
    take_and_ack(&mut engine);
    let node = find_node(&mut engine, "count");
    assert!(
        matches!(engine.sync(Question::Text { node }), Ok(Answered::Texts(t)) if t.join("") == "1")
    );
    assert_eq!(engine.departing_visits(), &[visit]);
}

#[test]
fn guard_redirect_can_remove_a_reselected_visit() {
    let source = NOTES
        .replace(
            " Editor\n",
            r#" Editor:
      when allowed else redirect login
  login "/login" Login
"#,
        )
        .replace(
            "component App:",
            r#"component App:
  state allowed = true
  action revoke:
    allowed = false
    nav = open(nav, path("note", 1))
  provide:
    revoke = revoke"#,
        )
        .replace(
            "component Sidebar:",
            r#"component Login:
  view:
    text "Login"

component Sidebar:
  inject:
    revoke: action"#,
        )
        .replace("press=pick(1)", "press=revoke");
    let (mut engine, visit) = editor(&source);
    edit(&mut engine, "Draft");
    press(&mut engine, "a");
    assert_eq!(engine.departing_visits(), &[visit]);
    assert_eq!(engine.url(), "/notes/1");
    edit(&mut engine, "");
    press(&mut engine, "a");
    assert_eq!(engine.url(), "/login");
}

#[test]
fn pending_departure_survives_unrelated_turns() {
    let source = format!(
        r#"
type Item = {{ title: string }}
source loadItem() -> Item:
  url "https://notes.example/item"
{}"#,
        NOTES
            .replace(
                "component App:",
                r#"component App:
  resource item = loadItem() as shape Item else empty()
  state ticks = 0
  action tick:
    ticks = ticks + 1
  task pulse mount:
    every(10, tick)"#
            )
            .replace(
                "  action pick",
                "  state n = 0.5\n  action fail:\n    n = range(n).length\n  action pick"
            )
            .replace(
                "      button \"A\"",
                "      button \"Fail\" testId=\"fail\" press=fail\n      button \"A\""
            )
    );
    let (mut engine, visit) = editor(&source);
    let work = engine.take_work();
    edit(&mut engine, "Draft");
    press(&mut engine, "b");
    assert_eq!(engine.departing_visits(), &[visit]);
    send(&mut engine, Event::Clock { by_ms: Some(10.) });
    assert_eq!(engine.departing_visits(), &[visit]);
    assert_eq!(
        engine.deliver(
            &work[0].capability,
            Reply::Response {
                status: 200,
                headers: vec![("content-type".into(), "application/json".into())],
                body: br#"{"title":"Reply"}"#.to_vec(),
            }
        ),
        Verdict::Accepted
    );
    assert_eq!(engine.departing_visits(), &[visit]);
    let node = find_node(&mut engine, "fail");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::CommitRefused);
    assert_eq!(engine.departing_visits(), &[visit]);
    assert_eq!(engine.resize(host(390.).viewport), Verdict::Accepted);
    assert_eq!(engine.departing_visits(), &[visit]);
    let ticket = engine.departure_ticket().unwrap();
    assert_eq!(engine.answer_departure(ticket, Discard), Verdict::Accepted);
    assert_eq!(engine.url(), "/notes/2");
}

#[cfg(feature = "app-modules")]
fn push_host(plan: &Plan, width: f32) -> CoreEngine {
    let mut host = host(width);
    host.column = Column::Ios;
    let mut links = exact_core_link::dynamic(host.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    CoreEngine::selected(plan, 1, host, links).unwrap()
}

#[cfg(feature = "app-modules")]
#[test]
fn only_a_notification_click_starts_a_user_move() {
    // Picking another note by hand asks before leaving a draft. A timer or show
    // follows the app's navigation without starting that user interaction.
    let source = NOTES.replace(
        "component App:",
        r#"component App:
  action arrived:
    nav = open(nav, path("note", 2))"#,
    );
    let plan = contract::compile(&source).unwrap();
    let index = plan
        .actions
        .iter()
        .position(|a| plan.str(a.name) == "arrived")
        .unwrap();
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    for fixture in ["clicks", "shows"] {
        let entry = std::path::Path::new("../../modules/packages/notifications/tests")
            .join(fixture)
            .join("app.contract");
        let contract::PortCompiled::Ordinary(reminder, _) =
            contract::compile_path_ported_for_target(&entry, "ios").unwrap()
        else {
            panic!()
        };
        let row = &reminder.module_events[0];
        builder.module_event(
            (reminder.str(row.extension), reminder.str(row.package)),
            reminder.str(row.declared),
            exact_plan::ActionsId(index as u32),
            reminder.str(row.raised),
            row.hold,
            row.budget,
        );
    }
    builder.module_event(
        ("", exact_core_plan::NOTIFICATIONS_PACKAGE),
        "pushmessage",
        exact_plan::ActionsId(index as u32),
        "wake",
        1,
        25_000,
    );
    let plan = builder.finish().unwrap();
    for row in &plan.module_events {
        let package = plan.str(row.package);
        let event = plan.str(row.declared);
        let activated = event == "notificationclick";
        let expected = if activated { "/notes/1" } else { "/notes/2" };
        let mut engine = push_host(&plan, 900.);
        engine.open("/notes/1").unwrap();
        take_and_ack(&mut engine);
        edit(&mut engine, "Draft");
        assert_eq!(
            engine.set_window_page(false, true, false, 0),
            Verdict::Accepted
        );
        let result = if event == "pushmessage" {
            for activation in [true, false] {
                assert_eq!(
                    engine.module_delivery(package, event, activation, |_, _| None),
                    Verdict::Dropped
                );
            }
            engine.module_wake(package, event, |_, _| None)
        } else {
            if !activated {
                assert_eq!(
                    engine.module_delivery(package, event, false, |_, _| None),
                    Verdict::Dropped
                );
                assert_eq!(
                    engine.set_window_page(true, false, false, 0),
                    Verdict::Accepted
                );
            }
            engine.module_delivery(package, event, activated, |_, _| None)
        };
        assert_eq!(result, Verdict::Accepted);
        assert_eq!(engine.departing_visits().len(), usize::from(activated));
        assert_eq!(engine.url(), expected);
    }
}

#[cfg(feature = "app-modules")]
#[test]
fn a_hidden_push_waits_for_the_reply_handlers_send() {
    let plan = contract::compile(
        r#"source answer(id: string) -> string:
  url "https://example.test/{id}"
  method "POST"
component App:
  mutation result as shape string then confirm
    on failed(e):
      send retry = answer("retry")
  mutation retry as shape string then confirm
  mutation second as shape string
  action receive(id: string):
    send result = answer(id)
  action confirm:
    send second = answer("confirm")
  view:
    button "Send" press=receive("manual")
"#,
    )
    .unwrap();
    let receive = plan
        .actions
        .iter()
        .position(|a| plan.str(a.name) == "receive")
        .unwrap();
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    builder.module_event(
        ("", exact_core_plan::NOTIFICATIONS_PACKAGE),
        "pushmessage",
        exact_plan::ActionsId(receive as u32),
        "wake",
        1,
        25_000,
    );
    let mut engine = push_host(&builder.finish().unwrap(), 390.);
    engine.open("/").unwrap();
    assert_eq!(
        engine.set_window_page(false, true, false, 0),
        Verdict::Accepted
    );
    let wake = |engine: &mut CoreEngine, payload| {
        engine.module_wake(
            exact_core_plan::NOTIFICATIONS_PACKAGE,
            "pushmessage",
            |_, _| payload,
        )
    };
    let first = engine.send_count();
    assert_eq!(wake(&mut engine, None), Verdict::AppRefused);
    assert!(engine.take_work().is_empty());
    assert_eq!(
        wake(&mut engine, Some(exact_plan::Value::str("visitor"))),
        Verdict::Accepted
    );
    let work = engine.take_work();
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].url, "https://example.test/visitor");
    let end = engine.send_count();
    assert!(engine.sends_pending(first, end));
    assert!(!engine.sends_pending(0, first));
    let ok = || Reply::Response {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: br#""ok""#.to_vec(),
    };
    assert_eq!(engine.deliver(&work[0].capability, ok()), Verdict::Accepted);
    let next = engine.take_work();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].url, "https://example.test/confirm");
    assert!(engine.sends_pending(first, end));

    // The second delivery must not prolong the first.
    let other = engine.send_count();
    assert_eq!(
        wake(&mut engine, Some(exact_plan::Value::str("other"))),
        Verdict::Accepted
    );
    let last = engine.send_count();
    assert_eq!(engine.deliver(&next[0].capability, ok()), Verdict::Accepted);
    assert!(!engine.sends_pending(first, end));
    assert!(engine.sends_pending(other, last));

    // A failed first request starts a retry whose success starts a third request.
    let reply = Reply::Response {
        status: 503,
        headers: vec![],
        body: vec![],
    };
    for (path, response) in [("other", reply), ("retry", ok()), ("confirm", ok())] {
        let work = engine.take_work();
        assert_eq!(work.len(), 1);
        assert_eq!(work[0].url, format!("https://example.test/{path}"));
        assert!(engine.sends_pending(other, last), "finished before {path}");
        assert!(!engine.sends_pending(first, end));
        assert_eq!(
            engine.deliver(&work[0].capability, response),
            Verdict::Accepted
        );
    }
    assert!(!engine.sends_pending(other, last));
}

#[test]
fn compact_back_is_intercepted_before_the_host_pops() {
    let plan = contract::compile(NOTES).unwrap();
    assert!(exact_core_plan::back_guards_required(&plan));
    let mut engine = CoreEngine::new(&plan, 1, host(390.)).unwrap();
    engine.select_back_guards().unwrap();
    engine.open("/notes/1").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    let visit = engine.back_top_visit().unwrap();
    for draft in ["", "one", "", "two"] {
        if !scene.entries().is_empty() {
            let node = find_node(&mut engine, "title");
            send(
                &mut engine,
                Event::Text {
                    node,
                    text: draft.into(),
                },
            );
        }
        apply_entries(&mut scene, &take_and_ack(&mut engine));
        let entry = sorted_entries(&scene)
            .into_iter()
            .find(|e| e.visit == visit)
            .unwrap();
        assert_eq!(entry.back_guarded(), !draft.is_empty());
    }
    send(&mut engine, Event::Back);
    let ticket = engine.departure_ticket().unwrap();
    assert_eq!(engine.answer_departure(ticket, Discard), Verdict::Accepted);
    assert_eq!(engine.url(), "/");
}
