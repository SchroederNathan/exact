use super::*;

#[test]
fn a_mixed_choice_visits_each_target_once() {
    let plan = contract::compile(
        r##"component App:
  state visit = 1
  view:
    row -exact-scroll-content-inset=(visit == 1 ? `bottom #items-${visit}` : "bottom #other")
"##,
    )
    .unwrap();
    let code = plan
        .nodes
        .iter()
        .find_map(|n| targets(&plan, &n).next())
        .unwrap();
    let found = answers(&plan, code);
    assert_eq!(found.len(), 2);
}

#[test]
fn a_saved_bar_can_reach_each_arm_of_a_shared_jump() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, BindingKind, BindingsRow};
    let mut p = PlanBuilder::new(1, 1);
    let (a, b, c) = (p.str("bottom #a"), p.str("bottom #b"), p.str("bottom #c"));
    // Two conditions can leave their answers at the same return.
    let mut branch = Asm::new();
    let end = branch.label();
    branch
        .str(a)
        .bool(false)
        .jump_if_false(end)
        .simple(Opcode::Pop)
        .str(b)
        .bool(false)
        .jump_if_false(end)
        .simple(Opcode::Pop)
        .str(c)
        .place(end);
    // The arms can also bind a local that only the return reads.
    let mut bindings = Asm::new();
    let no = bindings.label();
    let ret = bindings.label();
    bindings
        .bool(true)
        .jump_if_false(no)
        .str(a)
        .bind_local()
        .jump(ret)
        .place(no)
        .str(b)
        .bind_local()
        .place(ret)
        .load_local(0)
        .drop_local();
    let mut id = Asm::new();
    id.str(p.str("a"));
    let root = p.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    let mut add = |kind: NodeType, order, prop: PropId, expr| {
        let row = BindingsRow {
            kind: BindingKind::Prop,
            id: prop as u16,
            expr: p.code(expr),
            written: true,
        };
        p.node(kind as u8, Some(root), None, order, &[row], &[], None);
    };
    add(NodeType::NativeView, 0, PropId::Id, id);
    add(NodeType::View, 1, PropId::ScrollContentInset, branch);
    let local = p.code(bindings);
    let mut plan = p.finish().unwrap();
    for code in [plan.bindings.get(1).unwrap().expr, local] {
        plan.bindings.to_mut()[1].expr = code;
        let saved = Plan::decode(&plan.encode()).unwrap();
        assert!(bar_reaches_native_view(&saved));
        assert!(bar_over_native_view(&saved).is_some());
    }
}
