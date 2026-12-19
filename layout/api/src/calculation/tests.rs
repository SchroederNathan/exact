use super::*;
use crate::{resolve_length, CalcTable, LengthValue};
use crate::{Rounding, UnitDiagnostic};

fn px(px: f64) -> CalcValue {
    px_expression(px).into()
}

#[test]
fn comparisons_resolve_once_and_keep_indefinite_percentages_unresolved() {
    let value = CalcValue::compare(
        CalcFunction::Clamp,
        vec![
            px(40.),
            CalcExpression {
                percent: "50".parse().unwrap(),
                px: 1.03125,
                ..Default::default()
            }
            .into(),
            px(70.),
        ],
    )
    .unwrap();
    let mut table = CalcTable::default();
    let length = LengthValue::Calc(table.insert_value(value));
    let against = |basis| resolve_length(length, basis, &table).unwrap();
    let basis = |px| Some(LayoutUnit::from_raw(px * 64));
    assert_eq!(against(None), None);
    assert_eq!(against(basis(40)), basis(40));
    assert_eq!(against(basis(99)), Some(LayoutUnit::from_raw(3234)));
    assert_eq!(against(basis(200)), basis(70));

    let crossed = CalcValue::compare(CalcFunction::Clamp, vec![px(10.), px(5.), px(3.)]).unwrap();
    let crossed = LengthValue::Calc(table.insert_value(crossed));
    assert_eq!(
        resolve_length(crossed, None, &table).unwrap(),
        Some(LayoutUnit::from_raw(640)),
        "a comparison without a basis folds to its pixels"
    );
}

#[test]
fn nested_comparisons_resolve_and_a_table_without_one_links_no_evaluator() {
    let half = CalcExpression {
        percent: "50".parse().unwrap(),
        ..Default::default()
    };
    let inner = CalcValue::compare(CalcFunction::Max, vec![px(10.), half.into()]).unwrap();
    let outer = CalcValue::compare(CalcFunction::Min, vec![inner, px(30.)]).unwrap();
    let mut table = CalcTable::default();
    let plain = LengthValue::Calc(table.insert(half));
    assert!(
        table.compare.is_none(),
        "a linear expression selects nothing"
    );
    let length = LengthValue::Calc(table.insert_value(outer));
    assert!(table.compare.is_some());
    let at = |px: i32, length| {
        resolve_length(length, Some(LayoutUnit::from_raw(px * 64)), &table).unwrap()
    };
    assert_eq!(at(10, length), Some(LayoutUnit::from_raw(640)));
    assert_eq!(at(40, length), Some(LayoutUnit::from_raw(1280)));
    assert_eq!(at(100, length), Some(LayoutUnit::from_raw(1920)));
    assert_eq!(at(40, plain), Some(LayoutUnit::from_raw(1280)));

    // A comparison entry in a table that selected no evaluator is refused.
    let mut bare = CalcTable::default();
    let marked = LengthValue::Calc(bare.insert(header(Operation::Function(CalcFunction::Min), 1)));
    bare.insert(half);
    assert_eq!(
        resolve_length(marked, Some(LayoutUnit::ZERO), &bare),
        Err(UnitDiagnostic::NanInput)
    );
    // An invalid comparison is refused as a not-a-number expression is.
    let nan = CalcValue::compare(CalcFunction::Max, vec![px(f64::NAN), px(1.)]).unwrap();
    let mut table = CalcTable::default();
    let nan = LengthValue::Calc(table.insert_value(nan));
    assert_eq!(
        resolve_length(nan, Some(LayoutUnit::ZERO), &table),
        Err(UnitDiagnostic::NanInput)
    );
}

/// Hostile lengths through the public table: a linear entry shaped like
/// a comparison's header, non-finite and enormous terms, and comparison
/// nesting at the node cap and one past it. Each resolves, saturates or
/// is refused by a diagnostic; none is read as a header.
#[test]
fn hostile_lengths_are_refused_or_saturated_and_never_read_as_a_header() {
    let mut table = CalcTable::default();
    // Selects the comparison evaluator for this table.
    let real = CalcValue::compare(
        CalcFunction::Max,
        vec![
            px(2.),
            CalcExpression {
                fraction: 0.5,
                ..Default::default()
            }
            .into(),
        ],
    )
    .unwrap();
    let real = LengthValue::Calc(table.insert_value(real));
    // A linear expression with an infinite fraction and header pixels,
    // followed by entries a header would read as its arguments.
    let forged = LengthValue::Calc(table.insert(header(Operation::Function(CalcFunction::Max), 2)));
    table.insert(px_expression(1e9));
    table.insert(px_expression(7.));
    let basis = Some(LayoutUnit::from_raw(6400));
    assert_eq!(
        resolve_length(forged, basis, &table),
        Err(UnitDiagnostic::NanInput)
    );
    assert_eq!(
        table.resolve(
            match forged {
                LengthValue::Calc(id) => id,
                _ => unreachable!(),
            },
            LayoutUnit::from_raw(6400),
            Rounding::Trunc
        ),
        Err(UnitDiagnostic::NanInput)
    );
    assert_eq!(
        resolve_length(real, basis, &table),
        Ok(Some(LayoutUnit::from_raw(3200)))
    );
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
        let px = LengthValue::Calc(table.insert(px_expression(value)));
        let fraction = LengthValue::Calc(table.insert(CalcExpression {
            fraction: value,
            ..Default::default()
        }));
        for length in [px, fraction] {
            match resolve_length(length, basis, &table) {
                Ok(Some(_)) | Err(_) => (),
                other => panic!("{value}: {other:?}"),
            }
        }
    }
    // Nesting: one leaf under 63 single-argument comparisons is 64 nodes.
    let nest = |depth: usize| {
        let mut value = px(1.);
        for _ in 0..depth {
            value = CalcValue::compare(CalcFunction::Min, vec![value])?;
        }
        Ok::<_, &str>(value)
    };
    assert!(nest(63).is_ok());
    assert_eq!(nest(64).unwrap_err(), "calc");
}

#[test]
fn comparison_visits_each_term_once_and_refuses_excess_work() {
    for count in [7, 63] {
        let value = CalcValue::compare(
            CalcFunction::Max,
            (0..count).map(|i| px(f64::from(i))).collect(),
        )
        .unwrap();
        let admissible = |work| work == count;
        let start = std::time::Instant::now();
        let mut visits = 0;
        let mut term = |expr: CalcExpression, _: bool| {
            visits += 1;
            expr.px
        };
        let mut entries = Vec::new();
        value.flatten(&mut entries);
        assert_eq!(
            walk(&entries, 0, false, &mut term, &scalar).0,
            f64::from(count - 1)
        );
        assert!(admissible(visits));
        println!("{count} terms: {visits} visits in {:?}", start.elapsed());
        let mut visits = 0;
        let mut duplicate = |expr: CalcExpression, _: bool| {
            visits += 1;
            core::hint::black_box(expr.at(LayoutUnit::ZERO));
            visits += 1;
            expr.at(LayoutUnit::ZERO)
        };
        walk(&entries, 0, false, &mut duplicate, &scalar);
        assert!(!admissible(visits));
    }
    assert_eq!(
        CalcValue::compare(CalcFunction::Min, vec![px(0.); 64]),
        Err("calc")
    );
}
