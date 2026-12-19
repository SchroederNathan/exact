use super::SwiftHooks;

#[test]
fn seeded_a_layout_pan_only_covers_its_own_pan_handlers() {
    for (child, missing) in [
        ("view", None),
        ("view longpress=hold", Some("handlers.event.longpress")),
        ("view panrelease=shift", Some("handlers.event.panrelease")),
        (r#"view gesture="long-press" longpress=hold"#, None),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state x = 0
  action shift(dx: number, dy: number):
    x = x + dx
  action hold:
    x = 0
  view:
    column pan=shift panrelease=shift pancancel=hold:
      {child}
"#,
        ))
        .unwrap();
        let result = crate::admit::admit_ios_plan(&plan, &crate::root(), false);
        if let Some(key) = missing {
            let errors = result.unwrap_err();
            assert!(
                errors.iter().any(|error| error.key.as_deref() == Some(key)),
                "{errors:?}"
            );
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn a_pan_without_styles_selects_input_and_the_uikit_scroll_policy() {
    let plan = contract::compile("component App:\n  state x = 0\n  action shift(dx: number, dy: number):\n    x = x + dx\n  view:\n    view pan=shift\n").unwrap();
    assert!(crate::selection::uses_box_transforms(&plan));
    assert!(super::super::plan_uses_gesture_commits(&plan));
    assert!(!exact_apple_stamp::gesture::needs_gesture_bridge(&plan));
    let captured =
        crate::build::captured_inputs::CapturedInputs::for_plan(&plan, false, false, false, false)
            .unwrap();
    assert!(captured.shown);
    crate::admit::admit_ios_plan(&plan, &crate::root(), false).unwrap();
    crate::admit::ios_links(&plan, false, false, true, true).unwrap();
    assert!(exact_core_link::emit_native(&plan, false, false, true, true).is_err());
    exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    let mut wired = String::new();
    SwiftHooks {
        transform: true,
        layout_pan: exact_core_plan::presentation::hears_pan(&plan),
        ..Default::default()
    }
    .emit(&mut wired);
    assert!(wired.contains("host.nativeInput(target, .pancancel"));
    assert!(wired.contains("target.target.generation == generation"));
    assert!(!wired.contains("ExactGestureBridge"));

    let mut passive = String::new();
    SwiftHooks {
        transform: true,
        gesture_commits: true,
        ..Default::default()
    }
    .emit(&mut passive);
    assert!(passive.contains("return ScrollPolicyPan("));
    assert!(!passive.contains("return LayoutPan"));
}

#[test]
fn a_pan_cannot_share_a_moving_box_or_select_a_canvas() {
    let plan = contract::compile(
        r#"component App:
  state x = 0
  action shift(dx: number, dy: number):
    x = x + dx
  view:
    column:
      view pan=shift
      view pan=shift gesture="swipe(both, knee=28, commit=56)"
"#,
    )
    .unwrap();
    assert_eq!(crate::selection::style_refusals(&plan), vec![(2, "pan")]);
    assert_eq!(
        crate::selection::style_refusals_for_product(&plan, false, true),
        vec![(1, "pan"), (2, "pan")]
    );
}

#[test]
fn reloadable_hosts_can_receive_their_first_layout_pan_after_linking() {
    use crate::build::{captured_inputs, resident, swift_hooks, swift_link};

    let root = crate::root();
    let app = root.join("apple/development");
    let source = app.join("app.contract");
    let seed = contract::compile_path(&source).unwrap();
    let hello = contract::compile_path(&root.join("apps/hello/app.contract")).unwrap();
    let (pan, map) = contract::compile_path_source_mapped(
        &source,
        "component App:\n  state x = 0\n  action shift(dx: number, dy: number):\n    x = x + dx\n  view:\n    view pan=shift\n",
    )
    .unwrap();
    let (surfaces, _) = resident::admit(&pan, &map, &app, &app, None).unwrap();
    assert!(surfaces.drawers.is_empty());
    let report = exact_core_link::dynamic(exact_core_plan::StyleColumn::Web)
        .admit_on(exact_core_plan::AdmissionHost::UIKit, &pan, |_, _| {})
        .unwrap();
    assert!(report.missing.is_empty(), "{:?}", report.missing);
    for (plan, resident, dynamic, canvas, expected) in [
        (&seed, true, false, false, true),
        (&hello, false, true, false, true),
        (&hello, false, false, false, false),
        (&pan, false, false, false, true),
        (&seed, true, false, true, false),
    ] {
        let mut sources = Vec::new();
        let hosts = swift_link::select_opt_in_hosts(
            plan,
            &app,
            canvas,
            resident,
            dynamic,
            &mut sources,
            &Default::default(),
        )
        .unwrap();
        let mut header = String::new();
        let mut links = String::new();
        swift_hooks::attach_optional_bridges(
            &app,
            false,
            &hosts,
            (false, false, false, false),
            &root,
            &mut header,
            &mut sources,
        );
        captured_inputs::emit_installers(
            &mut header,
            &mut links,
            canvas,
            resident,
            [false, false, false, false, hosts.gesture_commits],
        );
        hosts.emit(&mut links);
        let has = |name: &str| sources.iter().any(|path| path.ends_with(name));
        assert_eq!(
            has("LayoutPan.swift"),
            expected,
            "resident={resident}, dynamic={dynamic}, canvas={canvas}"
        );
        assert_eq!(has("GestureScroll.swift"), expected);
        assert_eq!(links.contains("return LayoutPan"), expected);
        assert!(!has("GestureBridge.swift"));
        assert!(!links.contains("dispatchGestureCommit("));
        assert_eq!(
            header.contains("install_gesture_receiver("),
            exact_core_plan::presentation::hears_pan(plan)
        );
    }
}
