use super::*;

const COUNTER: &str = "component Counter
  state count = 0
  action increment
    count = count + 1
  view
    button press=increment testId=\"press\"
      text \"Press\"
";

fn press_target(session: &mut SelectedSession, revision: &exact_scene::Revision) -> Target {
    let Ok(Answered::Node(Some(node))) = session.engine().unwrap().sync(Question::Find {
        test_id: "press".into(),
    }) else {
        panic!("press target is mounted");
    };
    let press = revision
        .nodes
        .iter()
        .find(|item| item.node == node)
        .unwrap();
    Target::new(revision.header.revision, press.node, press.generation)
}

fn press(raw: *mut c_void, shown: &ShownIdentity, target: &Target) {
    let mut queued = false;
    assert!(
        unsafe {
            exact_clock_shown_press(
                raw,
                target,
                (shown as *const ShownIdentity).cast(),
                &mut queued,
            )
        } && queued
    );
}

fn run_press(raw: *mut c_void) {
    let mut ran = false;
    assert!(unsafe { captured::both::run_shown(raw, &mut ran) } && ran);
}

fn mounted_press(source: &str) -> (SelectedSession, Target) {
    let plan = contract::compile(source).unwrap().encode();
    let engine = exact_apple_session::core_engine(
        &plan,
        3,
        Box::new(Measured),
        Viewport {
            width: 390.,
            height: 700.,
            font: 17.,
        },
    )
    .unwrap();
    let mut session = Session::prepared::<true>(engine).unwrap();
    let revision = session.take().unwrap();
    let h = revision.header;
    let raw = (&mut session as *mut SelectedSession).cast();
    assert!(unsafe {
        exact_session_acknowledge(
            raw,
            &Acknowledgement::new(h.session, h.revision, h.generation),
        )
    });
    let target = press_target(&mut session, &revision);
    (session, target)
}

#[test]
fn refused_style_names_the_binding_without_its_value() {
    let (mut session, target) = mounted_press(
        r#"component App:
  state shown = false
  state size = -12345
  action show:
    shown = true
  view:
    column:
      button "Open" press=show testId="press"
      text "Before" line-height="20px" testId="before"
      if shown:
        text "Today" line-height=`${size}px` testId="today"
"#,
    );
    let raw = (&mut session as *mut SelectedSession).cast();
    let shown = session.engine().unwrap().engine.shown_identity();
    for captured in [true, false] {
        press(raw, &shown, &target);
        if captured {
            let mut ran = false;
            assert!(!unsafe { captured::both::run_shown(raw, &mut ran) } && ran);
        } else {
            assert!(!unsafe { exact_session_run(raw) });
        }
        let error = std::str::from_utf8(session.error_output()).unwrap();
        assert!(
            error.contains("line-height") && error.contains("today"),
            "{error}"
        );
        assert!(
            !error.contains("12345") && !error.contains("before"),
            "{error}"
        );
        assert!(session.take().is_none());
    }
}

// Exercise the same exports as the captured host, including catalogue builds.
fn commands(session: &mut SelectedSession, ack: Option<Acknowledgement>) -> Vec<(u32, u32)> {
    use captured::both::{
        exact_session_acknowledge_host_commands, exact_session_take_host_commands,
    };
    unsafe extern "C" fn receive(ctx: *mut c_void, kind: u32, arg: u32) {
        (*ctx.cast::<Vec<(u32, u32)>>()).push((kind, arg));
    }
    let raw = (session as *mut SelectedSession).cast();
    let mut received = Vec::new();
    let ctx = (&mut received as *mut Vec<(u32, u32)>).cast();
    let count = unsafe {
        match ack {
            Some(shown) => exact_session_acknowledge_host_commands(raw, &shown, ctx, Some(receive)),
            None => exact_session_take_host_commands(raw, ctx, Some(receive)),
        }
    };
    assert_eq!(count as usize, received.len());
    received
}

#[test]
fn command_only_editor_press_requests_a_take_without_a_scene_change() {
    let (mut session, target) = mounted_press(
        r#"component App
  action edit
    focus("search")
    blur()
  view
    column
      input id="search" testId="editor" aria-label="Search"
      button press=edit testId="press"
        text "Edit"
"#,
    );
    let raw = (&mut session as *mut SelectedSession).cast();
    let loaded = session.engine().unwrap();
    let Answered::Node(Some(editor)) = loaded
        .sync(Question::Find {
            test_id: "editor".into(),
        })
        .unwrap()
    else {
        panic!("editor is mounted")
    };
    let shown = loaded.engine.shown_identity();
    press(raw, &shown, &target);
    run_press(raw);
    assert!(session.take().is_none());
    assert_eq!(commands(&mut session, None), [(2, editor), (3, 0)]);
    assert!(commands(&mut session, None).is_empty());
}

fn mount_editor() -> (SelectedSession, Acknowledgement) {
    let (mut session, target) = mounted_press(
        r#"component App
  state editing = false
  action edit
    editing = true
    focus("search")
  view
    column
      button press=edit testId="press"
        text "Edit"
      if editing
        input id="search" testId="editor" aria-label="Search"
"#,
    );
    let shown = session.engine().unwrap().engine.shown_identity();
    let raw = (&mut session as *mut SelectedSession).cast();
    press(raw, &shown, &target);
    run_press(raw);
    let h = session.take().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    (session, ack)
}

#[test]
fn refused_editor_revision_discards_focus() {
    let (mut session, ack) = mount_editor();
    let raw = (&mut session as *mut SelectedSession).cast();
    assert!(unsafe { captured::both::exact_session_refuse(raw, &ack) });
    let engine = &mut session.engine().unwrap().engine;
    assert!(engine.take_host_commands().is_empty());
    assert!(engine.take_acknowledged_host_commands(ack).is_empty());
}

#[test]
fn mounted_editor_focus_waits_for_the_matching_acknowledgement() {
    let (mut session, ack) = mount_editor();
    let stale = Acknowledgement::new(ack.session, ack.revision - 1, ack.generation);
    let raw = (&mut session as *mut SelectedSession).cast();
    assert!(unsafe { exact_session_acknowledge(raw, &ack) });
    let loaded = session.engine().unwrap();
    let Answered::Node(Some(editor)) = loaded
        .sync(Question::Find {
            test_id: "editor".into(),
        })
        .unwrap()
    else {
        panic!("new editor is mounted")
    };
    assert!(commands(&mut session, None).is_empty());
    assert!(commands(&mut session, Some(stale)).is_empty());
    assert_eq!(commands(&mut session, Some(ack)), [(2, editor)]);
    assert!(commands(&mut session, Some(ack)).is_empty());
}

fn check_captured_retention(steps: u64, expected: u64, prepare: impl FnOnce(&mut SelectedSession)) {
    let (mut session, target) = mounted_press(COUNTER);
    let raw = (&mut session as *mut SelectedSession).cast();
    let engine = &mut session.engine().unwrap().engine;
    let shown = engine.shown_identity();
    let first = engine.call_turns(0).next().unwrap().index;
    let start = engine.next_turn_index();
    assert_eq!(start, first + 1);
    prepare(&mut session);
    let clock = std::time::Instant::now();
    for _ in 0..steps {
        press(raw, &shown, &target);
        run_press(raw);
    }
    let engine = &session.engine().unwrap().engine;
    let retained: Vec<_> = engine.call_turns(0).map(|turn| turn.index).collect();
    eprintln!(
        "captured {steps} presses: {} records in {:?}",
        retained.len(),
        clock.elapsed()
    );
    assert_eq!(engine.next_turn_index(), start + steps);
    assert_eq!(retained.len() as u64, expected, "turn record retention");
    assert_eq!(retained[0], start + steps - expected);
    assert_eq!(engine.turns(0)[0].index, retained[0]);
}

fn keep_turn_records(session: &mut SelectedSession) {
    unsafe { captured::both::exact_session_keep_turns((session as *mut SelectedSession).cast()) };
}

#[test]
fn captured_session_forgets_finished_turns() {
    for steps in [1_000, 100] {
        check_captured_retention(steps, 1, |_| {});
    }
}

#[test]
fn captured_session_keeps_turns_when_requested() {
    for steps in [100, 1_000] {
        check_captured_retention(steps, steps + 1, keep_turn_records);
    }
}

#[test]
#[should_panic(expected = "turn record retention")]
fn keeping_without_a_reader_exceeds_the_captured_session_bound() {
    check_captured_retention(100, 1, keep_turn_records);
}

#[test]
#[should_panic(expected = "turn record retention")]
fn forgetting_with_a_reader_loses_captured_session_history() {
    check_captured_retention(100, 101, |_| {});
}

#[test]
fn captured_session_forgets_through_inspection_and_fixtures() {
    for steps in [12, 100] {
        check_captured_retention(steps, 1, |session| {
            assert_eq!(
                session
                    .drive(&serde_json::json!({ "inspect": true }))
                    .unwrap()["turns"][0]["index"],
                0
            );
        });
        check_captured_retention(steps, 1, |session| {
            let fixtures = b"[]";
            assert!(unsafe { session.install_fixtures(fixtures.as_ptr(), fixtures.len()) });
        });
    }
}

#[cfg(exact_native)]
fn field_and_press(
    refuse_commit: bool,
) -> (
    SelectedSession,
    ShownIdentity,
    Target,
    Target,
    Acknowledgement,
) {
    let view = "  view\n";
    assert_eq!(BOTH_READERS.matches(view).count(), 1);
    let mut source =
        BOTH_READERS.replacen(view, "  action press\n    edits = edits + 1\n  view\n", 1)
            + "      button press=press testId=\"press\"\n        text \"Press\"\n";
    if refuse_commit {
        let increment = "changes = changes + 1";
        assert_eq!(source.matches(increment).count(), 1);
        source = source.replacen(increment, "changes = 1 / (changes - changes)", 1);
    }
    let (mut session, shown, field, ack) = field_reader_plan(&source, None);
    let engine = session.engine().unwrap();
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
        test_id: "press".into(),
    }) else {
        panic!("press target is mounted");
    };
    let target = Target::new(ack.revision, node, field.generation);
    (session, shown, field, target, ack)
}

#[cfg(exact_native)]
fn queue_completion(
    raw: *mut c_void,
    shown: &ShownIdentity,
    field: &Target,
    ack: Acknowledgement,
) -> usize {
    let mut queued = false;
    let mut cursor = 0;
    let text = b"settled";
    assert!(
        unsafe {
            captured::exact_clock_shown_field_completed_with_cursor(
                raw,
                field,
                shown,
                ack.generation,
                1,
                0,
                text.as_ptr(),
                text.len(),
                false,
                &mut queued,
                &mut cursor,
            )
        } && queued
    );
    cursor
}

#[test]
#[cfg(exact_native)]
fn a_field_completion_keeps_its_turn_until_the_verdict_is_read() {
    for presses in [6, 50] {
        check_completion_read(presses, false);
    }
}

#[test]
#[cfg(exact_native)]
#[should_panic(expected = "the completion record must still be readable")]
fn forgetting_while_reading_loses_the_field_verdict() {
    check_completion_read(50, true);
}

#[cfg(exact_native)]
fn check_completion_read(presses: u64, forget_while_reading: bool) {
    let (mut session, shown, field, target, ack) = field_and_press(false);
    let raw = (&mut session as *mut SelectedSession).cast();
    let mut cursor = queue_completion(raw, &shown, &field, ack);
    let start = cursor as u64;
    if forget_while_reading {
        session.finish_reading_turns();
    }
    // Park the queued completion with its captured identity while other input runs.
    let completion = session.engine().unwrap().engine.take_posted().unwrap();
    assert_eq!(completion.len(), 1);
    let clock = std::time::Instant::now();
    for _ in 0..presses {
        press(raw, &shown, &target);
        run_press(raw);
    }
    assert!(session
        .engine()
        .unwrap()
        .engine
        .restore_posted(completion)
        .is_ok());
    run_press(raw);
    press(raw, &shown, &target);
    run_press(raw);
    let mut accepted = false;
    assert!(
        unsafe {
            captured::exact_clock_shown_field_verdict(
                raw,
                1,
                &mut cursor,
                &mut accepted,
                &mut false,
            )
        },
        "the completion record must still be readable"
    );
    assert!(accepted);
    assert_eq!(cursor as u64, start + presses + 1);
    assert_eq!(field_slots(&mut session)[1], r#""settled""#);
    press(raw, &shown, &target);
    run_press(raw);
    assert_eq!(session.engine().unwrap().engine.call_turns(0).count(), 1);
    eprintln!(
        "{} turns before the completion verdict and one after in {:?}",
        presses + 2,
        clock.elapsed()
    );
}

#[test]
#[cfg(exact_native)]
fn a_refused_acknowledgement_ends_the_completion_read() {
    for presses in [12, 100] {
        check_refused_acknowledgement(presses, false);
    }
}

#[test]
#[cfg(exact_native)]
#[should_panic(expected = "a refused acknowledgement must end the read")]
fn reading_after_a_refused_acknowledgement_retains_finished_turns() {
    check_refused_acknowledgement(100, true);
}

#[cfg(exact_native)]
fn check_refused_acknowledgement(presses: usize, keep_reading: bool) {
    let (mut session, shown, field, target, ack) = field_and_press(false);
    let raw = (&mut session as *mut SelectedSession).cast();
    queue_completion(raw, &shown, &field, ack);
    let wrong = Acknowledgement::new(ack.session.wrapping_add(1), ack.revision, ack.generation);
    assert!(!unsafe { exact_session_acknowledge(raw, &wrong) });
    if keep_reading {
        session.read_turns();
    }
    let clock = std::time::Instant::now();
    run_press(raw);
    for _ in 0..presses {
        press(raw, &shown, &target);
        run_press(raw);
    }
    let count = session.engine().unwrap().engine.call_turns(0).count();
    eprintln!(
        "refused acknowledgement and {} turns: {count} records in {:?}",
        presses + 1,
        clock.elapsed()
    );
    assert_eq!(count, 1, "a refused acknowledgement must end the read");
}

#[test]
#[cfg(exact_native)]
fn a_field_completion_reports_an_aborted_commit_and_ends_the_read() {
    let (mut session, shown, field, target, ack) = field_and_press(true);
    let raw = (&mut session as *mut SelectedSession).cast();
    let mut cursor = queue_completion(raw, &shown, &field, ack);
    let mut ran = false;
    assert!(!unsafe { captured::both::run_shown(raw, &mut ran) } && ran);
    assert_eq!(
        session.error_output(),
        b"turn CommitRefused; inspect the engine record"
    );
    let mut accepted = true;
    let mut read_only = true;
    assert!(unsafe {
        captured::exact_clock_shown_field_verdict(
            raw,
            1,
            &mut cursor,
            &mut accepted,
            &mut read_only,
        )
    });
    assert!(!accepted && !read_only);
    assert_eq!(field_slots(&mut session)[1], r#""""#);
    press(raw, &shown, &target);
    run_press(raw);
    assert_eq!(session.engine().unwrap().engine.call_turns(0).count(), 1);
}

#[test]
#[cfg(exact_native)]
fn keeping_survives_a_field_verdict_and_a_refused_acknowledgement() {
    let (mut session, shown, field, target, ack) = field_and_press(false);
    let raw = (&mut session as *mut SelectedSession).cast();
    unsafe { captured::both::exact_session_keep_turns(raw) };
    let first = session.engine().unwrap().engine.next_turn_index();
    let mut cursor = queue_completion(raw, &shown, &field, ack);
    run_press(raw);
    let mut accepted = false;
    assert!(unsafe {
        captured::exact_clock_shown_field_verdict(raw, 1, &mut cursor, &mut accepted, &mut false)
    });
    assert!(accepted);
    queue_completion(raw, &shown, &field, ack);
    let wrong = Acknowledgement::new(ack.session, ack.revision.wrapping_add(1), ack.generation);
    assert!(!unsafe { exact_session_acknowledge(raw, &wrong) });
    run_press(raw);
    press(raw, &shown, &target);
    run_press(raw);
    let turns = session.engine().unwrap().turns(0);
    assert_eq!(turns.len() as u64, first + 3);
    assert_eq!(turns[0].index, 0);
}

#[cfg(exact_native)]
fn edit_and_complete(
    session: &mut SelectedSession,
    shown: &ShownIdentity,
    field: &mut Target,
    ack: &mut Acknowledgement,
    interaction: u32,
    (original, settled): (&str, &str),
    secure: bool,
) {
    let raw = (session as *mut SelectedSession).cast();
    for completion in [false, true] {
        let mut queued = false;
        let arena = format!("{original}{settled}");
        let accepted = unsafe {
            if completion {
                captured::exact_clock_shown_field_completed_with_cursor(
                    raw,
                    field,
                    shown,
                    ack.generation,
                    interaction,
                    original.len() as u32,
                    arena.as_ptr(),
                    arena.len(),
                    secure,
                    &mut queued,
                    &mut 0,
                )
            } else {
                captured::exact_clock_shown_text_with_capture(
                    raw,
                    field,
                    shown,
                    settled.as_ptr(),
                    settled.len(),
                    secure,
                    &mut queued,
                )
            }
        };
        assert!(accepted && queued);
        run_press(raw);
        let engine = &session.engine().unwrap().engine;
        assert_eq!(engine.latest_turn().unwrap().verdict, Verdict::Accepted);
        if let Some(frame) = session.take() {
            let h = frame.header;
            field.revision = h.revision;
            *ack = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(
                session.engine().unwrap().acknowledge(*ack),
                Verdict::Accepted
            );
        }
    }
}

#[cfg(exact_native)]
#[test]
fn completing_a_public_replacement_redacts_its_private_start_only_once() {
    for protected in [true, false] {
        let kind = if protected { "password" } else { "text" };
        let source = BOTH_READERS.replace(
            "input input=edit",
            &format!(r#"input type=(edits == 0 ? "{kind}" : "text") value=during input=edit"#),
        ) + "      text changes.toString()\n";
        let (mut session, shown, mut field, mut ack) = field_reader_plan(&source, None);
        for (interaction, original, settled) in [
            (1, "", "sample"),
            (2, "sample", "public"),
            (3, "public", "next"),
        ] {
            edit_and_complete(
                &mut session,
                &shown,
                &mut field,
                &mut ack,
                interaction,
                (original, settled),
                protected && interaction == 1,
            );
            let engine = &session.engine().unwrap().engine;
            let turn = engine.latest_turn().unwrap();
            let arena = format!("{original}{settled}");
            let Cause::Event(Event::Observed { record, value }) = &turn.cause else {
                panic!("missing completion")
            };
            let private = protected && interaction <= 2;
            assert_eq!(
                value,
                if private { &[] } else { arena.as_bytes() },
                "session {interaction}"
            );
            assert_eq!(
                record.value_offset as usize,
                if private { 0 } else { original.len() }
            );
            assert_eq!(
                record.value_count as usize,
                if private { 0 } else { settled.len() }
            );
            assert_eq!(
                turn.writes.iter().any(|w| w.value.contains(settled)),
                !private
            );
            assert_eq!(
                engine.state(&["after".into(), "changes".into()]).unwrap(),
                [format!("{settled:?}"), interaction.to_string()]
            );
        }
    }
}

#[cfg(exact_native)]
#[test]
fn a_queued_field_completion_survives_an_unrelated_reply_and_acknowledgement() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("exact-field-reply-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir_all(dir.join("modules/demo")).unwrap();
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"name":"Test","id":"test.demo"},"packages":["local/demo"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("modules/demo/module.contract"),
        "module:\n  async preview() -> string\n",
    )
    .unwrap();
    let plan = contract::compile_path_source(
        &dir.join("app.contract"),
        r#"use preview from "local/demo"
component App
  mutation answer as shape string
  derive display = match answer { case some(v) => v, case none => "" }
  state during = ""
  state after = ""
  action edit(value: string)
    during = value
    send answer = preview()
  action finish(value: string)
    after = after + value
  view
    column
      if display != "remove"
        input input=edit change=finish disabled=(display == "disable") testId="field" aria-label="Field"
      text during + display
"#,
    );
    fs::remove_dir_all(dir).unwrap();
    let plan = plan.unwrap().encode();
    for (reply, park) in [
        ("ready", false),
        ("ready", true),
        ("disable", false),
        ("remove", false),
        ("remove", true),
        ("late", false),
        ("refuse", false),
    ] {
        let (mut session, shown, mut field, _) = field_reader_bytes(&plan, None);
        let raw = (&mut session as *mut SelectedSession).cast();
        let mut queued = false;
        let text = b"settled";
        assert!(
            unsafe {
                captured::both::text(raw, &field, &shown, text.as_ptr(), text.len(), &mut queued)
            } && queued
        );
        run_press(raw);
        let h = session.take().unwrap().header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        field.revision = h.revision;
        let call = session.engine().unwrap().engine.take_calls().pop().unwrap();
        let mut cursor;
        if reply == "refuse" {
            cursor = queue_completion(raw, &shown, &field, ack);
            assert_eq!(session.engine().unwrap().refuse(ack), Verdict::Accepted);
        } else {
            assert_eq!(
                session.engine().unwrap().acknowledge(ack),
                Verdict::Accepted
            );
            cursor = if reply == "late" {
                0
            } else {
                queue_completion(raw, &shown, &field, ack)
            };
        }
        let parked = park.then(|| {
            let input = session.engine().unwrap().engine.park_input().unwrap();
            assert!(input.edits(field));
            input
        });
        let answer = Reply::Called(Ok(exact_plan::Value::str(reply).to_bytes()));
        assert_eq!(
            session
                .engine()
                .unwrap()
                .engine
                .deliver(&call.capability, answer),
            Verdict::Accepted
        );
        let next = session.take().unwrap().header;
        assert!(next.revision > field.revision);
        let newer = Acknowledgement::new(next.session, next.revision, next.generation);
        assert_eq!(
            session.engine().unwrap().acknowledge(newer),
            Verdict::Accepted
        );
        if reply == "late" {
            cursor = queue_completion(raw, &shown, &field, ack);
        }
        let mut delivered = false;
        if let Some(input) = parked {
            let verdict = session.engine().unwrap().engine.run_parked_with_delivery(
                input,
                &mut delivered,
                None,
            );
            assert_eq!(
                verdict,
                if reply == "ready" {
                    Verdict::Accepted
                } else {
                    Verdict::Dropped
                }
            );
        } else {
            assert!(unsafe {
                captured::both::run_shown_with_delivery(raw, &mut false, &mut delivered)
            });
        }
        let expected = reply == "ready";
        assert_eq!(delivered, expected, "{reply}");
        let mut accepted = !expected;
        assert!(unsafe {
            captured::exact_clock_shown_field_verdict(
                raw,
                1,
                &mut cursor,
                &mut accepted,
                &mut false,
            )
        });
        assert_eq!(accepted, expected, "{reply}");
        let engine = &mut session.engine().unwrap().engine;
        assert_eq!(
            engine.state(&["after".into()]).unwrap(),
            [if expected { r#""settled""# } else { r#""""# }]
        );
        assert_eq!(engine.run(), Verdict::Idle);
    }
}

#[cfg(exact_native)]
#[test]
fn plain_text_enqueued_during_reveal_keeps_the_displayed_privacy() {
    for (ack_first, old_editor) in [(false, true), (true, true), (true, false)] {
        let (mut session, shown, mut field, _) = field_reader_plan(REVEAL_FIELD, None);
        session.keep_turns();
        let raw = (&mut session as *mut SelectedSession).cast();
        let engine = &mut session.engine().unwrap().engine;
        let Answered::Node(Some(node)) = engine
            .sync(Question::Find {
                test_id: "reveal".into(),
            })
            .unwrap()
        else {
            panic!("reveal missing")
        };
        press(
            raw,
            &shown,
            &Target::new(field.revision, node, engine.node_generation(node).unwrap()),
        );
        run_press(raw);
        let h = session.take().unwrap().header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        if ack_first {
            assert_eq!(
                session.engine().unwrap().acknowledge(ack),
                Verdict::Accepted
            );
        }
        if !old_editor {
            field.revision = h.revision;
        }
        let sample = "delayed-edit";
        let mut queued = false;
        assert!(
            unsafe {
                captured::both::text(
                    raw,
                    &field,
                    &shown,
                    sample.as_ptr(),
                    sample.len(),
                    &mut queued,
                )
            } && queued
        );
        if !ack_first {
            assert_eq!(
                session.engine().unwrap().acknowledge(ack),
                Verdict::Accepted
            );
        }
        run_press(raw);
        let turn = session.engine().unwrap().engine.latest_turn().unwrap();
        let Cause::Event(Event::Shown { input, .. }) = &turn.cause else {
            panic!("expected shown edit")
        };
        assert!(
            matches!(input.as_ref(), Event::Text { text, .. } if text.is_empty() == old_editor)
        );
        assert_eq!(turn.writes[0].value.contains(sample), !old_editor);
        let next = session.take().unwrap().header;
        assert_eq!(
            session.engine().unwrap().acknowledge(Acknowledgement::new(
                next.session,
                next.revision,
                next.generation
            )),
            Verdict::Accepted
        );
        field.revision = next.revision;
        assert!(
            unsafe {
                exact_clock_shown_submit(
                    raw,
                    &field,
                    (&shown as *const ShownIdentity).cast(),
                    &mut queued,
                )
            } && queued
        );
        run_press(raw);
        let engine = &session.engine().unwrap().engine;
        assert_eq!(
            engine.latest_turn().unwrap().writes[0]
                .value
                .contains(sample),
            !old_editor
        );
        assert_eq!(
            engine.state(&["sent".into()]).unwrap(),
            [format!("{sample:?}")]
        );
    }
}

#[test]
fn a_recovered_button_keeps_older_accepted_callbacks_but_never_revives_a_refusal() {
    let source = COUNTER.replace("text \"Press\"", "text count.toString()");
    let (mut session, original) = mounted_press(&source);
    session.keep_turns();
    let raw = (&mut session as *mut SelectedSession).cast();
    let shown = session.engine().unwrap().engine.shown_identity();
    press(raw, &shown, &original);
    run_press(raw);
    let h = session.take().unwrap().header;
    let refused = Target {
        revision: h.revision,
        ..original
    };
    press(raw, &shown, &refused);
    assert!(session.refuse_revision(Acknowledgement::new(h.session, h.revision, h.generation)));
    let recovery = session.take().unwrap().header;
    assert!(session.acknowledge_revision(Acknowledgement::new(
        recovery.session,
        recovery.revision,
        recovery.generation
    )));
    press(raw, &shown, &original);
    press(raw, &shown, &refused);
    press(
        raw,
        &shown,
        &Target {
            revision: recovery.revision,
            ..original
        },
    );
    for expected in [false, true, false, true] {
        let mut delivered = false;
        assert!(unsafe {
            captured::both::run_shown_with_delivery(raw, &mut false, &mut delivered)
        });
        assert_eq!(delivered, expected);
    }
    let engine = &mut session.engine().unwrap().engine;
    assert_eq!(engine.latest_turn().unwrap().writes[0].value, "3");
    assert_eq!(engine.run(), Verdict::Idle);
}

#[cfg(exact_native)]
#[test]
fn a_refused_field_cannot_edit_submit_or_finish_after_recovery() {
    let source = r#"component App:
  state draft = ""
  state count = 0
  action edit(value: string):
    draft = value
  action tick:
    count = count + 1
  view:
    column:
      input value=draft input=edit submit=tick blur=tick testId="field" aria-label="Field"
      text count.toString()
"#;
    for kind in ["text", "blur", "submit"] {
        let (mut session, shown, field, _) = field_reader_plan(source, None);
        let post = |s: &mut SelectedSession, revision: u64, kind: &str| {
            let target = Target { revision, ..field };
            let input = match kind {
                "text" => Event::Text {
                    node: field.node,
                    text: "late".into(),
                },
                "blur" => Event::Native {
                    target,
                    kind: exact_scene::NativeEvent::Blur,
                    request: 0,
                    value: String::new(),
                },
                _ => Event::Submit { target },
            };
            assert_eq!(
                s.engine()
                    .unwrap()
                    .engine
                    .post_shown(shown, revision, field.generation, input),
                Verdict::Queued
            );
        };
        post(&mut session, field.revision, "submit");
        let raw = (&mut session as *mut SelectedSession).cast();
        run_press(raw);
        let h = session.take().unwrap().header;
        post(&mut session, h.revision, kind);
        assert!(session.refuse_revision(Acknowledgement::new(h.session, h.revision, h.generation)));
        let h2 = session.take().unwrap().header;
        assert!(session.acknowledge_revision(Acknowledgement::new(
            h2.session,
            h2.revision,
            h2.generation
        )));
        post(&mut session, h.revision, kind);
        post(&mut session, h2.revision, kind);
        for expected in [false, false, true] {
            let mut delivered = false;
            assert!(unsafe {
                captured::both::run_shown_with_delivery(raw, &mut false, &mut delivered)
            });
            assert_eq!(delivered, expected, "{kind}");
        }
    }
}

#[cfg(exact_native)]
#[test]
fn a_readonly_field_rejects_change_without_canceling_return() {
    for stage in [
        "editable",
        "queued",
        "published",
        "publishing",
        "unlock",
        "fresh",
        "timer",
        "disabled",
    ] {
        let lock = if stage == "disabled" {
            "disabled"
        } else {
            "readonly"
        };
        let timer = if stage == "timer" {
            "  task alarm mount:\n    after(5, lock)\n"
        } else {
            ""
        };
        let locked = stage == "unlock";
        let source = format!(
            r#"component App:
  state locked = {locked}
  state copied = ""
  state sent = 0
  action lock:
    locked = !locked
  action finish(value: string):
    copied = value
  action send:
    sent = sent + 1
{timer}  view:
    column:
      input {lock}=locked value="settled" input=finish change=finish submit=send testId="field" aria-label="Field"
      button "Lock" press=lock testId="lock"
      text copied
"#
        );
        let (mut session, shown, mut field, ack) = field_reader_plan(&source, None);
        session.keep_turns();
        let raw = (&mut session as *mut SelectedSession).cast();
        let clock = if stage == "timer" {
            let clock = fixture_clock(&mut session, 0.);
            let _arm = session.engine().unwrap().engine.armed_deadline().unwrap();
            clock.set(6.);
            Some(clock)
        } else {
            None
        };
        if !matches!(stage, "timer" | "editable") {
            let engine = &mut session.engine().unwrap().engine;
            let Answered::Node(Some(node)) = engine
                .sync(Question::Find {
                    test_id: "lock".into(),
                })
                .unwrap()
            else {
                panic!("missing button")
            };
            press(
                raw,
                &shown,
                &Target::new(field.revision, node, engine.node_generation(node).unwrap()),
            );
        }
        let publish_lock = |s: &mut SelectedSession| {
            let h = s.take().unwrap().header;
            assert!(s.acknowledge_revision(Acknowledgement::new(
                h.session,
                h.revision,
                h.generation
            )));
            h.revision
        };
        if matches!(stage, "fresh" | "publishing") {
            run_press(raw);
        }
        if stage == "fresh" {
            field.revision = publish_lock(&mut session);
        }
        let mut cursor = queue_completion(raw, &shown, &field, ack);
        if matches!(stage, "queued" | "disabled" | "published" | "unlock") {
            run_press(raw);
        }
        if matches!(stage, "published" | "publishing" | "unlock") {
            publish_lock(&mut session);
        }
        if let Some(clock) = clock {
            clock.set(10.);
        }
        let mut committed = false;
        assert!(unsafe {
            captured::both::run_shown_with_delivery(raw, &mut false, &mut committed)
        });
        assert_eq!(committed, stage == "editable", "{stage}");
        let mut reported = !committed;
        let mut read_only = false;
        assert!(unsafe {
            captured::exact_clock_shown_field_verdict(
                raw,
                1,
                &mut cursor,
                &mut reported,
                &mut read_only,
            )
        });
        assert_eq!(reported, committed);
        assert_eq!(
            read_only,
            !matches!(stage, "editable" | "disabled"),
            "{stage}"
        );
        let engine = &mut session.engine().unwrap().engine;
        assert_eq!(
            engine.state(&["copied".into()]).unwrap()[0],
            if committed { r#""settled""# } else { r#""""# }
        );
        assert_eq!(
            engine.post_shown(
                shown,
                field.revision,
                field.generation,
                Event::Text {
                    node: field.node,
                    text: "next".into()
                }
            ),
            Verdict::Queued
        );
        let mut edited = false;
        assert!(unsafe { captured::both::run_shown_with_delivery(raw, &mut false, &mut edited) });
        assert_eq!(edited, matches!(stage, "editable" | "unlock"), "{stage}");
        let engine = &mut session.engine().unwrap().engine;
        let mut submitted = false;
        if reported || read_only {
            assert_eq!(
                engine.post_shown(
                    shown,
                    field.revision,
                    field.generation,
                    Event::Submit { target: field }
                ),
                Verdict::Queued
            );
            assert!(unsafe {
                captured::both::run_shown_with_delivery(raw, &mut false, &mut submitted)
            });
        }
        assert_eq!(submitted, stage != "disabled", "{stage}");
        let state = session
            .engine()
            .unwrap()
            .engine
            .state(&["copied".into(), "sent".into()])
            .unwrap();
        assert_eq!(state[0], if edited { r#""next""# } else { r#""""# });
        assert_eq!(state[1], if submitted { "1" } else { "0" });
    }
}

#[cfg(exact_native)]
#[test]
fn resize_preserves_the_return_completion_without_a_clock() {
    let source = r#"component App:
  state visible = true
  state changes = 0
  state sends = 0
  action remove:
    visible = false
  action edited(value: string):
    changes = changes + 100
  action changed(value: string):
    changes = changes + 1
  action send:
    sends = sends + 1
  view:
    column:
      if visible:
        input value="settled" input=edited change=changed submit=send testId="field" aria-label="Field"
      button "Remove" press=remove testId="remove"
      text changes.toString()
"#;
    for retire in [false, true] {
        let (mut session, shown, field, ack) = field_reader_plan(source, None);
        let raw = (&mut session as *mut SelectedSession).cast();
        if retire {
            let loaded = session.engine().unwrap();
            let Answered::Node(Some(node)) = loaded
                .sync(Question::Find {
                    test_id: "remove".into(),
                })
                .unwrap()
            else {
                panic!("missing remove button")
            };
            press(
                raw,
                &shown,
                &Target::new(
                    ack.revision,
                    node,
                    loaded.engine.node_generation(node).unwrap(),
                ),
            );
        }
        let mut cursor = queue_completion(raw, &shown, &field, ack);
        let mut accepted = false;
        assert!(!unsafe {
            captured::exact_clock_shown_field_verdict(
                raw,
                1,
                &mut cursor,
                &mut accepted,
                &mut false,
            )
        });
        session.resize(380., 810., 17.).unwrap();
        assert!(!unsafe { captured::both::has_posted_run(raw, 1) });
        let mut read_only = true;
        assert!(unsafe {
            captured::exact_clock_shown_field_verdict(
                raw,
                1,
                &mut cursor,
                &mut accepted,
                &mut read_only,
            )
        });
        assert_eq!(accepted, !retire);
        assert!(!read_only);
        assert!(!unsafe {
            captured::exact_clock_shown_field_verdict(raw, 1, &mut cursor, &mut false, &mut false)
        });
        if accepted {
            let mut queued = false;
            assert!(
                unsafe {
                    exact_clock_shown_submit(
                        raw,
                        &field,
                        (&shown as *const ShownIdentity).cast(),
                        &mut queued,
                    )
                } && queued
            );
            run_press(raw);
        }
        let state = session
            .engine()
            .unwrap()
            .engine
            .state(&["changes".into(), "sends".into()])
            .unwrap();
        assert_eq!(state, if retire { ["0", "0"] } else { ["1", "1"] });
    }
}
#[cfg(exact_native)]
#[test]
fn return_keeps_a_password_private_when_change_restores_the_previous_value() {
    let source = r#"component App:
  state draft = ""
  state previous = ""
  state sent = ""
  state revealed = false
  action edit(value: string):
    previous = draft
    draft = value
    revealed = true
  action check(value: string):
    if value == "revert":
      draft = previous
  action send:
    sent = draft
  view:
    input type=(revealed ? "text" : "password") value=draft input=edit change=check submit=send testId="field" aria-label="Field"
"#;
    for (replacement, expected) in [("revert", "sample"), ("public", "public")] {
        let (mut session, shown, mut field, mut ack) = field_reader_plan(source, None);
        let raw = (&mut session as *mut SelectedSession).cast();
        for (interaction, old, new) in [(1, "", "sample"), (2, "sample", replacement)] {
            edit_and_complete(
                &mut session,
                &shown,
                &mut field,
                &mut ack,
                interaction,
                (old, new),
                interaction == 1,
            );
        }
        let mut queued = false;
        assert!(
            unsafe {
                exact_clock_shown_submit(
                    raw,
                    &field,
                    (&shown as *const ShownIdentity).cast(),
                    &mut queued,
                )
            } && queued
        );
        run_press(raw);
        let engine = &session.engine().unwrap().engine;
        assert_eq!(
            engine.state(&["sent".into()]).unwrap(),
            [format!("{expected:?}")]
        );
        let write = &engine.latest_turn().unwrap().writes[0];
        assert_eq!(
            write.value,
            if expected == "public" {
                "\"public\""
            } else {
                "\"•••\""
            }
        );
    }
}

#[cfg(all(exact_native, exact_app_calls))]
#[test]
fn draining_before_a_wake_or_scroll_keeps_only_the_delivered_return_authority() {
    use exact_apple_session::app_modules::{Notice, Pending};
    use exact_core_engine::{Compiled, CoreEngine};
    use std::fs;
    let dir = std::env::temp_dir().join(format!("exact-drain-modules-{}", std::process::id()));
    fs::create_dir_all(dir.join("modules/demo")).unwrap();
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"name":"Test","id":"test.demo"},"packages":["local/demo"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("modules/demo/module.contract"),
        "module:\n  present preview() -> string\n",
    )
    .unwrap();
    let entry = dir.join("app.contract");
    fs::write(
        &entry,
        r#"use preview from "local/demo"
component App
  mutation timer as shape string
  mutation typed as shape string
  mutation sent as shape string
  action tick
    send timer = preview()
  action edit(value: string)
    send typed = preview()
  action submit
    send sent = preview()
  task start mount
    after(5, tick)
  view
    input input=edit submit=submit testId="field" aria-label="Field"
"#,
    )
    .unwrap();
    let plan = Compiled::new(&entry).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let mut engine = CoreEngine::compiled(&plan, 3).unwrap();
    engine.install_field_policy();
    engine.install_field_submit();
    engine.set_captured_mode(true, true);
    let mut session = Session::prepared::<true>(engine).unwrap();
    let h = session.take().unwrap().header;
    let clock = fixture_clock(&mut session, 0.);
    let engine = &mut session.engine().unwrap().engine;
    let shown = engine.shown_identity();
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let Answered::Node(Some(node)) = engine
        .sync(Question::Find {
            test_id: "field".into(),
        })
        .unwrap()
    else {
        panic!("field missing")
    };
    let target = Target::new(h.revision, node, engine.node_generation(node).unwrap());
    clock.set(6.);
    for event in [
        Event::Submit { target },
        Event::Text {
            node,
            text: "edit".into(),
        },
    ] {
        assert_eq!(
            engine.post_shown(shown, h.revision, target.generation, event),
            Verdict::Queued
        );
    }
    let mut ran = false;
    captured::drain(&mut session, &mut ran).unwrap();
    assert!(ran);
    let calls = Pending::default().collect(&mut session.engine().unwrap().engine, false);
    let gestures = calls
        .iter()
        .map(|n| match n {
            Notice::Start { gesture, .. } => *gesture,
            _ => panic!("unexpected cancellation"),
        })
        .collect::<Vec<_>>();
    assert_eq!(gestures, [false, true, false]);
}
