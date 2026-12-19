use super::*;
use crate::{resolve_length, CalcTable, LengthValue};
use crate::{
    BoxStyle, Budget, LayoutReleases, LayoutSession, LayoutTree, SimpleTree, SolverRegistry,
};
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

fn calculation_job() -> LayoutSession {
    LayoutReleases::default().into_job(
        1,
        1,
        SimpleTree::default(),
        SolverRegistry::new(|_, _| unreachable!("no layout")),
    )
}

#[test]
fn direct_writes_can_replace_the_calculation_table() {
    let mut job = calculation_job();
    let original = job.intern_calc(px_expression(7.));
    assert_eq!(job.write(|_| {}), crate::WriteDisposition::Applied);
    assert_eq!(job.intern_calc(px_expression(7.)), original);
    for size in [0, 1, 3] {
        let mut replacement = CalcTable::default();
        for i in 0..size {
            replacement.insert(px_expression(20. + f64::from(i)));
        }
        assert_eq!(
            job.write(move |tree| tree.calc = replacement),
            crate::WriteDisposition::Applied,
        );
        let id = job.intern_calc(px_expression(7.));
        assert_eq!(job.tree().calc.get(id).px, 7.);
        assert_eq!(job.intern_calc(px_expression(7.)), id);
        if size != 0 {
            assert_eq!(job.tree().calc.get(original).px, 20.);
        }
    }
}

#[test]
fn untracked_tree_writes_cannot_copy_a_scoped_calculation() {
    use crate::WriteDisposition;
    let mut job = calculation_job();
    let fixed = job.intern_calc(px_expression(7.));
    job.begin_txn();
    let held = job.intern_box_calc(px(42.));
    let mut style = BoxStyle::default();
    style.padding[0] = LengthValue::Calc(held);
    let owner = job.txn_insert(None, style.clone());
    let other = job.txn_insert(None, BoxStyle::default());
    while !job.commit_txn(&mut Budget::new(1)) {}
    assert_eq!(
        job.write(move |tree| tree.set_style(other, style)),
        WriteDisposition::ReadOnly,
    );
    job.begin_txn();
    job.txn_remove_begin(owner);
    while !job.txn_remove_step() {}
    while !job.commit_txn(&mut Budget::new(1)) {}
    job.begin_txn();
    assert_eq!(job.intern_box_calc(px(99.)), held);
    while !job.commit_txn(&mut Budget::new(1)) {}
    assert_eq!(
        job.write(move |tree| {
            let mut style = BoxStyle::default();
            style.padding[0] = LengthValue::Calc(fixed);
            tree.set_style(other, style);
        }),
        WriteDisposition::Applied,
    );
    assert_eq!(job.tree().style(other).padding[0], LengthValue::Calc(fixed));
}

#[test]
fn calculation_slots_follow_box_fields_across_removal_and_rollback() {
    let mut job = calculation_job();
    let permanent = job.intern_calc(px_expression(4.));
    job.begin_txn();
    let held = job.intern_box_calc(px(4.));
    let mut style = BoxStyle::default();
    style.padding[0] = LengthValue::Calc(held);
    let owner = job.txn_insert(None, style.clone());
    while !job.commit_txn(&mut Budget::new(1)) {}

    job.begin_txn();
    assert_eq!(job.intern_box_calc(px(4.)), held);
    let other = job.txn_insert(None, style);
    for key in [owner, other] {
        job.txn_remove_begin(key);
        while !job.txn_remove_step() {}
    }
    while !job.commit_txn(&mut Budget::new(1)) {}
    let before = job.state_text();

    job.begin_txn();
    assert_eq!(job.intern_box_calc(px(0.)), held);
    assert_ne!(job.intern_box_calc(px(-0.)), held);
    for i in 1..=64 {
        job.intern_box_calc(px(f64::from(i)));
    }
    while job.rollback_txn(&mut Budget::new(1)).is_none() {}
    assert_eq!(job.state_text(), before);

    job.begin_txn();
    assert_eq!(job.intern_box_calc(px(22.)), held);
    assert_eq!(job.tree().calc_table().get(permanent).px, 4.);
    while !job.commit_txn(&mut Budget::new(1)) {}
}

#[test]
fn adjusted_padding_and_its_linear_term_survive_reuse_of_the_original_tree() {
    let mut job = calculation_job();
    let term = CalcExpression {
        px: -260.,
        percent: "65".parse().unwrap(),
        ..Default::default()
    };
    let bounded = |expr| CalcValue::from(expr).nonnegative().unwrap();
    job.begin_txn();
    let source = job.intern_box_calc(bounded(term));
    let leaf = job.intern_box_calc(term.into());
    let shifted = job.offset_box_calc(source, 12.).unwrap();
    let mut repeated = source;
    for _ in 0..96 {
        repeated = job.offset_box_calc(repeated, 0.125).unwrap();
    }
    assert_eq!(repeated, shifted);
    let mut style = BoxStyle::default();
    style.margin[0] = LengthValue::Calc(leaf);
    style.padding[2] = LengthValue::Calc(shifted);
    let owner = job.txn_insert(None, style);
    while !job.commit_txn(&mut Budget::new(1)) {}

    job.begin_txn();
    let next = job.intern_box_calc(bounded(CalcExpression { px: 17., ..term }));
    assert_eq!(next, source);
    let tree = job.tree();
    for (width, margin, padding) in [(390, -6.5, 12.), (420, 13., 25.)] {
        let used = |value| {
            let basis = Some(LayoutUnit::from_raw(width * 64));
            resolve_length(value, basis, tree.calc_table())
                .unwrap()
                .unwrap()
                .to_f64()
        };
        assert_eq!(used(tree.style(owner).margin[0]), margin);
        assert_eq!(used(tree.style(owner).padding[2]), padding);
    }
    while !job.commit_txn(&mut Budget::new(1)) {}
}

#[test]
fn mounted_column_and_grid_lengths_keep_their_calculation_slots() {
    use crate::{Display, GridAutoRepeat, GridFlowTolerance, GridTrackSize::*};
    let mut job = calculation_job();
    job.begin_txn();
    // A separate slot per field keeps one retained length from masking a missed one.
    let mut ids = Vec::new();
    let mut length = || {
        let id = job.intern_box_calc(px(42. + ids.len() as f64));
        ids.push(id);
        LengthValue::Calc(id)
    };
    let mut style = BoxStyle {
        display: Display::None,
        ..Default::default()
    };
    style.column_style_mut().gap = length();
    style.grid.columns.push(Length(length()));
    style.grid.rows.push(FitContent(length()));
    for axis in 0..2 {
        style.grid_container.auto_tracks[axis].push(MinMax(Box::new((
            Length(length()),
            MinMax(Box::new((
                FitContent(length()),
                MinLength([length(), length()]),
            ))),
        ))));
        style.grid_container.auto_repeat[axis] = Some(GridAutoRepeat {
            at: 0,
            // More references than a single commit or rollback charge can retire.
            tracks: vec![Length(length()); 65],
            fit: false,
        });
    }
    style.grid_container.flow_tolerance = GridFlowTolerance::Length(length());
    let owner = job.txn_insert(None, style);
    while !job.commit_txn(&mut Budget::new(1)) {}
    let values = |job: &LayoutSession| {
        ids.iter()
            .map(|&id| job.tree().calc_table().get(id).px)
            .collect::<Vec<_>>()
    };
    let expected: Vec<_> = (0..ids.len()).map(|i| 42. + i as f64).collect();
    assert_eq!(values(&job), expected);

    let before = job.state_text();
    job.begin_txn();
    job.txn_set_style(owner, BoxStyle::default());
    let other = job.intern_box_calc(px(99.));
    assert!(!ids.contains(&other));
    assert_eq!(values(&job), expected);
    assert!(job.rollback_txn(&mut Budget::new(1)).is_none());
    while job.rollback_txn(&mut Budget::new(1)).is_none() {}
    assert_eq!(job.state_text(), before);

    job.begin_txn();
    job.txn_remove_begin(owner);
    while !job.txn_remove_step() {}
    assert!(!job.commit_txn(&mut Budget::new(1)));
    while !job.commit_txn(&mut Budget::new(1)) {}
    job.begin_txn();
    let mut recycled: Vec<_> = (0..ids.len())
        .map(|i| job.intern_box_calc(px(99. + i as f64)))
        .collect();
    recycled.sort_by_key(|id| id.0);
    assert_eq!(recycled, ids);
    while !job.commit_txn(&mut Budget::new(1)) {}
}

#[test]
fn column_gap_and_lane_tolerance_keep_their_percentage_axis_in_cache_keys() {
    use crate::{
        ConstraintSpace, Display, GridFlowTolerance, GridTrackSize, IntrinsicInput, Solver,
    };
    let mut tree = SimpleTree::default();
    let id = tree.calc.insert(CalcExpression {
        fraction: 0.5,
        ..Default::default()
    });
    let space = ConstraintSpace {
        percent_basis: [
            Some(LayoutUnit::from_raw(6400)),
            Some(LayoutUnit::from_raw(3200)),
        ],
        ..Default::default()
    };
    let mut columns = BoxStyle {
        display: Display::Block,
        ..Default::default()
    };
    columns.column_style_mut().count = core::num::NonZeroU16::new(2);
    columns.column_style_mut().gap = LengthValue::Calc(id);
    let mut lanes = BoxStyle {
        display: Display::GridLanes,
        ..Default::default()
    };
    lanes.grid_container.flow_tolerance = GridFlowTolerance::Length(LengthValue::Calc(id));
    let mut rows = lanes.clone();
    rows.grid.rows.push(GridTrackSize::Auto);
    for (style, solver, axis) in [
        (columns.clone(), Solver::Columns, 0),
        (lanes, Solver::Grid, 1),
        (rows, Solver::Grid, 0),
    ] {
        let node = tree.insert(None, style);
        let deps = tree.deps(node);
        let hints = tree.hints(node);
        let mut expected = [None; 2];
        expected[axis] = space.percent_basis[axis];
        assert_eq!(space.normalize_for(deps, hints).percent_basis, expected);
        let intrinsic = IntrinsicInput {
            percent_basis: space.percent_basis,
            ..Default::default()
        };
        assert_eq!(
            intrinsic
                .normalize_for(solver, deps, hints, tree.style(node), false)
                .percent_basis,
            expected
        );
    }
    columns.column_style_mut().gap = LengthValue::Px(f32::NAN);
    let invalid = tree.insert(None, columns);
    assert_eq!(
        tree.check_subtree(invalid),
        Err(crate::LayoutRefusal::InvalidLength(
            UnitDiagnostic::NanInput
        ))
    );
}

#[test]
fn text_lengths_hold_scoped_calculations_until_the_last_mounted_use() {
    use crate::{TextStyle, VerticalAlign};
    let mut job = calculation_job();
    job.begin_txn();
    let owner = job.txn_insert(None, BoxStyle::default());
    let half_plus = |px| {
        CalcExpression {
            px,
            fraction: 0.5,
            ..Default::default()
        }
        .into()
    };
    let align = job.intern_box_calc(half_plus(2.));
    let indent = job.intern_box_calc(half_plus(3.));
    let mut text = TextStyle::default();
    text.vertical_align = VerticalAlign::Length(LengthValue::Calc(align));
    text.properties_mut().indent.amount = LengthValue::Calc(indent);
    job.txn_set_text_style(owner, text);
    while !job.commit_txn(&mut Budget::new(1)) {}

    let before = job.state_text();
    let used = |job: &LayoutSession| {
        let tree = job.tree();
        let style = tree.text_style(owner);
        let VerticalAlign::Length(length) = style.vertical_align else {
            unreachable!()
        };
        let basis = Some(LayoutUnit::from_raw(80 * 64));
        let resolve = |l| {
            resolve_length(l, basis, tree.calc_table())
                .unwrap()
                .unwrap()
                .to_f64()
        };
        [
            resolve(length),
            resolve(style.properties.as_ref().unwrap().indent.amount),
        ]
    };
    assert_eq!(used(&job), [42., 43.]);
    assert_eq!(job.tree().deps(owner).calc, [1, 0]);
    job.begin_txn();
    job.txn_set_text_style(owner, TextStyle::default());
    assert_eq!(job.tree().deps(owner).calc, [0, 0]);
    job.intern_box_calc(px(99.));
    while job.rollback_txn(&mut Budget::new(1)).is_none() {}
    assert_eq!(job.state_text(), before);
    assert_eq!(used(&job), [42., 43.]);

    job.begin_txn();
    let mut other = BoxStyle::default();
    other.margin[0] = LengthValue::Calc(indent);
    let shared = job.txn_insert(None, other.clone());
    job.txn_set_text_style(owner, TextStyle::default());
    while !job.commit_txn(&mut Budget::new(1)) {}
    job.begin_txn();
    let reused = job.intern_box_calc(px(99.));
    assert_eq!(reused, align);
    assert_eq!(job.tree().calc_table().get(indent).fraction, 0.5);
    let mut text = TextStyle::default();
    text.properties_mut().indent.amount = LengthValue::Calc(indent);
    job.txn_set_text_style(owner, text);
    other.margin[0] = LengthValue::Calc(reused);
    job.txn_set_style(shared, other);
    while !job.commit_txn(&mut Budget::new(1)) {}
    job.begin_txn();
    job.txn_remove_begin(owner);
    while !job.txn_remove_step() {}
    while !job.commit_txn(&mut Budget::new(1)) {}
    job.begin_txn();
    assert_eq!(job.intern_box_calc(px(100.)), indent);
    while !job.commit_txn(&mut Budget::new(1)) {}
}
