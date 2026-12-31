use super::*;
use crate::builder::PlanBuilder;

#[test]
fn repeated_ranges_share_one_scan_and_keep_the_first_refusal() {
    let mut plan = PlanBuilder::new(0, 0).finish().unwrap();
    let mut bytes = vec![];
    for i in 0..8192 {
        bytes.push(Opcode::Number as u8);
        bytes.extend_from_slice(&(i as f64).to_le_bytes());
        bytes.push(Opcode::Return as u8);
    }
    plan.code = bytes.into();
    let rows = plan.bindings.to_mut();
    for i in 0..65536 {
        rows.push(BindingsRow {
            kind: BindingKind::Prop,
            id: (i / 8192) as _,
            expr: Code {
                offset: (i % 8192) * 10,
                len: 10,
            },
            written: true,
        });
    }
    let mut scratch = JumpChecks::default();
    plan.validate_tables_in::<{ table_id::ALL_MASK }, { 1 << table_id::BINDINGS }>(
        &mut plan.code.reader(),
        &mut scratch,
    )
    .unwrap();
    // The fixed text product has a single leaf and needs only the small cache.
    let expected_scans = if cfg!(exact_text_root) { 65536 } else { 8192 };
    assert_eq!(scratch.scans, expected_scans);

    // The same start with a shorter range loses its return. A later
    // invalid reference must not hide that first error.
    let rows = plan.bindings.to_mut();
    rows[60000].expr.len = 9;
    rows[60001].expr.offset = u32::MAX;
    let expected = PlanError::BadCode {
        table: "bindings",
        row: 60000,
        field: "expr",
        error: CodeError::NoReturn,
    };
    assert_eq!(plan.validate(), Err(expected.clone()));
    let wire = plan.encode();
    assert_eq!(Plan::decode(&wire).unwrap_err(), expected);
    assert_eq!(
        Plan::decode_static(Box::leak(wire.into_boxed_slice())).unwrap_err(),
        expected
    );
}
