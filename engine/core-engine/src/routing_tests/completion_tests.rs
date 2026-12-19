use super::*;

#[test]
fn only_direct_posts_can_use_the_uncaptured_shown_submit() {
    let plan = contract::compile(FIELD).unwrap();
    let mut h = Host::new(&plan);
    h.engine.set_captured_mode(true, true);
    h.engine.open("/").unwrap();
    h.apply(&Op::Present);
    let node = h.node("field");
    let revision = h.scene.header.revision;
    let generation = h.scene.item(node).unwrap().node.generation;
    let submit = || Event::Submit {
        target: exact_scene::Target::new(revision, node, generation),
    };
    let shown = || Event::Shown {
        revision,
        generation,
        input: Box::new(submit()),
    };
    assert_eq!(h.engine.post(submit()), Verdict::AppRefused);
    assert_eq!(h.engine.post(shown()), Verdict::AppRefused);
    h.engine.install_field_submit();
    assert_eq!(h.engine.post(submit()), Verdict::WrongSession);
    assert_eq!(h.engine.post_at(shown(), 1.), Verdict::AppRefused);
    assert!(matches!(
        h.engine.post_worker(shown(), None),
        Ok(Verdict::AppRefused)
    ));
    assert_eq!(h.engine.post(shown()), Verdict::Queued);
    let _identity = h.engine.shown_identity();
    assert_eq!(h.engine.post(shown()), Verdict::WrongSession);
    assert_eq!(h.engine.post_at(shown(), 1.), Verdict::WrongSession);
    assert!(matches!(
        h.engine.post_worker(shown(), None),
        Ok(Verdict::WrongSession)
    ));
}

#[test]
fn disabled_targets_finish_preview_and_blur_after_earlier_work() {
    use exact_scene::NativeEvent::*;
    let source = r#"routes nav:
  home "/"
component App:
  state trace = ""
  state blocked = false
  action disable:
    blocked = true
  task alarm mount:
    after(5, disable)
  action record(s: string):
    trace = trace + s
  view:
    column:
      button "Disable" press=disable testId="disable"
      input type="search" blur=record("B") focus=record("F") cancel=record("C") disabled=blocked testId="field" aria-label="Field"
      view disabled=blocked dropAccept="x-exact/landmark" drop=record("D") dragenter=record("E") dragleave=record("L") testId="tile":
        text "Here"
      text ("!" + trace) testId="result"
"#;
    let plan = contract::compile(source).unwrap();
    for queued in [false, true] {
        for (name, kind, expected, delivered) in [
            ("tile", LocalDropPreviewed, "!EL", true),
            ("tile", LocalDrop, "!E", false),
            ("field", Blur, "!B", true),
            ("field", RequestClose, "!C", true),
            ("field", Focus, "!", false),
        ] {
            let mut h = Host::new(&plan);
            h.engine.set_captured_mode(true, true);
            h.engine.open("/").unwrap();
            h.apply(&Op::Present);
            let node = h.node(name);
            let disable = h.node("disable");
            let revision = h.scene.header.revision;
            let generation = h.scene.item(node).unwrap().node.generation;
            let identity = h.engine.shown_identity();
            let post = |h: &mut Host, revision, kind, at| {
                let event = Event::Native {
                    target: exact_scene::Target::new(revision, node, generation),
                    kind,
                    request: 0,
                    value: if name == "tile" {
                        "x-exact/landmark\n20\n90\n1\n4\n42".into()
                    } else {
                        String::new()
                    },
                };
                assert_eq!(
                    h.engine
                        .post_shown_at(identity, revision, generation, event, at),
                    Verdict::Queued
                );
            };
            if name == "tile" {
                post(&mut h, revision, LocalEnter, 0.);
                assert_eq!(h.engine.run(), Verdict::Accepted);
            }
            if queued {
                assert_eq!(
                    h.engine.post_at(Event::Press { node: disable }, 1.),
                    Verdict::Queued
                );
            } else {
                assert_eq!(h.engine.live_clock(Box::new(|| 10.)), Verdict::Accepted);
                assert_eq!(h.engine.armed_deadline().unwrap().time.at_ms, 5.);
            }
            post(&mut h, revision, kind, if queued { 2. } else { 6. });
            if queued {
                assert_eq!(h.engine.run(), Verdict::Accepted);
            }
            let mut ran = false;
            let verdict = h.engine.run_with_delivery(&mut ran);
            h.apply(&Op::Present);
            let result = h.node("result");
            assert_ne!(
                h.scene.item(node).unwrap().node.flags & exact_scene::flag::DISABLED,
                0
            );
            assert_eq!(
                h.scene.row::<exact_scene::Text>(result).unwrap().1,
                expected,
                "{kind:?} queued={queued} {verdict:?}"
            );
            if name == "field" {
                let disabled = h.scene.header.revision;
                assert!(disabled > revision);
                post(&mut h, disabled, kind, 11.);
                assert_eq!(
                    h.engine.run(),
                    Verdict::Dropped,
                    "already disabled {kind:?}"
                );
            }
            assert_eq!(ran, delivered);
            assert_eq!(
                verdict,
                if delivered {
                    Verdict::Accepted
                } else {
                    Verdict::Dropped
                }
            );
        }
    }
}

#[test]
fn only_an_enabled_field_can_finish_after_a_new_acknowledgement() {
    use exact_scene::NativeEvent::{Blur, Focus, RequestClose};
    let source = r#"routes nav:
  home "/"
component App:
  state blocked = false
  state count = 0
  state trace = ""
  action advance:
    blocked = true
    count = count + 1
  action record(s: string):
    trace = trace + s
  view:
    main navigationBack="back" width="100%" height="100%":
      for entry in stack(nav) key=entry.id:
        column navigationKey=`${entry.id}`:
          header:
            h2 "Library"
            input type="search" blur=record("B") focus=record("F") cancel=record("C") disabled=blocked testId="find" aria-label="Find"
          input type="search" blur=record("B") focus=record("F") cancel=record("C") disabled=blocked testId="field" aria-label="Field"
          button "Next" press=advance testId="next"
          text `${count}/${trace}` testId="result"
"#;
    for enabled in [false, true] {
        let source = source.replace("blocked = false", &format!("blocked = {}", !enabled));
        let plan = contract::compile(&source).unwrap();
        for name in ["field", "find"] {
            for (kind, trace) in [(Blur, "B"), (RequestClose, "C"), (Focus, "")] {
                let mut h = Host::new(&plan);
                h.engine.set_captured_mode(true, true);
                h.engine.open("/").unwrap();
                h.apply(&Op::Present);
                let node = h.node(name);
                let next = h.node("next");
                let revision = h.scene.header.revision;
                let generation = h.scene.item(node).unwrap().node.generation;
                assert_eq!(h.scene.inert(node), name == "find");
                let shown = h.engine.shown_identity();
                let post = |h: &mut Host| {
                    let event = Event::Native {
                        target: Target::new(revision, node, generation),
                        kind,
                        request: 0,
                        value: String::new(),
                    };
                    assert_eq!(
                        h.engine.post_shown(shown, revision, generation, event),
                        Verdict::Queued
                    );
                };
                assert_eq!(h.engine.post(Event::Press { node: next }), Verdict::Queued);
                post(&mut h);
                assert_eq!(h.engine.run(), Verdict::Accepted);
                h.apply(&Op::Present);
                assert!(h.scene.header.revision > revision);
                let accepted = enabled && kind != Focus;
                let expected = if accepted {
                    Verdict::Accepted
                } else {
                    Verdict::Dropped
                };
                assert_eq!(
                    h.engine.run(),
                    expected,
                    "{name} {kind:?} enabled={enabled}"
                );
                post(&mut h);
                assert_eq!(h.engine.run(), Verdict::Dropped, "late {name} {kind:?}");
                h.apply(&Op::Present);
                let result = h.node("result");
                let expected = if accepted { trace } else { "" };
                assert_eq!(
                    h.scene.row::<exact_scene::Text>(result).unwrap().1,
                    format!("1/{expected}")
                );
            }
        }
    }
}
