use super::*;

#[test]
fn bound_visibility_covers_the_panel_without_reflow() {
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    for word in ["hidden", "collapse"] {
        let plan = contract::compile(&format!(
            r#"component Drawer:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Menu" press=toggle
      column height=80 visibility=(open ? "visible" : "{word}"):
        button "Settings" press=toggle
"#,
        ))
        .unwrap()
        .encode();
        let mut session =
            Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
        for (now, hidden) in [(10, false), (20, true), (30, false)] {
            assert!(!session.take_and_acknowledge_delta().unwrap().is_empty());
            let scene = session.snapshot();
            let root = scene.item(session.roots()[0]).unwrap();
            let panel = scene.item(root.children[1]).unwrap();
            let (geom, _, _) = session.node_sent_geom(root.children[1], &panel.node, None);
            assert_eq!(geom.h_bits, 80f32.to_bits());
            assert_eq!(geom.wire_flags & FLAG_COVERED != 0, hidden);
            let revision = scene.header.revision;
            let id = panel.children[0];
            let generation = scene.item(id).unwrap().node.generation;
            let menu = root.children[0];
            let menu_generation = scene.item(menu).unwrap().node.generation;
            assert_eq!(scene.inert(id), hidden);
            if hidden {
                assert!(!session.press(revision, id, generation, now - 1));
            }
            assert!(session.press(revision, menu, menu_generation, now));
            if now == 10 {
                // A second tap on the old frame must not reopen the panel.
                session.press(revision, id, generation, now + 1);
            }
        }
    }
}

#[test]
fn dynamic_visibility_refuses_independent_children() {
    let plan = contract::compile(
        r#"component Drawer:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden"):
      text "Settings" visibility="visible"
"#,
    )
    .unwrap()
    .encode();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let error = Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure)
        .err()
        .unwrap();
    assert!(error.contains("unset"), "{error}");
}

#[test]
#[cfg(all(exact_native, exact_transforms))]
fn visibility_keeps_the_slide_and_cancels_a_pending_hide() {
    use exact_scene::Transform;
    let task = r#"  state hidden = false
  task closing when !open:
    after(600, hide)
  action hide:
    hidden = true
  action toggle:
    open = !open
    hidden = false"#;
    let toggle = r#"  action toggle:
    open = !open"#;
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let cases = [
        (task, r#""translate 600ms, visibility 0s""#, None),
        (
            task,
            r#""translate 600ms, visibility 600ms, visibility 0s""#,
            Some(400),
        ),
        #[cfg(exact_android_canvas)]
        (toggle, r#""all 600ms""#, None),
        #[cfg(exact_android_canvas)]
        (toggle, r#""translate 600ms, visibility 600ms""#, None),
    ];
    let closing = r#"(open ? "translate 600ms" : "translate 600ms, visibility 0s 600ms")"#;
    let drawer = [None, Some(400), Some(699)].map(|at| (toggle, closing, at));
    for (actions, list, reverse) in cases
        .into_iter()
        .chain(drawer.into_iter().filter(|_| cfg!(exact_android_canvas)))
    {
        let show = if actions == task { "!hidden" } else { "open" };
        let plan = contract::compile(&format!(r#"component Drawer:
  state open = true
{actions}
  view:
    column gap=12:
      button "Menu" press=toggle
      column(width="15rem", visibility=({show} ? "visible" : "hidden"), translate=(open ? "0 0" : "100px 0"), transition={list}):
        button "Settings" press=toggle
"#)).unwrap().encode();
        let mut session =
            Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
        session.set_test_clock_ms(100.);
        session.take_and_acknowledge_delta().unwrap();
        let scene = session.snapshot();
        let root = scene.item(session.roots()[0]).unwrap();
        let menu = root.children[0];
        let panel = root.children[1];
        let settings = scene.item(panel).unwrap().children[0];
        assert!(session.press(
            scene.header.revision,
            menu,
            scene.item(menu).unwrap().node.generation,
            100
        ));
        session.take_and_acknowledge_delta().unwrap();
        let due = session.next_deadline().unwrap();
        assert_eq!(due.at_ms, 700.);
        let scene = session.snapshot();
        let (transform, _) = scene.row::<Transform>(panel).unwrap();
        assert_eq!(transform.translate_timing.duration, 0.6);
        if let Some(at) = reverse {
            session.set_test_clock_ms(at as f64);
            let scene = session.snapshot();
            assert!(session.press(
                scene.header.revision,
                settings,
                scene.item(settings).unwrap().node.generation,
                at
            ));
            session.take_and_acknowledge_delta().unwrap();
            assert!(session.next_deadline().is_none());
        }
        for now in [699, 700] {
            session.set_test_clock_ms(now as f64);
            let hidden = now == 700 && reverse.is_none();
            let outcome = session.wake_deadline(due.token, now);
            assert_eq!(
                outcome,
                if hidden {
                    WakeOutcome::Ran
                } else {
                    WakeOutcome::Ignored
                }
            );
            if hidden {
                assert!(!session.take_and_acknowledge_delta().unwrap().is_empty());
            }
            let scene = session.snapshot();
            let (geom, _, _) =
                session.node_sent_geom(panel, &scene.item(panel).unwrap().node, None);
            assert_eq!(geom.wire_flags & FLAG_COVERED != 0, hidden);
            assert_eq!(scene.inert(settings), hidden);
            if now == 700 {
                assert_eq!(
                    session.press(
                        scene.header.revision,
                        settings,
                        scene.item(settings).unwrap().node.generation,
                        now
                    ),
                    !hidden
                );
            }
        }
    }
}

#[test]
#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
fn reduced_motion_finishes_a_drawer_hide() {
    let plan = contract::compile(r#"component Drawer:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Menu" press=toggle
      column visibility=(open ? "visible" : "hidden") translate=(open ? "0 0" : "100px 0") transition="translate 600ms, visibility 0s 600ms":
        button "Settings" press=toggle
"#).unwrap().encode();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    for pending in [false, true] {
        let mut session = Session::boot_with_inputs(
            &plan,
            1,
            viewport,
            Default::default(),
            FixedMeasure,
            crate::BootInputs {
                reduced_motion: !pending,
                ..Default::default()
            },
        )
        .unwrap();
        session.set_test_clock_ms(100.);
        session.take_and_acknowledge_delta().unwrap();
        let scene = session.snapshot();
        let root = scene.item(session.roots()[0]).unwrap();
        let menu = root.children[0];
        let panel = root.children[1];
        let settings = scene.item(panel).unwrap().children[0];
        assert!(session.press(
            scene.header.revision,
            menu,
            scene.item(menu).unwrap().node.generation,
            100
        ));
        if pending {
            session.take_and_acknowledge_delta().unwrap();
            assert_eq!(session.next_deadline().unwrap().at_ms, 700.);
            session.set_test_clock_ms(400.);
            assert!(session.set_reduced_motion(true, 400));
        }
        session.take_and_acknowledge_delta().unwrap();
        assert!(session.next_deadline().is_none(), "pending={pending}");
        let scene = session.snapshot();
        let (geom, _, _) = session.node_sent_geom(panel, &scene.item(panel).unwrap().node, None);
        assert_ne!(geom.wire_flags & FLAG_COVERED, 0);
        assert!(scene.inert(settings));
    }
}
