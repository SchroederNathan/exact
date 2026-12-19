use super::*;
use exact_core_engine::Compiled;
use std::{cell::Cell, fs, rc::Rc};

#[test]
fn gesture_delivery_survives_a_refused_timer_on_the_worker() {
    let dir = std::env::temp_dir().join(format!("exact-worker-activation-{}", std::process::id()));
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
  state divisor = 1
  mutation request as shape string
  action fail
    divisor = 1 / (divisor - divisor)
  action send
    send request = preview()
  task alarm mount
    after(5, fail)
  view
    column
      button "Try" press=send contextmenu=send testId="button"
      input submit=send testId="field" aria-label="Send"
"#,
    )
    .unwrap();
    let app = Compiled::new(&entry).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for gesture in ["press", "return", "mouse", "programmatic", "menu", "stale"] {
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
        let id = if gesture == "return" {
            "field"
        } else {
            "button"
        };
        let Answered::Node(Some(node)) =
            engine.sync(Question::Find { test_id: id.into() }).unwrap()
        else {
            panic!("missing {id}")
        };
        let generation = engine.node_generation(node).unwrap() + u32::from(gesture == "stale");
        let target = Target::new(h.revision, node, generation);
        let input = match gesture {
            "return" => Event::Submit { target },
            "menu" => Event::Native {
                target,
                kind: exact_scene::NativeEvent::Contextmenu,
                request: 7,
                value: String::new(),
            },
            "mouse" | "programmatic" => Event::Native {
                target,
                kind: exact_scene::NativeEvent::Activate,
                request: 0,
                value: if gesture == "mouse" {
                    "1,2,0".into()
                } else {
                    String::new()
                },
            },
            _ => Event::Press { node },
        };
        let clock = Rc::new(Cell::new(0.));
        let time = clock.clone();
        assert_eq!(
            engine.live_clock(Box::new(move || time.get())),
            Verdict::Accepted
        );
        let mut core = WorkerCore {
            loaded: Loaded::with_turn_count(engine, Faults::default(), BODY_CEILING, |e| {
                e.next_turn_index() as usize
            }),
            clock: Arc::new(Mutex::new(SharedClock::new())),
            meta: Default::default(),
            fixtures_rx: Default::default(),
            pending_signals: Default::default(),
            pending_shown: Default::default(),
            pending_kept_seed: Default::default(),
            requests: Default::default(),
            recovery: mac::Recovery::Ready,
            deadline_changed: false,
            modules: Default::default(),
            live_scroll_nodes: Default::default(),
            live_exchanges: Default::default(),
        };
        clock.set(6.);
        core.pending_shown.lock().unwrap().push_back(shown);
        let event = Event::Shown {
            revision: h.revision,
            generation,
            input: Box::new(input),
        };
        let arrival = Arrival::try_from(clock.get()).unwrap();
        assert_eq!(
            core.post_worker(event, Some(arrival)).unwrap(),
            Verdict::Queued
        );
        clock.set(10.);
        assert_eq!(core.run(), Verdict::CommitRefused);
        core.publish_modules();
        core.finish_window_projection(false);
        let meta = core.meta.0.lock().unwrap();
        assert_eq!(
            matches!(meta.appkit.updates.as_slice(), [mac::WindowUpdate::Menu(7)]),
            gesture == "menu"
        );
        let notices = &meta.appkit.modules.notices;
        if gesture == "stale" {
            assert!(notices.is_empty());
        } else {
            let [Notice::Start {
                gesture: activated, ..
            }] = notices.as_slice()
            else {
                panic!("expected one call for {gesture}")
            };
            assert_eq!(
                *activated,
                !matches!(gesture, "programmatic" | "menu"),
                "{gesture}"
            );
        }
    }
}
