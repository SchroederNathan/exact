use super::{admit, compile};

#[test]
fn plain_text_accepts_only_inert_selection_and_outline_literals() {
    for (name, key) in [
        ("outline-style", "outline_style"),
        ("user-select", "user_select"),
    ] {
        let plan = |node: &str, value: &str| {
            compile(&format!(
                "component App:\n  view:\n    {node} {name}=\"{value}\"\n"
            ))
        };
        let label = plan("text \"Hello\"", "none");
        assert_eq!(admit(&label).unwrap().missing, Default::default(), "{name}");
        exact_core_link::admit_ios(&label, false).unwrap();
        for node in [
            "input aria-label=\"Name\"",
            "text \"Hello\" tabindex=0",
            "text \"Hello\" autofocus=true",
        ] {
            let control = plan(node, "none");
            let mac = exact_core_link::DYNAMIC.admit_appkit(&control).unwrap();
            assert_eq!(
                mac.missing.contains_key(&format!("value.style.{key}")),
                name != "outline-style",
                "{node} {name}"
            );
            let missing = admit(&control).unwrap().missing;
            assert_eq!(missing.get(&format!("value.style.{key}")), Some(&1));
        }
    }
    let computed = compile(
        r#"component App:
  state on = true
  view:
    input aria-label="Field" outline-style=(on ? "none" : "solid")
"#,
    );
    let mac = exact_core_link::DYNAMIC.admit_appkit(&computed).unwrap();
    assert_eq!(mac.missing.get("value.style.outline_style"), Some(&1));
    let dynamic = compile(
        r#"component App:
  state on = true
  view:
    text "Hello" user-select=(on ? "none" : "text")
"#,
    );
    assert_eq!(
        admit(&dynamic)
            .unwrap()
            .missing
            .get("value.style.user_select"),
        Some(&1)
    );
    for value in ["text", "all"] {
        let label = compile(&format!(
            "component App:\n  view:\n    text \"Hello\" user-select=\"{value}\"\n"
        ));
        let missing = admit(&label).unwrap().missing;
        assert_eq!(missing.get("value.style.user_select"), Some(&1));
    }
}

#[test]
fn controls_cannot_supply_a_missing_outline_row() {
    let plan = compile("component App:\n  view:\n    text \"Label\" outline=\"none\"\n");
    let mut links = exact_core_link::DYNAMIC;
    links.property_mask |= exact_core_plan::CONTROLS;
    assert!(links.admit(&plan).unwrap().missing.is_empty());
    links.property_mask &= !exact_core_plan::UNREAD_ROWS;
    let missing = links.admit(&plan).unwrap().missing;
    assert_eq!(missing.get("style.outline_style"), Some(&1));
}

#[test]
fn controls_cannot_supply_an_outline_presenter() {
    let plan = compile("component App:\n  view:\n    view tabindex=0 outline=\"none\"\n");
    let mut links = exact_core_link::DYNAMIC;
    links.property_mask |= exact_core_plan::CONTROLS;
    let missing = links
        .admit_on(exact_core_plan::AdmissionHost::UIKit, &plan, |_, _| {})
        .unwrap()
        .missing;
    assert_eq!(missing.get("value.style.outline_style"), Some(&1));
    assert!(links.admit_appkit(&plan).unwrap().missing.is_empty());
}
