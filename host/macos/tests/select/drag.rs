use super::{emit_links, select_for_plan, MacosAppConfig};

#[test]
fn pointer_drag_input_is_selected_for_appkit_only() {
    let config = MacosAppConfig::defaults_for("Divider");
    for (binding, expected) in [
        ("", false),
        (r#"cursor="col-resize""#, true),
        ("pointerdown=track", true),
        ("pointermove=track", true),
        ("pointerup=track", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state x = 0\n  action track(e: PointerEvent):\n    x = e.clientX\n  view:\n    column width=7 height=100 {binding}\n"
        )).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.pointer, expected, "{binding}");
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("SceneTable.pointertarget"), expected);
        if binding.starts_with("pointer") {
            assert!(selected.native_hints && selected.captured.is_some_and(|c| c.shown));
            exact_core_link::emit_appkit(&plan, false, false, true, selected.scene_admission)
                .unwrap_or_else(|error| panic!("{binding}: {error}"));
            assert!(exact_core_link::admit_ios(&plan, false).is_err());
        }
    }
}

#[test]
fn layout_pan_selects_captured_input_without_pointer_handlers() {
    let config = MacosAppConfig::defaults_for("Pan");
    for release in ["", "panrelease=move"] {
        let plan = contract::compile(&format!(
            "component App:\n  state x = 0\n  action move(dx: number, dy: number):\n    x = dx + dy\n  view:\n    column width=70 height=100 pan=move {release}\n"
        )).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(selected.pointer && selected.native_hints);
        assert!(selected.captured.is_some_and(|inputs| inputs.shown));
        exact_core_link::emit_appkit(&plan, false, false, true, selected.scene_admission).unwrap();
    }
}
