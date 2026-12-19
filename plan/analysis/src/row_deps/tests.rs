use super::*;
use exact_plan::{asm::Asm, builder::PlanBuilder, BindingKind, BindingsRow, TypeKind, Value};

#[test]
fn nested_rows_follow_executable_derives_and_keep_outer_reads() {
    let mut plan = PlanBuilder::new(0, 0);
    let ty = plan.primitive(TypeKind::Number);
    let init = plan.constant(&Value::Number(1.));
    let slot = plan.slot("gap", ty, init);
    let settled = plan.derive("base", ty, init);
    let mut sum = Asm::new();
    sum.load_slot(slot).load_derive(settled).simple(Opcode::Add);
    let body = plan.code(sum);
    let alias = plan.derive("sum", ty, body);
    plan.set_derive_unsettled(alias, None);

    let mut subject = Asm::new();
    subject.number(1.).list(1);
    let subject = plan.code(subject);
    let mut key = Asm::new();
    key.load_item(0);
    let key = plan.code(key);
    let (outer, arms) = plan.region(RegionKind::Each, None, None, 0, subject, key, 1);
    let owner = Some(arms[0]);
    let node = plan.node(0, None, owner, 0, &[], &[], None);
    let (inner, arms) = plan.region(RegionKind::Each, Some(node), owner, 0, subject, key, 1);
    let mut read = Asm::new();
    read.load_item(1).load_derive(alias).simple(Opcode::Add);
    let binding = BindingsRow {
        kind: BindingKind::Style,
        id: 0,
        written: true,
        expr: plan.code(read),
    };
    plan.node(0, None, Some(arms[0]), 0, &[binding], &[], None);
    let plan = plan.finish().unwrap();
    for (region, mask) in [(outer, 0), (inner, 1)] {
        let deps = row_dependencies(&plan, region);
        assert_eq!(deps.inputs, [Input::Slot(0), Input::Derive(0)]);
        assert_eq!(deps.outer_frames, mask);
        assert!(!deps.opaque);
    }
}

#[test]
fn the_last_frame_bit_covers_every_deeper_row() {
    assert_eq!(out_of(1 << 63, 1), 3 << 62);
    assert_eq!(out_of(1 << 63, 64), u64::MAX);
    assert_eq!(out_of(1 << 62, 64), 0);
}
