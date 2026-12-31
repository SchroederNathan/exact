use exact_android::{BootInputs, FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use std::sync::{mpsc, Arc};
use std::time::Duration;

mod wire;

#[test]
fn reset_reopens_the_read_and_discards_the_queued_value() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  resource line = notes() as shape string else empty()
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text line testId="line"
      button("Reset", press=again, testId="reset")
"#,
    )
    .unwrap();
    let source = r#"
let count = 0;
export function notes() {
  return { async next() {
    await new Promise(resolve => startTimeout(resolve, 0));
    return {value: "row" + ++count};
  }};
}
"#;
    let (mut session, mut mirror, rx) = open(&plan, &with_timers(source), &["notes"]);
    let receive = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    // Reset before the first reply tells the engine this is an iterator.
    receive();
    let reset = mirror.by_test_id("reset").unwrap();
    assert!(session.press(mirror.revision, reset, mirror.nodes[&reset].generation, 1));
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    for now in [2, 5] {
        receive();
        session.wake_data_actor(now);
        receive();
        session.wake_data_actor(now + 1);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.texts_under(mirror.roots[0])[0], "row1");
        receive();
        let button = mirror.by_test_id("reset").unwrap();
        assert!(session.press(
            mirror.revision,
            button,
            mirror.nodes[&button].generation,
            now + 2
        ));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(!mirror
            .texts_under(mirror.roots[0])
            .iter()
            .any(|s| s.starts_with("row")));
    }
}

fn open(
    plan: &exact_plan::Plan,
    source: &str,
    sources: &[&str],
) -> (Session, wire::Mirror, mpsc::Receiver<()>) {
    let code = exact_js_ibex_compile::compile_module("app.ts", source).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut session = Session::boot_with_inputs(
        &plan.encode(),
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
        BootInputs {
            ibc: Some(code.bytes),
            data_actor: Some((
                sources.iter().map(|s| s.to_string()).collect(),
                Arc::new(move || {
                    let _ = tx.send(());
                }),
            )),
            ..Default::default()
        },
    )
    .unwrap();
    let mut mirror = wire::Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    (session, mirror, rx)
}

#[test]
fn listed_exports_share_one_store_until_reset() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  mutation saved as shape string
  action signIn:
    send saved = signIn()
  action check:
    send saved = who()
  action other:
    send saved = plain()
  action signOut:
    nav = reset(nav, path("home"))
  view:
    column:
      text `User ${saved ?? "none"}`
      button("Sign in", press=signIn, testId="in")
      button("Read", press=check, testId="read")
      button("Other", press=other, testId="other")
      button("Sign out", press=signOut, testId="out")
"#,
    )
    .unwrap();
    let source = r#"
let user = "guest";
export function signIn() { user = "signed"; return "done"; }
export function who() { return user; }
export function plain() { return user; }
"#;
    let (mut session, mut mirror, rx) = open(&plan, source, &["signIn", "who"]);
    for (step, (button, expected)) in [
        ("in", "done"),
        ("read", "signed"),
        ("other", "guest"),
        ("out", ""),
        ("read", "guest"),
    ]
    .into_iter()
    .enumerate()
    {
        let node = mirror.by_test_id(button).unwrap();
        let now = step as u64 + 1;
        assert!(session.press(mirror.revision, node, mirror.nodes[&node].generation, now));
        if matches!(button, "in" | "read") {
            rx.recv_timeout(Duration::from_secs(10)).unwrap();
            session.wake_data_actor(now);
        }
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        if button != "out" {
            assert_eq!(
                mirror.texts_under(mirror.roots[0])[0],
                format!("User {expected}")
            );
        }
    }
}

fn press(session: &mut Session, mirror: &mut wire::Mirror, button: &str, now: u64) {
    let node = mirror.by_test_id(button).unwrap();
    assert!(session.press(mirror.revision, node, mirror.nodes[&node].generation, now));
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
}

#[test]
fn reset_retries_a_single_read_but_retires_a_pending_write() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  state reading = false
  resource line = who() when reading as shape string else empty()
  mutation saved as shape string
  action change:
    reading = true
    send saved = change()
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text (match failure(saved) { case some(e) => e.message, case none => "waiting" })
      text line
      button("Change", press=change, testId="change")
      button("Reset", press=again, testId="reset")
"#,
    )
    .unwrap();
    let source = r#"
let writes = 0;
export function who() { return "writes " + writes; }
export function change() {
  ++writes;
  return new Promise(resolve => startTimeout(() => resolve("late"), 60000));
}
"#;
    let (mut session, mut mirror, rx) = open(&plan, &with_timers(source), &["who", "change"]);
    press(&mut session, &mut mirror, "change", 1);
    // Hold the ordinary read's reply across reset.
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    press(&mut session, &mut mirror, "reset", 2);
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    session.wake_data_actor(3);
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    assert_eq!(
        &mirror.texts_under(mirror.roots[0])[..2],
        ["[js:retired]", "writes 0"]
    );
}

#[test]
fn cancelling_a_reader_releases_a_waiting_write() {
    for (opened, button) in [(false, "hide"), (true, "hide"), (true, "later")] {
        check_close(opened, button, false);
    }
}

#[test]
fn actor_reply_closes_reader_before_follow_up() {
    check_close(true, "later", true);
}

#[test]
fn synchronous_reply_closes_reader_before_next_call_in_batch() {
    check_close(true, "together", false);
}

fn check_close(opened: bool, button: &str, retained: bool) {
    let plan = contract::compile(
        r#"
component App:
  state showing = true
  resource line = notes() when showing as shape string else empty()
  mutation saved as shape string
  mutation closed as shape string then afterClose
  action later:
    send closed = closePanel()
  mutation immediate as shape string then conceal
  action together:
    send immediate = closePanel()
    send saved = status()
  action conceal(result: string):
    showing = false
  action afterClose(result: string):
    hide()
  action hide:
    showing = false
    send saved = status()
  view:
    column:
      text (saved ?? "waiting")
      text line
      button("Hide", press=hide, testId="hide")
      button("Together", press=together, testId="together")
      button("Later", press=later, testId="later")
"#,
    )
    .unwrap();
    let source = r#"
let closed = 0;
export function closePanel() { return "closed"; }
export function notes() {
  let first = true;
  return {
    next() {
      if (!first) return new Promise(() => {});
      first = false;
      return { value: "live" };
    },
    return() { ++closed; throw new Error("closed"); }
  };
}
export function status() { return "closed " + closed; }
"#;
    let mut names = vec!["notes", "status"];
    if retained {
        names.push("closePanel");
    }
    let (mut session, mut mirror, rx) = open(&plan, source, &names);
    let receive = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    receive();
    if opened {
        session.wake_data_actor(1);
        receive();
    }
    press(&mut session, &mut mirror, button, 2);
    receive();
    if retained {
        session.wake_data_actor(3);
        receive();
    }
    session.wake_data_actor(4);
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.texts_under(mirror.roots[0])[0], "closed 1");
}

#[test]
fn retained_source_can_stage_a_local_byte_array() {
    let plan = contract::compile(
        r#"
component App:
  resource slot = stage() as shape string else empty()
  view:
    text slot
"#,
    )
    .unwrap();
    let source = r#"
export function stage() {
  __exact_turn_host("@open", "");
  const slot = __exact_turn_host("@give", new Uint8Array([7]));
  __exact_turn_host("@discard", "");
  return slot;
}
"#;
    let (mut session, mut mirror, rx) = open(&plan, source, &["stage"]);
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    session.wake_data_actor(1);
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    assert_eq!(mirror.texts_under(mirror.roots[0]), ["@0"]);
}

fn with_timers(source: &str) -> String {
    let (names, _) = include_str!("../../../js/ts-build/src/exact-actor.mjs")
        .rsplit_once("export {")
        .unwrap();
    format!("{names}{source}")
}
