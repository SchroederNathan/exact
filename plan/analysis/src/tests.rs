use super::*;

#[test]
fn empty_plan_has_no_press_router_writes() {
    assert!(!press_writes_router(&exact_plan::Plan::default()));
    assert_eq!(TIMER_FIRE_LIMIT, 4096);
}

#[test]
fn router_writes_distinguish_missing_press_and_other_handlers() {
    use exact_plan::{builder::PlanBuilder, EventKind, TypeKind, Value};

    let mut p = PlanBuilder::new(0, 0);
    let ty = p.primitive(TypeKind::Number);
    let zero = p.constant(&Value::Number(0.));
    let router = p.slot("router", ty, zero);
    let write = p.action("write", &[], &[router], zero);
    let read = p.action("read", &[], &[], zero);
    let input = (EventKind::Input, write, &[][..]);
    let absent = p.node(0, None, None, 0, &[], &[input], None);
    let idle = p.node(
        0,
        None,
        None,
        1,
        &[],
        &[(EventKind::Press, read, &[])],
        None,
    );
    let active = p.node(
        0,
        None,
        None,
        2,
        &[],
        &[input, (EventKind::Press, write, &[])],
        None,
    );
    let mut plan = p.finish().unwrap();
    assert_eq!(press_writes_router_at(&plan, active), Some(false));
    plan.router = Some(router);
    assert_eq!(press_writes_router_at(&plan, absent), None);
    assert_eq!(press_writes_router_at(&plan, idle), Some(false));
    assert_eq!(press_writes_router_at(&plan, active), Some(true));
    assert!(press_writes_router(&plan));
    plan.handlers.last_mut().unwrap().action = read;
    assert!(!press_writes_router(&plan));
}

#[test]
fn seeded_oversize_surface_record_message_names_limit() {
    let msg = surface_record::oversize(surface_record::MAX_BYTES + 1);
    assert!(msg.contains("16 MiB"), "{msg}");
}
