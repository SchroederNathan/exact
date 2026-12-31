use super::{host, received, Engine, Event, Snapshot, Text, Verdict, VIEWPORT};
use exact_engine_api::Deadlines;

#[test]
fn display_slot_toggle_reflows_the_sibling_on_each_press() {
    let plan = contract::compile(include_str!(
        "../../../core-plan/tests/fixtures/display-toggle.contract"
    ))
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let mut check = |engine: &mut exact_core_engine::CoreEngine, y, label: &str| {
        let ack = received(engine, &mut scene);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
        let root = scene.item(scene.tables().roots[0]).unwrap();
        let button = root.children[1];
        assert_eq!(scene.item(button).unwrap().node.y, y);
        assert_eq!(scene.row::<Text>(root.children[2]).unwrap().1, label);
        button
    };
    let node = check(&mut engine, 24., "flex");
    for (y, label) in [(0., "none"), (24., "flex")] {
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(check(&mut engine, y, label), node);
    }
}

#[test]
fn bound_block_display_restores_stacked_children_and_reflows_the_next_box() {
    let plan = contract::compile(
        r#"component App:
  state removed = false
  action toggle:
    removed = !removed
  view:
    view:
      view position="static" display=(removed ? "none" : "block") gap=19:
        view position="static" width=64 height=8 margin-bottom=4
        text "Panel" position="static" width=64 height=16 margin-top=2
      button "Toggle" press=toggle
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let mut check = |engine: &mut exact_core_engine::CoreEngine, height| {
        let ack = received(engine, &mut scene);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
        let root = scene.item(scene.tables().roots[0]).unwrap();
        let panel = scene.item(root.children[0]).unwrap();
        let button = root.children[1];
        assert_eq!(panel.node.height, height);
        assert_eq!(scene.item(button).unwrap().node.y, height);
        let child = |i: usize| {
            let node = &scene.item(panel.children[i]).unwrap().node;
            (node.x, node.y, node.width, node.height)
        };
        if height == 0. {
            assert_eq!(child(0), (0., 0., 0., 0.));
            assert_eq!(child(1), (0., 0., 0., 0.));
        } else {
            // The margins collapse to four points. Block flow ignores the gap.
            assert_eq!(child(0), (0., 0., 64., 8.));
            assert_eq!(child(1), (0., 12., 64., 16.));
        }
        button
    };
    let node = check(&mut engine, 28.);
    for height in [0., 28.] {
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert_eq!(check(&mut engine, height), node);
    }
}

#[test]
fn bound_block_display_rechecks_carried_terminal_state() {
    use exact_core_engine::CoreEngine;

    let source = include_str!("../../../core-plan/tests/fixtures/display-toggle.contract")
        .replace("flex", "block");
    let previous = source
        .replace("display=shown", r#"display="block""#)
        .replace(r#""none""#, r#""grid""#);
    let mut engine: CoreEngine = CoreEngine::open_terminal(
        contract::compile(&previous).unwrap(),
        1,
        host(VIEWPORT).platform,
        VIEWPORT,
        exact_core_link::terminal(),
    )
    .unwrap();
    let initial = engine
        .open_terminal_with_surface("/", Default::default())
        .unwrap();
    let mut scene = Snapshot::default();
    let ack = received(&mut engine, &mut scene);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    let node = scene.item(scene.tables().roots[0]).unwrap().children[1];
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);

    let reload = |source: &str| {
        engine.reload_terminal_plan(
            contract::compile(source).unwrap(),
            2,
            &initial,
            Default::default(),
        )
    };
    let Err(reason) = reload(&source) else {
        panic!("the direct binding admitted a carried grid keyword");
    };
    assert!(reason.contains("style-binding.computed"), "{reason}");

    let guarded = source.replace(
        "display=shown",
        r#"display=(shown == "block" ? "block" : "none")"#,
    );
    let (mut next, _, report) = reload(&guarded).unwrap();
    assert_eq!(report.carried_slots.len(), 1);
    let mut scene = Snapshot::default();
    let ack = received(&mut next, &mut scene);
    assert_eq!(next.acknowledge(ack), Verdict::Accepted);
    let root = scene.item(scene.tables().roots[0]).unwrap();
    assert_eq!(scene.row::<Text>(root.children[2]).unwrap().1, "grid");
    assert_eq!(scene.item(root.children[1]).unwrap().node.y, 0.);
}

#[test]
fn apple_visibility_follows_the_nearest_declaration_between_revisions() {
    use exact_scene::flag::{FOCUSABLE, PRESSABLE};
    let plan = contract::compile(
        r##"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      column role="group" aria-label="Panel" visibility=(open ? "visible" : "hidden") height=120 background-color="#ff0000":
        button "Hide" testId="hide" press=toggle
        column role="button" press=toggle testId="action":
          text "Action"
        column:
          button "Stay" visibility="visible" testId="stay" press=toggle
      text "x" testId="badge" visibility=(open ? "hidden" : "visible")
      text "After"
"##,
    )
    .unwrap();
    for mac in [true, false] {
        let links = exact_core_link::apple_window(mac, false);
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let frames = [0, 1, 2].map(|step| {
            let shown = step != 1;
            super::present(&mut engine, &mut scene);
            let root = &scene.item(scene.roots()[0]).unwrap().children;
            let panel = root[0];
            let hide = super::find(&mut engine, "hide").unwrap();
            let action = super::find(&mut engine, "action").unwrap();
            let stay = super::find(&mut engine, "stay").unwrap();
            let badge = super::find(&mut engine, "badge").unwrap();
            let frame = |id| scene.item(id).unwrap().node;
            let order = scene.reading_order();
            // The unnamed box stays in the walk so Stay remains reachable.
            assert!(order.contains(&panel));
            assert_eq!(scene.row::<exact_scene::Authored>(panel).is_some(), shown);
            assert_eq!(scene.row::<exact_scene::Label>(panel).is_some(), shown);
            assert_eq!(scene.row::<exact_scene::Authored>(action).is_some(), shown);
            assert_eq!(order.contains(&hide), shown);
            assert!(order.contains(&stay));
            assert_eq!(scene.row::<Text>(badge).is_none(), shown);
            assert_eq!(frame(hide).flags & (FOCUSABLE | PRESSABLE) != 0, shown);
            assert_eq!(scene.row::<exact_scene::Paint>(panel).is_some(), shown);
            if !shown {
                assert_eq!(frame(action).flags, 0);
                for node in [action, hide] {
                    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::Dropped);
                }
            }
            if step < 2 {
                let node = if shown { hide } else { stay };
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                if shown {
                    // A second press can arrive before the host receives the hidden frame.
                    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::Dropped);
                }
            }
            [panel, hide, stay, badge, root[2]].map(|id| {
                let n = frame(id);
                [n.x, n.y, n.width, n.height]
            })
        });
        assert_eq!(frames[0], frames[1]);
        assert_eq!(frames[1], frames[2]);
    }
}

fn apple_scene(mac: bool) -> exact_core_plan::Links {
    use exact_core_plan::native_tables::NativeTables;
    let mut links = exact_core_link::apple_window(mac, false);
    links.native = Some(if mac {
        &NativeTables::APPKIT_TEST
    } else {
        &NativeTables::UIKIT_TEST
    });
    links
}

#[test]
fn apple_visibility_changes_paint_input_and_reading_order_on_one_deadline() {
    use exact_scene::flag::PRESSABLE;
    let plan = contract::compile(
        r##"component Drawer:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button (open ? "Close" : "Open") testId="menu" press=toggle
      column(width=240, background-color="#ff0000", visibility=(open ? "visible" : "hidden"), translate=(open ? "0 0" : "min(100px, 50%) 0"), transition=(open ? "translate 600ms" : "translate 600ms, visibility 0s 600ms")):
        button "Settings" testId="settings" press=toggle
"##,
    ).unwrap();
    for mac in [false, true] {
        let links = apple_scene(mac);
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        let panel = scene.item(scene.roots()[0]).unwrap().children[1];
        let settings = super::find(&mut engine, "settings").unwrap();
        let menu = super::find(&mut engine, "menu").unwrap();
        let check = |scene: &Snapshot, shown| {
            assert_eq!(scene.row::<exact_scene::Paint>(panel).is_some(), shown);
            assert_eq!(
                scene.item(settings).unwrap().node.flags & PRESSABLE != 0,
                shown
            );
            assert_eq!(scene.reading_order().contains(&settings), shown);
        };
        let send = |engine: &mut exact_core_engine::CoreEngine, event| {
            assert_eq!(engine.post(event), Verdict::Queued);
            engine.run()
        };
        let advance = |ms| Event::Clock { by_ms: Some(ms) };
        for reverse in [true, false] {
            assert_eq!(
                send(&mut engine, Event::Press { node: menu }),
                Verdict::Accepted
            );
            super::present(&mut engine, &mut scene);
            check(&scene, true);
            assert_eq!(
                send(&mut engine, advance(if reverse { 300. } else { 599. })),
                Verdict::Accepted
            );
            assert!(engine.take_revision().unwrap().is_none());
            check(&scene, true);
            if reverse {
                assert_eq!(
                    send(&mut engine, Event::Press { node: settings }),
                    Verdict::Accepted
                );
                super::present(&mut engine, &mut scene);
                assert!(engine.deadline().is_none());
                assert_eq!(send(&mut engine, advance(300.)), Verdict::Accepted);
                check(&scene, true);
            }
        }
        assert_eq!(send(&mut engine, advance(1.)), Verdict::Accepted);
        super::present(&mut engine, &mut scene);
        check(&scene, false);
        #[cfg(exact_native)]
        assert_eq!(
            scene.row::<exact_scene::Transform>(panel).unwrap().0.tx,
            100.
        );
        assert_eq!(
            send(&mut engine, Event::Press { node: settings }),
            Verdict::Dropped
        );
        assert_eq!(
            send(&mut engine, Event::Press { node: menu }),
            Verdict::Accepted
        );
        super::present(&mut engine, &mut scene);
        check(&scene, true);
    }
}

#[test]
fn apple_visibility_duration_ends_at_unmount() {
    let plan = contract::compile(r#"component App:
  state open = true
  state mounted = true
  action toggle:
    open = !open
  action mount:
    mounted = !mounted
  view:
    column:
      button "Toggle" testId="toggle" press=toggle
      button "Mount" testId="mount" press=mount
      if mounted:
        text "x" testId="label" visibility=(open ? "visible" : "hidden") transition=(open ? "none" : "visibility 350ms")
"#).unwrap();
    for mac in [true, false] {
        let links = apple_scene(mac);
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        let toggle = super::find(&mut engine, "toggle").unwrap();
        let mount = super::find(&mut engine, "mount").unwrap();
        let press = |engine: &mut exact_core_engine::CoreEngine, node| {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        };
        press(&mut engine, toggle);
        assert_eq!(engine.deadline().unwrap().at_ms, 350.);
        press(&mut engine, mount);
        super::present(&mut engine, &mut scene);
        assert!(engine.deadline().is_none());
        press(&mut engine, mount);
        super::present(&mut engine, &mut scene);
        let label = super::find(&mut engine, "label").unwrap();
        assert!(scene.row::<Text>(label).is_none());
        press(&mut engine, toggle);
        super::present(&mut engine, &mut scene);
        assert_eq!(scene.row::<Text>(label).unwrap().1, "x");
    }
}

#[test]
fn apple_visibility_reverses_in_the_deadline_turn() {
    let plan = contract::compile(r#"component App:
  state open = true
  task reopen when !open:
    after(600, toggle)
  action toggle:
    open = !open
  view:
    column:
      button (open ? "Close" : "Open") testId="toggle" press=toggle
      text "x" testId="label" visibility=(open ? "visible" : "hidden") transition="visibility 0s 600ms"
"#).unwrap();
    for mac in [true, false] {
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(mac))
                .unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        let node = super::find(&mut engine, "toggle").unwrap();
        let label = super::find(&mut engine, "label").unwrap();
        for event in [Event::Press { node }, Event::Clock { by_ms: Some(600.) }] {
            assert_eq!(engine.post(event), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            super::present(&mut engine, &mut scene);
            assert!(scene.row::<Text>(label).is_some());
        }
        assert!(engine.deadline().is_none());
    }
}

#[test]
fn apple_visibility_delays_reveal_until_a_later_list_overrides_it() {
    use exact_core_plan::BindingKey;
    let mut plan = contract::compile(r#"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button "Toggle" testId="toggle" press=toggle transition="translate 1s"
      text "x" testId="label" visibility=(open ? "visible" : "hidden") transition="visibility 0s 600ms" opacity=1
"#).unwrap();
    for overridden in [false, true] {
        if overridden {
            // Seed a wire plan with a later literal overriding the timed list.
            let fixed = plan
                .bindings
                .iter()
                .find(|b| b.direct_text(&plan) == Some("translate 1s"))
                .unwrap();
            let last = plan.bindings.to_mut().last_mut().unwrap();
            *last = fixed;
        }
        for mac in [true, false] {
            let mut engine =
                exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(mac))
                    .unwrap();
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            super::present(&mut engine, &mut scene);
            let node = super::find(&mut engine, "toggle").unwrap();
            let label = super::find(&mut engine, "label").unwrap();
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            if !overridden {
                assert_eq!(engine.deadline().unwrap().at_ms, 600.);
                assert_eq!(
                    engine.post(Event::Clock { by_ms: Some(599.) }),
                    Verdict::Queued
                );
                assert_eq!(engine.run(), Verdict::Accepted);
                assert!(engine.take_revision().unwrap().is_none());
                assert!(scene.row::<Text>(label).is_none());
                assert_eq!(
                    engine.post(Event::Clock { by_ms: Some(1.) }),
                    Verdict::Queued
                );
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            assert!(engine.deadline().is_none());
            super::present(&mut engine, &mut scene);
            assert!(scene.row::<Text>(label).is_some());
        }
    }
}

#[test]
fn apple_visibility_keeps_running_unless_the_list_becomes_none() {
    for (list, waiting) in [("translate 600ms", true), ("none", false)] {
        let plan = contract::compile(&format!(r#"component App:
  state open = true
  state timed = true
  action close:
    open = false
  action change:
    timed = false
  view:
    column:
      button "Close" testId="close" press=close
      button "Change" testId="change" press=change
      text "x" testId="label" visibility=(open ? "visible" : "hidden") transition=(timed ? "translate 600ms, visibility 600ms -300ms" : "{list}")
"#)).unwrap();
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(false))
                .unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        for id in ["close", "change"] {
            let node = super::find(&mut engine, id).unwrap();
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            if id == "close" {
                assert_eq!(engine.deadline().unwrap().at_ms, 300.);
            }
        }
        assert_eq!(engine.deadline().is_some(), waiting, "{list}");
    }
}

#[test]
fn apple_visibility_respects_still_updates() {
    still_panel(false);
}

#[test]
fn apple_visibility_respects_reduce_motion() {
    still_panel(true);
}

fn still_panel(reduced: bool) {
    for mac in [false, true] {
        let policy = if reduced {
            ""
        } else {
            r#"motion(transition="none")"#
        };
        let plan = contract::compile(&format!(
            r#"component App:
  state open = true
  action close:
    {policy}
    open = false
  view:
    column:
      button "Close" testId="close" press=close
      text "x" testId="label" visibility=(open ? "visible" : "hidden") transition="visibility 600ms"
"#
        ))
        .unwrap();
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(mac))
                .unwrap();
        engine.open("/").unwrap();
        if reduced {
            engine.resize_preferences(1);
        }
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        let node = super::find(&mut engine, "close").unwrap();
        let label = super::find(&mut engine, "label").unwrap();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert!(engine.deadline().is_none(), "reduced={reduced}");
        super::present(&mut engine, &mut scene);
        assert!(scene.row::<Text>(label).is_none());
    }
}

#[test]
fn apple_visibility_keyframes_retire_with_the_mount() {
    let plan = contract::compile(
        r#"keyframes fadeAway:
  from opacity=1 visibility="visible"
  to opacity=0 visibility="hidden"

component App:
  state mounted = true
  action toggle:
    mounted = !mounted
  view:
    column:
      button "Toggle" testId="toggle" press=toggle
      if mounted:
        button "x" testId="label" press=toggle animation="fadeAway 600ms both"
"#,
    )
    .unwrap();
    for mac in [false, true] {
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(mac))
                .unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        let toggle = super::find(&mut engine, "toggle").unwrap();
        let first = super::find(&mut engine, "label").unwrap();
        let mut send = |event| {
            assert_eq!(engine.post(event), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            engine.deadline().map(|at| at.at_ms)
        };
        let tick = |ms| Event::Clock { by_ms: Some(ms) };
        assert_eq!(send(tick(599.)), Some(600.));
        assert_eq!(send(Event::Press { node: first }), None);
        assert_eq!(send(Event::Press { node: toggle }), Some(1199.));
        assert_eq!(send(tick(599.)), Some(1199.));
        super::present(&mut engine, &mut scene);
        let label = super::find(&mut engine, "label").unwrap();
        assert!(scene.reading_order().contains(&label));
        assert_eq!(engine.post(tick(1.)), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        super::present(&mut engine, &mut scene);
        assert!(!scene.reading_order().contains(&label));
        assert_eq!(
            scene.item(label).unwrap().node.flags & exact_scene::flag::PRESSABLE,
            0
        );
        assert_eq!(engine.post(tick(1.)), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert!(engine.take_revision().unwrap().is_none());
        assert_eq!(engine.post(Event::Press { node: label }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Dropped);
    }
}

#[test]
fn apple_visibility_keyframes_hold_the_end_under_reduce_motion() {
    let plan = contract::compile(
        r#"keyframes fadeAway:
  from opacity=1 visibility="visible"
  to opacity=0 visibility="hidden"

component Repro:
  view:
    column:
      text "x" testId="label" animation="fadeAway 600ms both"
"#,
    )
    .unwrap();
    for mac in [false, true] {
        let mut engine =
            exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(mac))
                .unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        super::present(&mut engine, &mut scene);
        let label = super::find(&mut engine, "label").unwrap();
        assert_eq!(scene.row::<Text>(label).unwrap().1, "x");
        assert_eq!(engine.deadline().unwrap().at_ms, 600.);
        engine.resize_preferences(1);
        super::present(&mut engine, &mut scene);
        assert!(scene.row::<Text>(label).is_none());
        assert!(engine.deadline().is_none());
    }
}

#[test]
fn apple_visibility_keyframes_without_opacity_observe_delay_and_launch_preferences() {
    let plan = contract::compile(
        r#"keyframes hide:
  from visibility="visible"
  to visibility="hidden"
component App:
  view:
    column:
      text "x" testId="label" animation="hide 600ms 100ms both"
"#,
    )
    .unwrap();
    for mac in [false, true] {
        for reduced in [false, true] {
            let mut engine =
                exact_core_engine::CoreEngine::selected(&plan, 1, host(VIEWPORT), apple_scene(mac))
                    .unwrap();
            engine.resize_preferences(u32::from(reduced));
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            super::present(&mut engine, &mut scene);
            let label = super::find(&mut engine, "label").unwrap();
            if !reduced {
                assert_eq!(engine.deadline().unwrap().at_ms, 700.);
                for ms in [99., 1., 1., 598., 1.] {
                    assert!(scene.row::<Text>(label).is_some());
                    assert_eq!(
                        engine.post(Event::Clock { by_ms: Some(ms) }),
                        Verdict::Queued
                    );
                    assert_eq!(engine.run(), Verdict::Accepted);
                    if let Some(revision) = engine.take_revision().unwrap() {
                        scene.apply(&revision).unwrap();
                        assert_eq!(
                            engine.acknowledge(super::receipt(revision.header)),
                            Verdict::Accepted
                        );
                    }
                }
            }
            assert!(scene.row::<Text>(label).is_none());
            assert!(engine.deadline().is_none());
        }
    }
}
