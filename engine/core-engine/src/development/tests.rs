use super::*;

fn compile(dir: &tempfile::TempDir, source: &str) -> Compiled {
    let entry = dir.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    Compiled::new(&entry).unwrap()
}

fn find(engine: &mut CoreEngine, id: &str) -> u32 {
    match engine.sync(Question::Find { test_id: id.into() }).unwrap() {
        Answered::Node(Some(node)) => node,
        _ => panic!("{id} missing"),
    }
}

/// A design edit must leave menu choices available to the hostless runner.
#[test]
fn an_authored_menu_survives_a_design_edit() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    main:
      button "Open" popovertarget="choices" testId="open"
      column id="choices" role="menu" popover="auto":
        button "Pick" press=pick testId="choice"
"#,
    );
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "open");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    engine.replace_design_plan(&app.plan().encode()).unwrap();
    let h = engine.take_revision().unwrap().unwrap().header;
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let node = find(&mut engine, "choice");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["picked".into()]).unwrap(), ["true"]);
}

#[test]
fn compiled_engine_reads_screen_state_scene_and_exclusions() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(
        &dir,
        r#"component App
  state count = 0
  state open = false
  action inc
    count = count + 1
    open = true
  view
    column
      text "Count: " + count.toString() testId="label"
      button "Bump" testId="bump" press=inc
      if open
        text "Opened" testId="opened"
"#,
    );
    let mut engine = CoreEngine::compiled(&compiled, 1).unwrap();
    engine.open("/").unwrap();
    assert_eq!(engine.screen().unwrap(), ["Count: 0", "Bump"]);
    assert_eq!(engine.state(&["count".into()]).unwrap(), ["0"]);
    assert!(engine.declared(Declaration::Slot, "count").is_some());
    assert!(engine.declared(Declaration::Action, "inc").is_some());
    assert!(engine
        .scene()
        .iter()
        .any(|m| m.test_id.as_deref() == Some("bump")));
    let excluded = engine.excluded("opened").unwrap();
    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].kind, "condition");
    assert_eq!(excluded[0].now, "false");
    assert_eq!(excluded[0].reads, ["open"]);

    let bump = find(&mut engine, "bump");
    let turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node: bump }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.screen().unwrap(), ["Count: 1", "Bump", "Opened"]);
    assert_eq!(engine.state(&["count".into()]).unwrap(), ["1"]);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.target.as_deref(), Some("bump"));
    assert_eq!(detail.handler.as_deref(), Some("inc"));
    assert_eq!(detail.old[0].as_deref(), Some("0"));
    assert!(engine.excluded("opened").unwrap().is_empty());
}

#[test]
fn authored_tests_record_committed_clipboard_text_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let app = compile(
        &dir,
        r#"component App:
  state label = "First"
  action copy:
    copyText(label)
    copyText("Second")
  view:
    button "Copy" press=copy testId="copy"
"#,
    );
    assert!(CoreEngine::compiled(&app, 1).is_err());
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"grants":["clipboard.write"]}"#,
    )
    .unwrap();
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "copy");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let mut writes = Vec::new();
    engine.take_clipboard_writes(|text| writes.push(text.to_owned()));
    assert_eq!(writes, ["First", "Second"]);
    engine.take_clipboard_writes(|_| panic!("delivered twice"));
}

#[test]
fn clipboard_package_writes_share_the_committed_command_order() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    use exact_core_plan::clipboard_identity::PACKAGE_ID;
    let manifest = serde_json::json!({
        "name": "Notes", "app": {"name":"Notes","id":"org.example.notes"},
        "packages": [PACKAGE_ID], "grants": ["clipboard.write"]
    });
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(
        &entry,
        format!(
            r#"use writeText as copy from "{PACKAGE_ID}"

component App:
  state message = "second"
  action save:
    copyText("first")
    copy(text=message)
    copyText("third")
  view:
    button "Copy" press=save testId="copy"
"#
        ),
    )
    .unwrap();
    let app = Compiled::new(&entry).unwrap();
    let links = exact_core_link::emit_uikit(app.plan(), false, false, false, false).unwrap();
    assert!(links.contains("clipboard: Some(exact_core_plan::admit_clipboard::<true>)"));
    let mut other = app.plan().clone();
    assert!(exact_core_plan::clipboard_command(&other, "writeText"));
    let row = other.modules.first_mut().unwrap();
    row.package = row.extension;
    assert!(!exact_core_plan::clipboard_command(&other, "writeText"));
    let mut engine = CoreEngine::compiled_for_test(&app, 1, false).unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "copy");
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let mut writes = Vec::new();
    engine.take_clipboard_writes(|text| writes.push(text.to_owned()));
    assert_eq!(writes, ["first", "second", "third"]);
    engine.take_clipboard_writes(|_| panic!("delivered twice"));

    let unused = std::fs::read_to_string(&entry)
        .unwrap()
        .replace(" press=save", "");
    std::fs::write(&entry, unused).unwrap();
    let dormant = Compiled::new(&entry).unwrap();
    assert!(!exact_core_plan::clipboard_writer_required(dormant.plan()));
    let links = exact_core_link::emit_uikit(dormant.plan(), false, false, false, false).unwrap();
    assert!(links.contains("clipboard: Some(exact_core_plan::admit_clipboard::<true>)"));
}

const SWITCH: &str = r#"component App:
  state shared = false
  action toggle(next: bool):
    shared = next
  view:
    column:
      input type="checkbox" switch aria-label="Share" checked=shared change=toggle testId="toggle"
"#;

#[test]
fn change_only_switch_press_toggles_and_records_handler_detail() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(&dir, SWITCH);
    let mut engine = if cfg!(exact_native) {
        CoreEngine::compiled_for_test(&compiled, 1, false)
    } else {
        CoreEngine::compiled(&compiled, 1)
    }
    .unwrap();
    engine.open("/").unwrap();
    let node = find(&mut engine, "toggle");
    let turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.target.as_deref(), Some("toggle"));
    assert_eq!(detail.handler.as_deref(), Some("toggle"));

    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["false"]);
}

#[cfg(exact_native)]
#[test]
fn change_only_switch_press_does_not_toggle_back_under_exact_native() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = compile(&dir, SWITCH);
    let mut engine = CoreEngine::compiled(&compiled, 1).unwrap();
    let identity = engine.shown_identity();
    engine.open("/").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    let sync_scene = |engine: &mut CoreEngine, scene: &mut exact_scene::Snapshot| {
        if let Some(rev) = engine.take_revision().unwrap() {
            scene.apply(&rev).unwrap();
            assert_eq!(
                engine.acknowledge(Acknowledgement::new(
                    rev.header.session,
                    rev.header.revision,
                    rev.header.generation,
                )),
                Verdict::Accepted
            );
        }
    };
    sync_scene(&mut engine, &mut scene);
    let node = find(&mut engine, "toggle");
    let generation = scene.item(node).expect("switch in scene").node.generation;
    let target = Target::new(scene.header.revision, node, generation);
    // UIKit `UISwitch` fires `.valueChanged` (`ControlInput`/`ControlChange`) and then
    // `.touchUpInside` (`Event::Shown { Press }`). The trailing press must not flip it back.
    for kind in [
        exact_scene::NativeEvent::ControlInput,
        exact_scene::NativeEvent::ControlChange,
    ] {
        assert_eq!(
            engine.post_shown(
                identity,
                target.revision,
                target.generation,
                ShownInput::from(Event::Native {
                    target,
                    kind,
                    value: "true".into(),
                    request: 0,
                }),
            ),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        sync_scene(&mut engine, &mut scene);
    }
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);

    let turn = engine.next_turn_index();
    assert_eq!(
        engine.post_shown(
            identity,
            scene.header.revision,
            scene.item(node).unwrap().node.generation,
            ShownInput::from(Event::Press { node }),
        ),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::CommitRefused);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);
    assert_eq!(engine.detail(turn).unwrap().handler, None);

    let direct_turn = engine.next_turn_index();
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::CommitRefused);
    assert_eq!(engine.state(&["shared".into()]).unwrap(), ["true"]);
    assert_eq!(engine.detail(direct_turn).unwrap().handler, None);
}

#[cfg(exact_native)]
#[test]
fn submitting_a_password_masks_both_sides_of_the_development_write() {
    for mode in [
        Submission::Queued,
        Submission::Revealed,
        Submission::Acknowledged,
        Submission::Retargeted,
        Submission::Completed,
        Submission::Replaced,
        Submission::CompletedReplacement,
        Submission::Reverted,
        Submission::Filtered,
        Submission::Same,
        Submission::NoSubmit,
        Submission::Began,
        Submission::Changed,
        Submission::Public,
        Submission::InFlight,
        Submission::Blur,
        Submission::RevealedBlur,
        Submission::PublicBlur,
    ] {
        check_return(mode);
    }
}

#[cfg(exact_native)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Submission {
    Queued,
    Revealed,
    Acknowledged,
    Retargeted,
    Completed,
    Replaced,
    CompletedReplacement,
    Reverted,
    Filtered,
    Same,
    NoSubmit,
    Began,
    Changed,
    Public,
    InFlight,
    Blur,
    RevealedBlur,
    PublicBlur,
}

#[cfg(exact_native)]
fn check_return(mode: Submission) {
    use Submission::*;
    let private = !matches!(mode, Public | InFlight | PublicBlur);
    let blur = matches!(mode, Blur | RevealedBlur | PublicBlur);
    let field_type = if private { "password" } else { "text" };
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(
        &entry,
        r#"component App
  state draft = ""
  state revealed = false
  state disabled = false
  state sent = ""
  state changes = 0
  state previous = ""
  action edit(value: string)
    previous = draft
    draft = (value == "declined" ? draft : value)
    changes = changes + 1
    revealed = true
  action change(value: string)
    REVERT
    changes = changes + 1
  action send
    sent = draft
    draft = ""
    previous = ""
  action tick
    changes = changes + 1
    disabled = true
  action clear
    sent = ""
  view
    column
      input type=(revealed ? "text" : "INITIAL_TYPE") value=draft input=edit CHANGE submit=send blur=send disabled=disabled testId="field" aria-label="Field"
      button "Tick" press=tick testId="tick"
      button "Clear" press=clear testId="clear"
      text changes.toString()
"#.replace("INITIAL_TYPE", field_type)
        .replace("revealed = true", if mode == Blur { "revealed = false" } else { "revealed = true" })
        .replace("    disabled = true", if blur { "    disabled = true" } else { "" })
        .replace("CHANGE", if matches!(mode, Completed | CompletedReplacement | Reverted) { "change=change" } else { "" })
        .replace("REVERT", if mode == Reverted { "draft = previous" } else { "" })
        .replace("submit=send", if mode == NoSubmit { "" } else { "submit=send" }),
    )
    .unwrap();
    let app = Compiled::new(&entry).unwrap();
    let mut engine = CoreEngine::compiled(&app, 7).unwrap();
    engine.install_field_policy();
    if mode != NoSubmit {
        engine.install_field_submit();
    }
    engine.set_captured_mode(true, true);
    engine.open("/").unwrap();
    let header = engine.take_revision().unwrap().unwrap().header;
    let identity = engine.shown_identity();
    let ack = Acknowledgement::new(header.session, header.revision, header.generation);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    let Answered::Node(Some(node)) = engine
        .sync(Question::Find {
            test_id: "field".into(),
        })
        .unwrap()
    else {
        panic!("password field missing");
    };
    let generation = engine.node_generation(node).unwrap();
    let mut target = Target::new(header.revision, node, generation);
    let observed = |h: exact_scene::Header, phase: exact_scene::Phase| {
        let record = exact_scene::Observation {
            session: h.session,
            generation: h.generation,
            revision: h.revision,
            node,
            node_generation: generation,
            interaction: 1,
            kind: exact_scene::Observed::Value as u32,
            phase: phase as u32,
            value_count: 6,
            ..Default::default()
        };
        ShownInput::observation(record, b"sample".to_vec(), true)
    };
    let posted = match mode {
        Began => engine.post_observation(observed(header, exact_scene::Phase::Began)),
        Changed => engine.post_observation(observed(header, exact_scene::Phase::Changed)),
        _ => engine.post_shown(
            identity,
            header.revision,
            generation,
            ShownInput::text(node, "sample".into(), private),
        ),
    };
    assert_eq!(posted, Verdict::Queued);
    if mode != Queued {
        assert_eq!(engine.run(), Verdict::Accepted);
        if mode != Revealed {
            let h = engine.take_revision().unwrap().unwrap().header;
            let latest = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(engine.acknowledge(latest), Verdict::Accepted);
            if mode != Acknowledged {
                target.revision = h.revision;
            }
            if mode == InFlight || blur {
                let Answered::Node(Some(tick)) = engine
                    .sync(Question::Find {
                        test_id: "tick".into(),
                    })
                    .unwrap()
                else {
                    panic!("tick missing");
                };
                assert_eq!(engine.post(Event::Press { node: tick }), Verdict::Queued);
                if !blur {
                    assert_eq!(engine.run(), Verdict::Accepted);
                    let newer = engine.take_revision().unwrap().unwrap().header;
                    assert!(newer.revision > target.revision);
                }
            }
            if mode == Completed {
                let edit = observed(h, exact_scene::Phase::Completed);
                assert_eq!(engine.post_observation(edit), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                assert_eq!(engine.state(&["changes".into()]).unwrap(), ["2"]);
            }
            if matches!(
                mode,
                Replaced | CompletedReplacement | Reverted | Filtered | Same | NoSubmit
            ) {
                let value = match mode {
                    Filtered => "declined",
                    Same => "sample",
                    _ => "public",
                };
                let public = ShownInput::text(node, value.into(), false);
                assert_eq!(
                    engine.post_shown(identity, target.revision, generation, public),
                    Verdict::Queued
                );
                let replacement = engine.next_turn_index();
                assert_eq!(engine.run(), Verdict::Accepted);
                assert!(
                    !engine
                        .detail(replacement)
                        .unwrap()
                        .old
                        .iter()
                        .flatten()
                        .any(|v| v.contains("sample")),
                    "{mode:?}"
                );
                assert_eq!(
                    engine
                        .state(&["previous".into(), "changes".into()])
                        .unwrap(),
                    ["\"sample\"", "2"]
                );
                let last = engine.latest_turn().unwrap();
                let Cause::Event(Event::Shown { input, .. }) = &last.cause else {
                    panic!("expected shown edit");
                };
                assert!(matches!(input.as_ref(), Event::Text { text, .. } if text.capacity() == 0));
                assert!(
                    last.writes.iter().all(|w| !w.value.contains("sample")),
                    "{mode:?}"
                );
                if matches!(mode, CompletedReplacement | Reverted) {
                    let h = engine.take_revision().unwrap().unwrap().header;
                    target.revision = h.revision;
                    assert_eq!(
                        engine.acknowledge(Acknowledgement::new(
                            h.session,
                            h.revision,
                            h.generation
                        )),
                        Verdict::Accepted
                    );
                    let record = exact_scene::Observation {
                        session: h.session,
                        generation: h.generation,
                        revision: h.revision,
                        node,
                        node_generation: generation,
                        interaction: 2,
                        kind: exact_scene::Observed::Value as u32,
                        phase: exact_scene::Phase::Completed as u32,
                        value_offset: 6,
                        value_count: 6,
                    };
                    let completion =
                        ShownInput::observation(record, b"samplepublic".to_vec(), false);
                    assert_eq!(engine.post_observation(completion), Verdict::Queued);
                    let turn = engine.next_turn_index();
                    let parked = engine.park_input().unwrap();
                    assert_eq!(engine.run_parked(parked, None), Verdict::Accepted);
                    let last = engine.latest_turn().unwrap();
                    assert!(
                        matches!(&last.cause, Cause::Event(Event::Observed { value, .. }) if value.capacity() == 0)
                    );
                    assert!(last.writes.iter().all(|w| w.value == "\"•••\""));
                    assert_eq!(
                        engine.detail(turn).unwrap().old,
                        vec![Some("\"•••\"".into()); 1 + usize::from(mode == Reverted)]
                    );
                    assert_eq!(engine.state(&["changes".into()]).unwrap(), ["3"]);
                }
                if mode == NoSubmit {
                    return;
                }
            }
        }
    }
    let event = if blur {
        Event::Native {
            target,
            kind: exact_scene::NativeEvent::Blur,
            request: 0,
            value: String::new(),
        }
    } else {
        Event::Submit { target }
    };
    assert_eq!(
        engine.post_shown(identity, target.revision, generation, event),
        Verdict::Queued
    );
    if mode == Queued || blur {
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    if blur {
        let h = engine.take_revision().unwrap().unwrap().header;
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
    }
    let submit = engine.park_input().unwrap();
    let turn = engine.next_turn_index();
    if matches!(mode, Replaced | CompletedReplacement) {
        engine.forget_turns(turn);
    }
    assert_eq!(engine.run_parked(submit, None), Verdict::Accepted);
    assert_eq!(engine.state(&["draft".into()]).unwrap(), ["\"\""]);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.handler.as_deref(), Some("send"));
    let expected = if matches!(mode, Replaced | CompletedReplacement) {
        "\"public\""
    } else {
        "\"sample\""
    };
    assert_eq!(engine.state(&["sent".into()]).unwrap(), [expected]);
    let writes = &engine.latest_turn().unwrap().writes;
    let copied = matches!(
        mode,
        Replaced | CompletedReplacement | Reverted | Filtered | Same
    );
    assert_eq!(writes.len(), 2 + usize::from(copied), "{mode:?}");
    if matches!(mode, Replaced | CompletedReplacement) {
        let previous = writes.iter().position(|w| w.slot == "previous").unwrap();
        assert_eq!(detail.old[previous].as_deref(), Some("\"•••\""));
        assert!(!detail.old.iter().flatten().any(|v| v.contains("sample")));
    }
    if matches!(
        mode,
        Replaced | CompletedReplacement | Public | InFlight | PublicBlur
    ) {
        assert!(
            detail.old.iter().flatten().any(|v| v == expected),
            "{mode:?}"
        );
        assert!(writes.iter().any(|w| w.value == expected), "{mode:?}");
    } else {
        assert!(
            detail.old.iter().flatten().all(|v| v == "\"•••\""),
            "{mode:?}"
        );
        assert!(writes.iter().all(|w| w.value == "\"•••\""), "{mode:?}");
    }
    if blur {
        let Answered::Node(Some(clear)) = engine
            .sync(Question::Find {
                test_id: "clear".into(),
            })
            .unwrap()
        else {
            panic!("clear missing");
        };
        let turn = engine.next_turn_index();
        assert_eq!(engine.post(Event::Press { node: clear }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        let before = if private { "\"•••\"" } else { expected };
        assert_eq!(engine.detail(turn).unwrap().old, [Some(before.into())]);
    }
}

#[cfg(exact_native)]
#[test]
fn a_remounted_public_editor_keeps_the_unchanged_password_private() {
    fn find(engine: &mut CoreEngine, name: &str) -> u32 {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name}");
        };
        node
    }

    fn present(engine: &mut CoreEngine) -> u64 {
        let h = engine.take_revision().unwrap().unwrap().header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
        h.revision
    }

    fn shown(engine: &mut CoreEngine, name: &str, revision: u64, edit: Option<&str>) {
        let node = find(engine, name);
        let generation = engine.node_generation(node).unwrap();
        let target = Target::new(revision, node, generation);
        let identity = engine.shown_identity();
        let event = match edit {
            Some(text) => ShownInput::text(node, text.into(), name == "entry"),
            None => Event::Submit { target }.into(),
        };
        assert_eq!(
            engine.post_shown(identity, revision, generation, event),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
    }

    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(&entry, r#"component App:
  state draft = ""
  state previous = ""
  state other = "sample"
  state echo = ""
  state sent = ""
  state revealed = false
  state page = 0
  action edit(value: string):
    previous = draft
    draft = (value == "declined" ? draft : value)
    revealed = true
  action settle(value: string):
    if value == "revert":
      draft = previous
  action next:
    page = (page == 2 ? 1 : page + 1)
  action reset:
    draft = "public"
    page = 2
  action send:
    sent = draft
    draft = ""
    previous = ""
  action copy:
    echo = other
  view:
    column:
      if page == 0:
        input type=(revealed ? "text" : "password") value=draft input=edit aria-label="Entry" testId="entry"
      if page == 2:
        input value=draft input=edit change=settle submit=send aria-label="Review" testId="review"
        input value=other submit=copy aria-label="Other" testId="other"
      button "Next" press=next testId="next"
      button "Reset" press=reset testId="reset"
"#).unwrap();
    let app = Compiled::new(&entry).unwrap();
    for (button, edit, public) in [
        ("next", None, false),
        ("next", Some("sample"), false),
        ("next", Some("declined"), false),
        ("next", Some("public"), true),
        ("next", Some("revert"), false),
        ("reset", None, true),
    ] {
        let mut engine = CoreEngine::compiled(&app, 7).unwrap();
        engine.install_field_policy();
        engine.install_field_submit();
        engine.set_captured_mode(true, true);
        engine.open("/").unwrap();
        let first = present(&mut engine);
        shown(&mut engine, "entry", first, Some("sample"));
        let mut revision = present(&mut engine);
        for name in ["next", button, "next", "next"] {
            let node = find(&mut engine, name);
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            revision = present(&mut engine);
            assert!(engine.receiver.private_drafts.len() <= 1);
        }
        // Equal text in a different state slot is public.
        shown(&mut engine, "other", revision, None);
        assert_eq!(engine.latest_turn().unwrap().writes[0].value, "\"sample\"");
        if let Some(text) = edit {
            shown(&mut engine, "review", revision, Some(text));
            let turn = engine.latest_turn().unwrap();
            let Cause::Event(Event::Shown { input, .. }) = &turn.cause else {
                panic!("expected shown edit");
            };
            assert!(matches!(input.as_ref(), Event::Text { text, .. } if text.capacity() == 0));
            assert!(turn.writes.iter().all(|w| w.value == "\"•••\""));
            assert!(engine
                .detail(turn.index)
                .unwrap()
                .old
                .iter()
                .flatten()
                .all(|v| v == "\"•••\""));
            use exact_scene::{Observed, Phase};
            let change = [(Observed::Value, Phase::Completed)];
            let compose = [
                (Observed::Composition, Phase::Began),
                (Observed::Composition, Phase::Changed),
                (Observed::Composition, Phase::Cancelled),
                (Observed::Value, Phase::Cancelled),
            ];
            let steps: &[_] = match text {
                "sample" => &compose,
                "declined" => &[],
                _ => {
                    revision = present(&mut engine);
                    &change
                }
            };
            for &(kind, phase) in steps {
                let node = find(&mut engine, "review");
                let h = engine.view.scene.snapshot().header;
                let mut record = exact_scene::Observation::new(
                    h.session,
                    revision,
                    h.generation,
                    node,
                    engine.node_generation(node).unwrap(),
                    2,
                    kind as u32,
                    phase as u32,
                );
                let mut buffer = Vec::new();
                if phase == Phase::Completed {
                    buffer.extend_from_slice(b"sample");
                }
                record.value_offset = buffer.len() as u32;
                record.value_count = text.len() as u32;
                buffer.extend_from_slice(text.as_bytes());
                let observation = ShownInput::observation(record, buffer, false);
                assert_eq!(engine.post_observation(observation), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                let observed = engine.latest_turn().unwrap();
                assert!(
                    matches!(&observed.cause, Cause::Event(Event::Observed { value, .. }) if value.capacity() == 0),
                    "{kind:?} {phase:?}"
                );
                assert!(observed.writes.iter().all(|w| w.value == "\"•••\""));
                if text == "revert" {
                    revision = present(&mut engine);
                }
            }
        }
        assert_eq!(engine.receiver.private_drafts.len(), usize::from(!public));
        engine.forget_turns(engine.next_turn_index());
        shown(&mut engine, "review", revision, None);
        let value = if public { "\"public\"" } else { "\"sample\"" };
        assert_eq!(engine.state(&["sent".into()]).unwrap(), [value]);
        let turn = engine.latest_turn().unwrap();
        let detail = engine.detail(turn.index).unwrap();
        assert_eq!(detail.handler.as_deref(), Some("send"));
        let sent = turn.writes.iter().find(|w| w.slot == "sent").unwrap();
        assert_eq!(sent.value, if public { value } else { "\"•••\"" });
        assert!(!detail.old.iter().flatten().any(|v| v.contains("sample")));
        assert_eq!(detail.old.iter().flatten().any(|v| v == value), public);
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn native_toggle_records_the_popover_handler() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(
        &entry,
        r#"component App:
  state visible = false
  action changed(e: ToggleEvent):
    visible = e.newState == "open"
  view:
    column:
      column id="options" popover="auto" toggle=changed testId="options":
        text "Options"
      text (visible ? "Open" : "Closed")
"#,
    )
    .unwrap();
    let mut engine = CoreEngine::from_app(&entry, 1).unwrap();
    engine.open("/").unwrap();
    let revision = engine.take_revision().unwrap().unwrap();
    let h = revision.header;
    let mut scene = exact_scene::Snapshot::default();
    scene.apply(&revision).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
        test_id: "options".into(),
    }) else {
        panic!("missing popover");
    };
    let generation = scene.item(node).unwrap().node.generation;
    let turn = engine.next_turn_index();
    let identity = engine.shown_identity();
    let event = Event::Native {
        target: Target::new(h.revision, node, generation),
        kind: exact_scene::NativeEvent::Toggle,
        value: "closed,open".into(),
        request: 0,
    };
    assert_eq!(
        engine.post_shown(identity, h.revision, generation, event),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    let detail = engine.detail(turn).unwrap();
    assert_eq!(detail.target.as_deref(), Some("options"));
    assert_eq!(detail.handler.as_deref(), Some("changed"));
    assert_eq!(engine.state(&["visible".into()]).unwrap(), ["true"]);
}
