use super::{admit, compile, Plan};
use exact_core_plan::vocab::NodeType;
use exact_plan::{ComponentDefsId, ComponentUsesId, NodesId};

#[test]
fn hidden_text_requires_an_independent_label_at_every_component_mount() {
    let body = compile(
        r#"component App:
  view:
    column:
      Reserved()
      view:
        Reserved()
component Reserved:
  view:
    text "Reserved" visibility="hidden"
"#,
    );
    assert_eq!(body.component_defs.len(), 1);
    assert_eq!(body.component_uses.len(), 2);
    check_parents(&body, body.component_uses[1].parent.unwrap());
}

#[test]
fn hidden_text_requires_an_independent_label_at_the_slot_outlet() {
    let mut fill = compile(
        r#"component App:
  view:
    column:
      Panel():
        text "Reserved" visibility="hidden"
      Panel()
component Panel:
  slot
  view:
    column:
      children
      view
"#,
    );
    assert_eq!(fill.component_uses.len(), 2);
    let outlet = fill.component_slots[0].parent.unwrap();
    check_parents(&fill, outlet);

    // The wire can share both arms while keeping the two outlets distinct.
    let nested = fill
        .nodes
        .iter()
        .position(|n| n.parent == Some(outlet))
        .unwrap();
    let second = ComponentDefsId(1);
    fill.component_defs.push(fill.component_defs[0].clone());
    fill.component_uses[1].def = second;
    let mut slot = fill.component_slots[0].clone();
    slot.def = second;
    let nested = NodesId(nested as u32);
    slot.parent = Some(nested);
    fill.component_slots.push(slot);

    let mut unused = fill.clone();
    unused.nodes.to_mut()[nested.0 as usize].node_type = NodeType::Text as u8;
    assert!(admit(&Plan::decode(&unused.encode()).unwrap())
        .unwrap()
        .missing
        .is_empty());

    let mut frame = fill.component_use_frames[0].clone();
    frame.use_id = ComponentUsesId(1);
    fill.component_use_frames.push(frame);
    let wire = Plan::decode(&fill.encode()).unwrap();
    check_parents(&wire, nested);
}

#[test]
fn a_forwarded_outlet_can_also_mount_in_a_component_body() {
    let mut plan = compile(
        r#"component App:
  view:
    column:
      Panel():
        text "Reserved" visibility="hidden"
      Panel()
component Panel:
  slot
  view:
    column:
      Relay():
        children
      view:
        Relay():
          text "Footer"
component Relay:
  slot
  view:
    column:
      children
"#,
    );
    let mut outlet = plan
        .component_slots
        .iter()
        .find(|s| s.parent.is_none())
        .unwrap()
        .clone();
    let arm = outlet.arm.unwrap();
    let owner = outlet.def;
    let panel = plan.component_def(owner).arm;
    let caller = plan
        .component_uses
        .iter()
        .rposition(|u| u.arm == Some(panel))
        .unwrap();
    let parent = plan.component_uses[caller].parent.unwrap();
    let mut body = plan.component_def(plan.component_uses[caller].def).clone();
    body.arm = arm;
    outlet.def = ComponentDefsId(plan.component_defs.len() as u32);
    plan.component_uses[caller].def = outlet.def;
    plan.component_defs.push(body);
    plan.component_slots.push(outlet);
    check_forwarded_mounts(&plan, parent);

    // Moving the first outlet to Panel leaves the forwarding arm live only as a body.
    let first = plan
        .component_uses
        .iter()
        .find(|u| u.arm == Some(panel))
        .unwrap();
    let slot = plan
        .component_slots
        .iter_mut()
        .find(|s| s.parent.is_some())
        .unwrap();
    slot.def = owner;
    slot.arm = first.arm;
    slot.parent = first.parent;
    check_forwarded_mounts(&plan, parent);
}

fn check_forwarded_mounts(plan: &Plan, parent: NodesId) {
    let wire = Plan::decode(&plan.encode()).unwrap();
    let session = super::boot(
        &wire,
        1,
        Default::default(),
        exact_core_plan::StyleColumn::Web,
    )
    .unwrap();
    let scene = session.reader();
    let mounts = (0..scene.len())
        .filter(|&i| scene.node_at(i).unwrap().text == "Reserved")
        .count();
    assert_eq!(mounts, 2);
    check_parents(&wire, parent);
}

fn check_parents(plan: &Plan, parent: NodesId) {
    assert_eq!(admit(plan).unwrap().missing, Default::default());
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        emit(plan, false, false, true, false).unwrap();
    }
    for kind in [NodeType::Text, NodeType::Pressable, NodeType::List] {
        let mut nested = plan.clone();
        nested.nodes.to_mut()[parent.0 as usize].node_type = kind as u8;
        let nested = Plan::decode(&nested.encode()).unwrap();
        let missing = admit(&nested).unwrap().missing;
        assert_eq!(
            missing.get("value.style.visibility"),
            Some(&1),
            "{parent:?} as {kind:?}: {missing:?}"
        );
        for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
            assert!(emit(&nested, false, false, true, false)
                .unwrap_err()
                .contains("visibility"));
        }
    }
}

#[test]
fn hidden_text_in_a_region_needs_no_controls_or_images() {
    use exact_core_plan::{
        keyed_regions_with, CONTROLS, HIDDEN_TEXT, IMAGES, KEYED_REGIONS, REGIONS,
    };

    let plan = compile(
        r#"component App:
  view:
    scroll height=48:
      for i in range(2) key=i:
        text "Reserved" visibility="hidden"
"#,
    );
    for controls in [0, CONTROLS] {
        let mut links = exact_core_link::DYNAMIC;
        links.property_mask = (links.property_mask & !IMAGES) | controls;
        assert!(links.admit(&plan).unwrap().missing.is_empty());
        for (regions, reason) in [
            (None, "regions.unlinked"),
            (Some(REGIONS), "regions.kept-unlinked"),
            (Some(keyed_regions_with::<0>()), "regions.arm-bindings"),
            (
                Some(keyed_regions_with::<CONTROLS>()),
                "regions.arm-bindings",
            ),
        ] {
            links.regions = regions;
            let missing = links.admit(&plan).unwrap().missing;
            assert_eq!(
                missing.get(reason),
                Some(&1),
                "{controls} {reason}: {missing:?}"
            );
        }
        links.regions = Some(KEYED_REGIONS);
        assert!(links.admit(&plan).unwrap().missing.is_empty());
        links.property_mask &= !HIDDEN_TEXT;
        assert_eq!(
            links.admit(&plan).unwrap().missing.get("style.visibility"),
            Some(&1)
        );
    }
}

#[test]
fn host_controls_cannot_supply_a_missing_visibility_projection() {
    let plan = compile("component App:\n  view:\n    text \"Space\" visibility=\"hidden\"\n");
    let mut links = exact_core_link::DYNAMIC;
    links.property_mask |= exact_core_plan::CONTROLS;
    assert!(links.admit(&plan).unwrap().missing.is_empty());
    links.property_mask &= !exact_core_plan::HIDDEN_TEXT;
    let missing = links.admit(&plan).unwrap().missing;
    assert_eq!(missing.get("style.visibility"), Some(&1));
}

#[test]
fn hidden_text_requires_a_noninteractive_leaf_and_a_literal() {
    let label = |node: &str| compile(&format!("component App:\n  view:\n    {node}\n"));
    let plan = label(r#"text "Hello" visibility="hidden""#);
    assert_eq!(admit(&plan).unwrap().missing, Default::default());
    exact_core_link::admit_ios(&plan, false).unwrap();
    assert!(
        exact_core_link::translate(&plan, exact_core::layout_seam::Constraints::new(640, 640))
            .unwrap_err()
            .contains("scene projection")
    );
    for node in [
        r#"view visibility="hidden""#,
        r#"text "Hello" role="status" visibility="hidden""#,
        r#"text "Parent":
      if true:
        text "Inline" visibility="hidden""#,
        r#"text "Parent" visibility="hidden":
      text "Child""#,
        r#"text "Hello" tabindex=0 visibility="hidden""#,
        r#"text "Hello" visibility="collapse""#,
        r#"text "Hello" visibility="visible""#,
        r#"scroll height=48:
      text "Focusable" tabindex=0 visibility="hidden""#,
        r#"scroll height=48:
      text "Parent":
        text "Inline" visibility="hidden""#,
        r#"list height=48:
      text "Cell" visibility="hidden""#,
    ] {
        let missing = admit(&label(node)).unwrap().missing;
        assert_eq!(missing.get("value.style.visibility"), Some(&1), "{node}");
    }
    for node in [
        r#"scroll height=48:
      text "Reserved" visibility="hidden""#,
        r#"scroll height=48:
      if true:
        for i in range(2) key=i:
          text `Reserved ${i}` visibility="hidden" height=24"#,
        r#"column:
      if true:
        text "Hello" visibility="hidden""#,
        r#"column:
      if true:
        text "First"
      view:
        text "Hello" visibility="hidden"
      if true:
        text "Last""#,
    ] {
        let plan = label(node);
        assert!(admit(&plan).unwrap().missing.is_empty(), "{node}");
        exact_core_link::admit_ios(&plan, false).unwrap();
    }
    let computed = compile(
        r#"component App:
  state hide = true
  view:
    text "Hello" visibility=(hide ? "hidden" : "visible")
"#,
    );
    let missing = admit(&computed).unwrap().missing;
    assert_eq!(missing.get("value.style.visibility"), Some(&1));
}
