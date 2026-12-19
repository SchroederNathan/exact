use exact_core::layout_seam::{Constraints, LayoutEnv, SessionInputs};
use exact_core_plan::{boot_selected, StyleColumn};
use exact_plan::{ComponentUsesId, Plan};

fn framed(content: &str) -> Plan {
    let source = format!(
        r#"component App:
  view:
    column:
{content}
component Wrapper:
  slot
  view:
    view:
      children
"#
    );
    contract::compile_at_tier(&source, contract::ComponentTier::Frames).unwrap()
}

#[test]
fn slot_lengths_read_items_and_option_payloads_in_the_callers_scope() {
    let row =
        r#"view width=`calc(env(safe-area-inset-left) + ${gap}px)` height=24 testId=`gap-${gap}`"#;
    let direct = r#"      for gap in [8, 16] key=gap:
        Wrapper():
          ROW
        Wrapper():
          view height=8"#;
    let nested = r#"      for gap in [8, 16] key=gap:
        Wrapper():
          for name in ["inner"] key=name:
            Wrapper():
              ROW"#;
    let option = r#"      for value in [8, 16] key=value:
        match some(value):
          some(gap):
            Wrapper():
              ROW
          none:
            Wrapper():
              view height=8"#;
    for content in [direct, nested, option] {
        let plan = framed(&content.replace("ROW", row));
        assert_eq!(plan.component_use_frames.len(), 2);
        let inputs = SessionInputs {
            layout_env: Some(LayoutEnv {
                viewport: [320., 640.],
                safe_area: [0., 0., 0., 9.],
                ..LayoutEnv::default()
            }),
            ..SessionInputs::from(1)
        };
        let space = Constraints::new(320 * 64, 640 * 64);
        let links = exact_core_link::dynamic(StyleColumn::Web);
        let live = boot_selected(&plan, inputs, space, "/", 0., links).unwrap();
        for (id, expected) in [("gap-8", 17), ("gap-16", 25)] {
            let node = live.target(id).unwrap();
            let width = live.reader().get(node).unwrap().layout.unwrap().rect.width;
            assert_eq!(width, expected * 64, "{content}");
        }
        let links = exact_core_link::emit(&plan).unwrap();
        assert!(links.contains("Op::InputPx") && links.contains("enable_insets"));
    }
}

#[test]
fn shared_fills_require_a_subject_from_every_caller() {
    let mut plan = framed(
        r#"      for edge in ["calc(env(safe-area-inset-left) + 8px)"] key=edge:
        Wrapper():
          view width=edge height=24
      for edge in ["calc(env(safe-area-inset-left) + 16px)"] key=edge:
        Wrapper()"#,
    );
    assert_eq!(plan.component_use_frames.len(), 1);
    let mut other = plan.component_use_frames[0].clone();
    other.use_id = ComponentUsesId(1);
    plan.component_use_frames.push(other);
    let mut wire = Plan::decode(&plan.encode()).unwrap();
    let links = exact_core_link::emit(&wire).unwrap();
    assert!(links.contains(" + 8px)") && links.contains(" + 16px)"));
    let fill = wire.component_use_frames[0].slot_arm.unwrap();
    for arm in [None, Some(fill)] {
        wire.component_uses[0].parent = None;
        wire.component_uses[0].arm = arm;
        wire.component_uses[0].order = 1;
        let invalid = Plan::decode(&wire.encode()).unwrap();
        let error = exact_core_link::linked_styles(&invalid).unwrap_err();
        assert!(error.contains("width"), "{error}");
    }
}
