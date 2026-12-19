use super::*;

const SOURCE: &str = r#"component App
  state during = ""
  state after = ""
  state edits = 0
  state changes = 0
  state sends = 0
  state sent = ""
  action edit(value: string)
    during = value
    edits = edits + 1
  action finish(value: string)
    after = value
    changes = changes + 1
  action send
    sends = sends + 1
    sent = after
  view
    column
      image "symbol:star"
      input input=edit change=finish submit=send testId="field" aria-label="Field"
"#;

struct Measured;
impl Platform for Measured {
    fn measure(&self, _: &str, size: f32, _: f32) -> Metrics {
        Metrics {
            width: size,
            height: size,
            baseline: size,
        }
    }
}

fn field(source: &str) -> (FieldSession, Acknowledgement, Target, ShownIdentity) {
    let plan = contract::compile(source).unwrap().encode();
    let mut session = FieldSession::build::<true>(7, || {
        let mut engine =
            exact_apple_session::core_engine(&plan, 7, Box::new(Measured), DEFAULT_VIEWPORT)?;
        engine.install_field_policy();
        engine.install_field_submit();
        Ok(engine)
    })
    .unwrap();
    // An engine publication need not produce an image publication.
    let first = session.base.take().unwrap().header;
    assert!(session.base.acknowledge_revision(Acknowledgement::new(
        first.session,
        first.revision,
        first.generation
    )));
    session.base.resize(317., 731., 18.).unwrap();
    let raw = ptr::from_mut(&mut session).cast();
    let (ack, shown) = take(raw);
    assert!(unsafe { selected::exact_images_acknowledge(raw, &ack) });
    assert_eq!(
        session.images.inner_revision(ack.revision),
        Some(ack.revision + 1)
    );
    let target = displayed_field(&mut session);
    (session, ack, target, shown)
}

fn take(raw: *mut c_void) -> (Acknowledgement, ShownIdentity) {
    let taken = unsafe { selected::exact_images_take(raw) };
    assert!(!taken.is_null());
    let h = unsafe { Box::from_raw(taken.cast::<Revision>()) }.header;
    let identity = unsafe { selected::exact_images_shown_identity(raw) };
    assert!(!identity.is_null());
    (
        Acknowledgement::new(h.session, h.revision, h.generation),
        unsafe { *Box::from_raw(identity) },
    )
}

fn displayed_field(session: &mut FieldSession) -> Target {
    let Answered::Node(Some(node)) = session
        .base
        .engine()
        .unwrap()
        .sync(Question::Find {
            test_id: "field".into(),
        })
        .unwrap()
    else {
        panic!("missing displayed field")
    };
    let snapshot = session.images.producer.snapshot();
    let item = snapshot.item(node).unwrap();
    Target::new(snapshot.header.revision, node, item.node.generation)
}

fn edit(raw: *mut c_void, target: Target, shown: ShownIdentity) {
    let mut queued = false;
    let text = b"new";
    assert!(
        unsafe {
            selected::exact_images_text(
                raw,
                &target,
                &shown,
                text.as_ptr(),
                text.len(),
                &mut queued,
            )
        } && queued
    );
}

fn complete(
    raw: *mut c_void,
    target: Target,
    shown: ShownIdentity,
    generation: u32,
    original: &str,
    value: &str,
) -> Option<usize> {
    let arena = [original, value].concat();
    let (mut queued, mut cursor) = (true, usize::MAX);
    assert!(unsafe {
        exact_images_clock_shown_field_completed_with_cursor(
            raw,
            &target,
            &shown,
            generation,
            9,
            original.len() as u32,
            arena.as_ptr(),
            arena.len(),
            false,
            &mut queued,
            &mut cursor,
        )
    });
    assert_eq!(queued, cursor != usize::MAX);
    queued.then_some(cursor)
}

fn verdict(raw: *mut c_void, cursor: &mut usize) -> Option<(bool, bool)> {
    let (mut accepted, mut read_only) = (false, false);
    unsafe {
        captured::exact_clock_shown_field_verdict(raw, 9, cursor, &mut accepted, &mut read_only)
    }
    .then_some((accepted, read_only))
}

#[test]
fn image_field_completion_runs_through_the_issuing_publisher() {
    let (mut session, ack, target, shown) = field(SOURCE);
    let raw = ptr::from_mut(&mut session).cast();
    let mut cursor = complete(raw, target, shown, ack.generation, "before", "settled").unwrap();
    assert_eq!(verdict(raw, &mut cursor), None);
    assert!(unsafe {
        exact_images_clock_shown_field_edit_queued(raw, target.node, target.generation)
    });
    // Resize can consume the observation before UIKit's callback, without an armed clock.
    session.base.resize(380., 810., 17.).unwrap();
    assert_eq!(verdict(raw, &mut cursor), Some((true, false)));
    assert_eq!(verdict(raw, &mut cursor), None);
    let engine = &mut session.base.engine().unwrap().engine;
    assert_eq!(engine.run(), Verdict::Idle);
    assert_eq!(
        engine
            .state(&["after".into(), "changes".into(), "edits".into()])
            .unwrap(),
        [r#""settled""#, "1", "0"]
    );
}

#[test]
fn return_follows_queued_edits_and_only_the_live_field_can_settle() {
    for (field_flags, result, changes, sends) in [
        ("", (true, false), "1", "1"),
        ("readonly=(edits > 0)", (false, true), "0", "1"),
        ("disabled=(edits > 0)", (false, false), "0", "0"),
    ] {
        let source = SOURCE.replace(
            "input input=edit",
            &format!("input {field_flags} input=edit"),
        );
        let (mut session, ack, target, shown) = field(&source);
        let raw = ptr::from_mut(&mut session).cast();
        edit(raw, target, shown);
        let mut cursor = complete(raw, target, shown, ack.generation, "old", "new").unwrap();
        session.base.resize(380., 810., 17.).unwrap();
        assert_eq!(
            verdict(raw, &mut cursor),
            None,
            "resize overtook an earlier parked edit"
        );
        assert!(unsafe { selected::exact_images_run(raw) });
        assert_eq!(verdict(raw, &mut cursor), None);
        assert!(unsafe { selected::exact_images_run(raw) });
        assert_eq!(verdict(raw, &mut cursor), Some(result), "{field_flags}");
        if result.0 || result.1 {
            let mut queued = false;
            assert!(
                unsafe { exact_images_clock_shown_submit(raw, &target, &shown, &mut queued) }
                    && queued
            );
            assert!(unsafe { selected::exact_images_run(raw) });
        }
        let engine = &mut session.base.engine().unwrap().engine;
        assert_eq!(
            engine
                .state(&[
                    "edits".into(),
                    "changes".into(),
                    "sends".into(),
                    "sent".into()
                ])
                .unwrap(),
            [
                "1",
                changes,
                sends,
                if result.0 { r#""new""# } else { r#""""# }
            ]
        );
        assert_eq!(engine.run(), Verdict::Idle);
    }
}

#[test]
fn image_change_keeps_the_original_private_after_a_public_edit() {
    let source = SOURCE.replace(
        "input input=edit",
        r#"input type=(edits == 0 ? "password" : "text") value=during input=edit"#,
    );
    let (mut session, mut ack, mut target, mut shown) = field(&source);
    let raw = (&mut session as *mut FieldSession).cast();
    for (text, secure) in [(b"sample", true), (b"public", false)] {
        let mut queued = false;
        assert!(
            unsafe {
                exact_images_clock_shown_text_with_capture(
                    raw,
                    &target,
                    &shown,
                    text.as_ptr(),
                    text.len(),
                    secure,
                    &mut queued,
                )
            } && queued
        );
        let mut delivered = false;
        session.run::<0>(&mut false, &mut delivered).unwrap();
        assert!(delivered);
        (ack, shown) = take(raw);
        assert!(unsafe { selected::exact_images_acknowledge(raw, &ack) });
        target.revision = ack.revision;
    }
    let mut cursor = complete(raw, target, shown, ack.generation, "sample", "public").unwrap();
    assert!(unsafe { selected::exact_images_run(raw) });
    assert_eq!(verdict(raw, &mut cursor), Some((true, false)));
    let engine = &mut session.base.engine().unwrap().engine;
    assert_eq!(engine.state(&["after".into()]).unwrap(), ["\"public\""]);
    let last = engine.latest_turn().unwrap();
    assert!(matches!(&last.cause, Cause::Event(Event::Observed {value,..}) if value.is_empty()));
    assert!(last.writes.iter().all(|w| w.value == "\"•••\""));
}

#[test]
fn image_completion_rejects_unknown_revisions_and_foreign_or_rebound_owners() {
    let (mut session, ack, target, shown) = field(SOURCE);
    let (_, _, _, foreign) = field(SOURCE);
    assert_ne!(foreign, shown);
    let raw = ptr::from_mut(&mut session).cast();
    let start = session.base.engine().unwrap().engine.next_turn_index();
    for (owner, candidate) in [
        (foreign, target),
        (
            shown,
            Target {
                revision: 0,
                ..target
            },
        ),
        (
            shown,
            Target {
                revision: ack.revision + 1,
                ..target
            },
        ),
        (
            shown,
            Target {
                generation: target.generation + 1,
                ..target
            },
        ),
    ] {
        assert_eq!(
            complete(raw, candidate, owner, ack.generation, "", "late"),
            None
        );
    }
    assert_eq!(
        session.base.engine().unwrap().engine.next_turn_index(),
        start
    );
    assert!(!session.field_edit_queued(target));
    let mut cursor = complete(
        raw,
        target,
        shown,
        ack.generation.wrapping_sub(1),
        "",
        "late",
    )
    .unwrap();
    assert!(unsafe { selected::exact_images_run(raw) });
    assert_eq!(verdict(raw, &mut cursor), Some((false, false)));
    let mut cursor = complete(raw, target, shown, ack.generation, "é", "é").unwrap();
    assert!(unsafe { selected::exact_images_run(raw) });
    assert_eq!(verdict(raw, &mut cursor), Some((true, false)));
    let engine = &mut session.base.engine().unwrap().engine;
    assert_eq!(
        engine.state(&["changes".into(), "edits".into()]).unwrap(),
        ["0", "0"]
    );
    assert_eq!(engine.next_turn_index(), start + 2);
}

#[test]
fn an_admitted_completion_keeps_its_mapping_but_never_changes_a_replacement() {
    for replace in [false, true] {
        let field_line = SOURCE
            .lines()
            .find(|line| line.contains("input input="))
            .unwrap();
        let source = if replace {
            SOURCE.replace(
                field_line,
                &format!("      if edits == 0\n  {field_line}\n      else\n  {field_line}"),
            )
        } else {
            SOURCE.replace("input input=", "input value=during input=")
        };
        let (mut session, ack, target, shown) = field(&source);
        let raw = ptr::from_mut(&mut session).cast();
        edit(raw, target, shown);
        let mut cursor = complete(raw, target, shown, ack.generation, "", "new").unwrap();
        assert!(unsafe { selected::exact_images_run(raw) });
        let (next, current) = take(raw);
        assert!(next.revision > ack.revision);
        assert!(unsafe { selected::exact_images_acknowledge(raw, &next) });
        assert_eq!(verdict(raw, &mut cursor), None);
        assert!(unsafe { selected::exact_images_run(raw) });
        assert_eq!(verdict(raw, &mut cursor), Some((!replace, false)));
        let engine = &mut session.base.engine().unwrap().engine;
        assert_eq!(
            engine
                .state(&["edits".into(), "changes".into(), "sends".into()])
                .unwrap(),
            ["1", if replace { "0" } else { "1" }, "0"]
        );
        let fresh = displayed_field(&mut session);
        assert_eq!(
            (target.node, target.generation) != (fresh.node, fresh.generation),
            replace
        );
        // A new post cannot borrow the preceding mapping, even for the same mount.
        assert_eq!(
            complete(raw, target, shown, ack.generation, "", "late"),
            None
        );
        if replace {
            let stale = Target {
                revision: next.revision,
                ..target
            };
            assert_eq!(
                complete(raw, stale, current, next.generation, "", "late"),
                None
            );
            let mut queued = true;
            assert!(
                unsafe { exact_images_clock_shown_submit(raw, &stale, &current, &mut queued) }
                    && !queued
            );
        }
        let mut cursor = complete(raw, fresh, current, next.generation, "new", "fresh").unwrap();
        assert!(unsafe { selected::exact_images_run(raw) });
        assert_eq!(verdict(raw, &mut cursor), Some((true, false)));
    }
}

#[test]
fn a_refused_in_flight_observation_gets_one_rejection_even_after_recovery() {
    let (mut session, _, target, _) = field(SOURCE);
    let raw = ptr::from_mut(&mut session).cast();
    session.base.resize(380., 810., 17.).unwrap();
    let (flight, shown) = take(raw);
    let pending = Target {
        revision: flight.revision,
        ..target
    };
    let mut cursor = complete(raw, pending, shown, flight.generation, "", "refused").unwrap();
    assert!(unsafe { selected::exact_images_refuse(raw, &flight) });
    let (next, current) = take(raw);
    assert!(unsafe { selected::exact_images_acknowledge(raw, &next) });
    assert!(unsafe { selected::exact_images_run(raw) });
    assert_eq!(verdict(raw, &mut cursor), Some((false, false)));
    assert_eq!(verdict(raw, &mut cursor), None);
    assert_eq!(
        complete(raw, pending, shown, flight.generation, "", "late"),
        None
    );
    let fresh = displayed_field(&mut session);
    let mut cursor = complete(raw, fresh, current, next.generation, "", "recovered").unwrap();
    assert!(unsafe { selected::exact_images_run(raw) });
    assert_eq!(verdict(raw, &mut cursor), Some((true, false)));
    let engine = &mut session.base.engine().unwrap().engine;
    assert_eq!(
        engine.state(&["changes".into(), "after".into()]).unwrap(),
        ["1", r#""recovered""#]
    );
}

#[test]
fn a_later_image_input_parks_completion_without_losing_its_verdict() {
    let (mut session, ack, target, shown) = field(SOURCE);
    let raw = ptr::from_mut(&mut session).cast();
    let mut cursor = complete(raw, target, shown, ack.generation, "é", "e\u{301}").unwrap();
    let start = cursor;
    edit(raw, target, shown);
    assert!(session.field_edit_queued(target));
    let mut ran = false;
    session.drain::<0>(&mut ran).unwrap();
    assert!(ran && session.pending.is_empty());
    assert!(!session.base.field_edit_queued(target));
    assert!(session.field_edit_queued(target));
    let engine = &mut session.base.engine().unwrap().engine;
    assert_eq!(engine.next_turn_index() as usize, start + 2);
    assert_eq!(
        engine.state(&["changes".into(), "edits".into()]).unwrap(),
        ["1", "1"]
    );
    let mut other = cursor;
    assert!(!unsafe {
        captured::exact_clock_shown_field_verdict(raw, 10, &mut other, &mut false, &mut false)
    });
    assert_eq!(verdict(raw, &mut cursor), Some((true, false)));
    assert_eq!(cursor, start + 1);
    assert_eq!(verdict(raw, &mut cursor), None);
    let publication = session.take(false).cast::<Revision>();
    if !publication.is_null() {
        drop(unsafe { Box::from_raw(publication) });
    }
    assert!(!session.field_edit_queued(target));
}
