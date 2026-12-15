use super::*;

const CAPTION: &str = r#"component App:
  view:
    column user-select="none":
      text "Caption"
"#;

#[test]
fn passive_box_excludes_text_without_selecting_a_presenter() {
    let plan = compile(CAPTION);
    assert_eq!(admit(&plan).unwrap().missing, Default::default());
    for host in [
        exact_core_plan::AdmissionHost::AppKit,
        exact_core_plan::AdmissionHost::AndroidCanvas,
    ] {
        let result = exact_core_link::DYNAMIC
            .admit_on(host, &plan, |_, _| {})
            .unwrap();
        assert!(result.missing.is_empty(), "{:?}", result.missing);
    }
    exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap();
    assert!(!exact_core_plan::uses_text_selection(&plan));
    assert!(exact_core_plan::presentation::resolve(&plan).is_empty());
    for other in [
        CAPTION.replace("column", "column tabindex=0"),
        CAPTION.replace("column", "column autofocus=true"),
        CAPTION.replace("column", "column href=\"/open\""),
        CAPTION
            .replace(
                "  view:",
                "  state seen = false\n  action mark:\n    seen = true\n  view:",
            )
            .replace("column", "column focus=mark"),
        CAPTION.replace("column", "button"),
        CAPTION.replace("none", "all"),
    ] {
        let invalid = compile(&other);
        let err = exact_core_link::admit_ios(&invalid, false).err().unwrap();
        assert!(err.contains("value.style.user_select"), "{other}: {err}");
    }
    let outline = compile(&CAPTION.replace("user-select", "outline-style"));
    assert_eq!(
        admit(&outline)
            .unwrap()
            .missing
            .get("value.style.outline_style"),
        Some(&1)
    );
}

#[test]
fn selection_exclusion_cannot_compete_with_a_group_or_theme() {
    use exact_kernel_style::StyleId;
    let label = "component App:\n  view:\n    text \"Caption\" user-select=\"none\"\n";
    for source in [CAPTION, label] {
        let mut builder = exact_plan::builder::PlanBuilder::from_plan(compile(source));
        builder.theme_entry("none", "", "#123456");
        let themed = builder.finish().unwrap();
        // Contract folds repeated styles. A decoded plan can still carry both.
        let mut mixed = compile(&source.replace("user-select", "cursor=\"text\" user-select"));
        let cursor = mixed
            .bindings
            .to_mut()
            .iter_mut()
            .find(|b| b.kind == exact_plan::BindingKind::Style && b.id == StyleId::Cursor as u16)
            .unwrap();
        cursor.id = StyleId::UserSelect as u16;
        let refused = [themed, mixed].map(|plan| {
            let wire = Plan::decode(&plan.encode()).unwrap();
            exact_core_link::emit_uikit(&wire, false, false, true, false)
                .is_err_and(|error| error.contains("value.style.user_select"))
        });
        assert_eq!(refused, [true; 2], "{source}");
    }
}

#[test]
fn controls_do_not_supply_selection_for_a_focusable_box() {
    let plan = compile(&CAPTION.replace("column", "column tabindex=0"));
    let mut links = exact_core_link::DYNAMIC;
    links.property_mask |= exact_core_plan::CONTROLS;
    let missing = links.admit(&plan).unwrap().missing;
    assert_eq!(missing.get("value.style.user_select"), Some(&1));
    links.property_mask &= !exact_core_plan::UNREAD_ROWS;
    let missing = links.admit(&plan).unwrap().missing;
    assert_eq!(missing.get("style.user_select"), Some(&1));
}

#[test]
fn a_selection_group_cannot_split_an_inline_paragraph() {
    let group = r#"user-select="text""#;
    let excluded = r#"user-select="none""#;
    let source = |owner, inner, paragraph, run, sibling| {
        format!(
            r#"component App:
  view:
    column {owner}:
      row {inner}:
        text {paragraph}:
          text "One"
          text "Two" {run}
      column {sibling}:
        text "Conclusion"
"#
        )
    };
    for valid in [
        source("", "", "", excluded, ""),
        source("", "", "", excluded, group),
        source(group, "", excluded, "", ""),
        source(group, "", excluded, excluded, ""),
        source(group, excluded, "", excluded, ""),
    ] {
        exact_core_link::emit_uikit(&compile(&valid), false, false, true, false)
            .unwrap_or_else(|e| panic!("{valid}: {e}"));
    }
    let changed = source(group, "", "", excluded, "");
    let plan = Plan::decode(&compile(&changed).encode()).unwrap();
    for controls in [0, exact_core_plan::CONTROLS] {
        let mut links = exact_core_link::DYNAMIC;
        links.property_mask |= controls;
        let report = links
            .admit_on(exact_core_plan::AdmissionHost::UIKit, &plan, |_, _| {})
            .unwrap();
        assert_eq!(report.missing.get("value.style.user_select"), Some(&1));
    }
    let error = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap_err();
    assert!(error.contains("value.style.user_select"), "{error}");
}

#[test]
fn an_inline_exclusion_checks_the_parent_of_a_conditional_arm() {
    let source = r#"component App:
  state show = true
  view:
    column user-select="text":
      column:
        text "One"
        if show:
          text "Two" user-select="none"
"#;
    let mut plan = compile(source);
    exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
    // Keep the arm and change just its parent into a composite paragraph.
    let parent = plan.regions.iter().find_map(|r| r.parent).unwrap();
    plan.nodes.to_mut()[parent.0 as usize].node_type = exact_core_plan::vocab::NodeType::Text as u8;
    let changed = Plan::decode(&plan.encode()).unwrap();
    let report = exact_core_link::DYNAMIC
        .admit_on(exact_core_plan::AdmissionHost::UIKit, &changed, |_, _| {})
        .unwrap();
    assert_eq!(report.missing.get("value.style.user_select"), Some(&1));
}

#[test]
fn selectable_paragraph_requires_a_native_apple_presenter() {
    let source = r#"component App:
  view:
    text "One mountain" user-select="text"
"#;
    let plan = compile(source);
    assert!(admit(&plan)
        .unwrap()
        .missing
        .contains_key("value.style.user_select"));
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        emit(&plan, false, false, true, false).unwrap();
        assert!(emit(&plan, false, false, false, false).is_err());
        for other in [
            source.replace("user-select", "overflow-wrap=\"anywhere\" user-select"),
            source.replace(
                "    text",
                "    column overflow-wrap=\"anywhere\":\n      text",
            ),
            source.replace("    text", "    button:\n      text"),
            source.replace("user-select", "tabindex=0 user-select"),
            source.replace("user-select", "href=\"/open\" user-select"),
            source.replace("text \"One mountain\"", "view"),
            source.replace("=\"text\"", "=\"all\""),
            source
                .replace("=\"text\"", "=(on ? \"none\" : \"text\")")
                .replace("  view:", "  state on = true\n  view:"),
        ] {
            assert!(
                emit(&compile(&other), false, false, true, false).is_err(),
                "{other}"
            );
        }
    }
}

#[test]
fn selectable_paragraph_checks_every_component_mount_and_slot() {
    for (use_site, definition) in [
        ("      Reader()\n      column:\n        view:\n          Reader()", r#"component Reader:
  view:
    text "Read" user-select="text""#),
        ("      Wrapper():\n        view height=16\n      Wrapper():\n        text \"Read\" user-select=\"text\"", r#"component Wrapper:
  slot
  view:
    column:
      children"#),
    ] {
        let source = format!("component App:\n  view:\n    view:\n{use_site}\n{definition}\n");
        let plan = contract::compile_at_tier(&source,contract::ComponentTier::Frames).unwrap();
        assert!(!plan.component_uses.is_empty(),"{source}");
        // The compiler may inline a component under a button. Mutate the
        // existing mount so the shared definition and slot stay intact.
        let mut nested = plan.clone();
        let button = compile("component App:\n  view:\n    button:\n      text \"Open\"\n");
        let parent = if definition.contains("slot") {
            plan.component_slots.iter().next().unwrap().parent.unwrap()
        } else {
            let wrapper = plan.component_uses.iter().last().unwrap().parent.unwrap();
            plan.node(wrapper).parent.unwrap()
        };
        nested.nodes.to_mut()[parent.0 as usize].node_type=button.nodes.iter().next().unwrap().node_type;
        for emit in [exact_core_link::emit_uikit,exact_core_link::emit_appkit] {
            emit(&plan,false,false,true,false).unwrap();
            let refusal=emit(&nested,false,false,true,false).err();
            assert!(refusal.as_ref().is_some_and(|s|s.contains("user_select")), "{source}: {refusal:?}");
        }
    }
}

#[test]
fn uikit_selection_groups_share_only_inherited_paragraphs() {
    for source in [
        "    column user-select=\"text\":\n      text \"One\"\n      text \"Two\"",
        "    column user-select=\"text\":\n      text \"Skip\" user-select=\"none\"\n      text \"Keep\"",
        "    column user-select=\"text\":\n      row user-select=\"none\":\n        text \"Skip\"\n      text \"Keep\"",
    ] {
        let plan = compile(&format!("component App:\n  view:\n{source}\n"));
        exact_core_link::admit_ios(&plan, false).unwrap();
        exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        assert!(exact_core_link::emit_uikit(&plan, false, false, false, false).is_err());
        assert!(exact_core_plan::uses_selection_group(&plan));
        let declared: Vec<_> = exact_core_plan::presentation::resolve(&plan)
            .iter()
            .filter_map(|(_, row)| row.selection)
            .collect();
        assert_eq!(declared, if source.contains("Skip") { vec![true, false] } else { vec![true] });
        for result in [admit(&plan).unwrap(), exact_core_link::DYNAMIC.admit_appkit(&plan).unwrap()] {
            assert!(result.missing.contains_key("value.style.user_select"));
        }
    }
    for value in ["none", "text"] {
        let plain = compile(&format!(
            "component App:\n  view:\n    text \"Hello\" user-select=\"{value}\"\n"
        ));
        assert!(!exact_core_plan::uses_selection_group(&plain));
        assert!(exact_core_plan::presentation::resolve(&plain).is_empty());
    }
    for body in [
        r#"    column user-select="all":
      text "Hello""#,
        r#"    column user-select=(on ? "none" : "text"):
      text "Hello""#,
        r#"    input aria-label="Field" user-select="text""#,
        r#"    column tabindex=0 user-select="text":
      text "Hello""#,
        "    button press=toggle user-select=\"text\":\n      text \"Press\"",
    ] {
        let plan = compile(&format!("component App:\n  state on = true\n  action toggle():\n    on = !on\n  view:\n{body}\n"));
        assert!(exact_core_link::admit_ios(&plan, false).is_err(), "{body}");
    }
}
