#![cfg(all(feature = "app-modules", exact_native, not(exact_core_product)))]

use exact_apple_session::app_modules::{Notice, Pending};
use exact_core_engine::{Compiled, CoreEngine};
use exact_engine_api::*;
use std::{cell::Cell, fs, rc::Rc};

fn compiled(name: &str, source: &str) -> Compiled {
    let dir = std::env::temp_dir().join(format!(
        "exact-apple-activation-{name}-{}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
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
    fs::write(&entry, source).unwrap();
    let app = Compiled::new(&entry).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    app
}

#[test]
fn a_timer_and_a_press_in_one_run_have_distinct_activation() {
    let app = compiled(
        "timer",
        r#"use preview from "local/demo"
component App
  state visible = true
  mutation first as shape string
  mutation second as shape string
  action tick
    visible = false
    send first = preview()
  action send
    send second = preview()
  task alarm mount
    after(5, tick)
  view
    column
      if visible
        button "Temporary" testId="gone" press=send
      button "Send" testId="send" press=send
"#,
    );
    for (button, activated, resize, expected) in [
        ("gone", true, false, &[false][..]),
        ("send", true, false, &[false, true][..]),
        ("send", false, false, &[false, false][..]),
        ("gone", false, true, &[false][..]),
        ("send", false, true, &[false, true][..]),
    ] {
        let mut engine = CoreEngine::compiled(&app, 3).unwrap();
        engine.set_captured_mode(true, true);
        engine.open("/").unwrap();
        let h = engine.take_revision().unwrap().unwrap().header;
        let shown = engine.shown_identity();
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
        let Answered::Node(Some(node)) = engine
            .sync(Question::Find {
                test_id: button.into(),
            })
            .unwrap()
        else {
            panic!("button missing")
        };
        let generation = engine.node_generation(node).unwrap();
        let clock = Rc::new(Cell::new(0.));
        let time = clock.clone();
        assert_eq!(
            engine.live_clock(Box::new(move || time.get())),
            Verdict::Accepted
        );
        assert_eq!(engine.armed_deadline().unwrap().time.at_ms, 5.);
        clock.set(6.);
        assert_eq!(
            engine.post_shown(shown, h.revision, generation, Event::Press { node }),
            Verdict::Queued
        );
        clock.set(10.);
        if resize {
            assert_eq!(
                engine.resize(Viewport {
                    width: 380.,
                    height: 810.,
                    font: 17.
                }),
                Verdict::Accepted
            );
            assert!(engine.posted_is_empty());
        } else {
            assert_eq!(
                engine.run(),
                if button == "gone" {
                    Verdict::Dropped
                } else {
                    Verdict::Accepted
                }
            );
        }
        engine.forget_turns(engine.next_turn_index());
        let mut pending = Pending::default();
        let gestures: Vec<_> = pending
            .collect(&mut engine, activated)
            .into_iter()
            .map(|notice| {
                let Notice::Start { gesture, .. } = notice else {
                    panic!("unexpected cancellation")
                };
                gesture
            })
            .collect();
        assert_eq!(
            gestures, expected,
            "{button}, activation {activated}, resize {resize}"
        );
        assert!(pending.collect(&mut engine, true).is_empty());
    }
}

#[test]
fn a_press_drained_by_resize_cannot_activate_a_later_field_edit() {
    let app = compiled(
        "resize",
        r#"use preview from "local/demo"
component App
  state sent = false
  mutation edited as shape string
  action send
    sent = true
  action change(value: string)
    send edited = preview()
  view
    column
      button "Send" press=send testId="send"
      input input=change testId="editor" aria-label="Editor"
"#,
    );
    let mut engine = CoreEngine::compiled(&app, 3).unwrap();
    engine.set_captured_mode(true, true);
    engine.open("/").unwrap();
    let mut h = engine.take_revision().unwrap().unwrap().header;
    let shown = engine.shown_identity();
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    let mut find = |id: &str| {
        let Answered::Node(Some(node)) =
            engine.sync(Question::Find { test_id: id.into() }).unwrap()
        else {
            panic!("missing {id}")
        };
        (node, engine.node_generation(node).unwrap())
    };
    let (button, generation) = find("send");
    let (field, edit_generation) = find("editor");
    assert_eq!(
        engine.post_shown(shown, h.revision, generation, Event::Press { node: button }),
        Verdict::Queued
    );
    assert_eq!(
        engine.resize(Viewport {
            width: 380.,
            height: 810.,
            font: 17.
        }),
        Verdict::Accepted
    );
    assert!(engine.posted_is_empty());
    assert_eq!(engine.state(&["sent".into()]).unwrap(), ["true"]);
    let mut pending = Pending::default();
    assert!(pending.collect(&mut engine, false).is_empty());
    if let Some(frame) = engine.take_revision().unwrap() {
        h = frame.header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    }
    let edit = Event::Text {
        node: field,
        text: "edit".into(),
    };
    assert_eq!(
        engine.post_shown(shown, h.revision, edit_generation, edit),
        Verdict::Queued
    );
    let mut delivered = false;
    assert_eq!(engine.run_with_delivery(&mut delivered), Verdict::Accepted);
    assert!(delivered);
    // Even a stale activation request must not grant a gesture to this edit.
    let calls = pending.collect(&mut engine, true);
    assert!(matches!(
        calls.as_slice(),
        [Notice::Start { gesture: false, .. }]
    ));
    assert_eq!(engine.run(), Verdict::Idle);
}

#[test]
fn appkit_return_and_mouse_press_keep_their_gesture_when_unwrapped() {
    let app = compiled(
        "appkit",
        r#"use preview from "local/demo"
component App
  mutation requested as shape string
  action send
    send requested = preview()
  view
    column
      button "Try" press=send testId="button"
      input submit=send testId="field" aria-label="Send"
"#,
    );
    for (element, mouse, activated, expected) in [
        ("field", None, true, true),
        ("button", Some("1,2,0"), true, true),
        ("button", Some(""), true, false),
        ("button", Some("1,2,0"), false, false),
        ("field", None, false, false),
    ] {
        let mut engine = CoreEngine::compiled(&app, 3).unwrap();
        engine.install_field_policy();
        engine.install_field_submit();
        engine.set_captured_mode(true, true);
        engine.open("/").unwrap();
        let h = engine.take_revision().unwrap().unwrap().header;
        let shown = engine.shown_identity();
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
        let Answered::Node(Some(node)) = engine
            .sync(Question::Find {
                test_id: element.into(),
            })
            .unwrap()
        else {
            panic!("missing {element}")
        };
        let generation = engine.node_generation(node).unwrap();
        let target = exact_scene::Target::new(h.revision, node, generation);
        let event = match mouse {
            None => Event::Submit { target },
            Some(value) => Event::Native {
                target,
                kind: exact_scene::NativeEvent::Activate,
                request: 0,
                value: value.into(),
            },
        };
        assert_eq!(
            engine.post_shown(shown, h.revision, generation, event),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        engine.forget_turns(engine.next_turn_index());
        let calls = Pending::default().collect(&mut engine, activated);
        let [Notice::Start { gesture, .. }] = calls.as_slice() else {
            panic!("expected one call")
        };
        assert_eq!(
            *gesture, expected,
            "{element} mouse {mouse:?}, activation {activated}"
        );
    }
}

#[test]
fn resizing_preserves_only_the_module_tickets_from_shown_gestures() {
    let app = compiled(
        "drained",
        r#"use preview from "local/demo"
component App
  mutation fromButton as shape string
  mutation fromField as shape string
  mutation fromReturn as shape string
  action send
    send fromButton = preview()
  action change(value: string)
    send fromField = preview()
  action finish
    send fromReturn = preview()
  view
    column
      button "Send" press=send testId="send"
      input input=change submit=finish testId="editor" aria-label="Editor"
"#,
    );
    let mut engine = CoreEngine::compiled(&app, 3).unwrap();
    engine.install_field_policy();
    engine.install_field_submit();
    engine.set_captured_mode(true, true);
    engine.open("/").unwrap();
    let h = engine.take_revision().unwrap().unwrap().header;
    let shown = engine.shown_identity();
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let mut find = |id: &str| {
        let Answered::Node(Some(node)) =
            engine.sync(Question::Find { test_id: id.into() }).unwrap()
        else {
            panic!("missing {id}")
        };
        exact_scene::Target::new(h.revision, node, engine.node_generation(node).unwrap())
    };
    let button = find("send");
    let editor = find("editor");
    for (target, input) in [
        (button, Event::Press { node: button.node }),
        (
            editor,
            Event::Text {
                node: editor.node,
                text: "edit".into(),
            },
        ),
        (editor, Event::Submit { target: editor }),
    ] {
        assert_eq!(
            engine.post_shown(shown, target.revision, target.generation, input),
            Verdict::Queued
        );
    }
    assert_eq!(
        engine.resize(Viewport {
            width: 380.,
            height: 810.,
            font: 17.
        }),
        Verdict::Accepted
    );
    assert!(engine.posted_is_empty());
    engine.forget_turns(engine.next_turn_index());
    let mut pending = Pending::default();
    let calls = pending.collect(&mut engine, false);
    let gestures: Vec<_> = calls
        .iter()
        .map(|call| {
            let Notice::Start { gesture, .. } = call else {
                panic!("unexpected cancellation")
            };
            *gesture
        })
        .collect();
    assert_eq!(gestures, [true, false, true]);
    assert!(pending.collect(&mut engine, true).is_empty());
}
