use super::*;
use exact_plan::{
    asm::Asm, builder::PlanBuilder, BindingKind, BindingsRow, Code, DerivesId, RegionKind, Value,
};

impl<'a> Scalar<'a> for &'a str {
    const NUMBER: Self = "number";
    const STRING: Self = "string";
    const OTHER: Self = "other";

    fn literal(s: &'a str) -> Self {
        s
    }

    fn concat(self, _: Self) -> Self {
        Self::STRING
    }

    fn transform(_: Stdlib, _: impl Iterator<Item = Self>) -> Self {
        Self::OTHER
    }
}

fn unframed<'a, T: Scalar<'a>>(plan: &'a Plan) -> ReturnedValues<'a, T> {
    ReturnedValues::new(plan, &|_, _, _| unreachable!("unexpected frame read"))
}

fn binding(expr: Code) -> BindingsRow {
    BindingsRow {
        kind: BindingKind::Style,
        id: 0,
        written: true,
        expr,
    }
}

#[test]
fn repeated_item_reads_share_one_subject_per_region() {
    let mut p = PlanBuilder::new(0, 0);
    let mut item = Asm::new();
    item.load_item(0);
    let key = p.code(item);
    let mut arm = None;
    for _ in 0..8 {
        let mut subject = Asm::new();
        if arm.is_none() {
            subject.number(1.);
        } else {
            subject.load_item(0).load_item(0).simple(Op::Add);
        }
        subject.list(1);
        let subject = p.code(subject);
        let (_, arms) = p.region(RegionKind::Each, None, arm, 0, subject, key, 1);
        arm = Some(arms[0]);
    }
    p.node(0, None, arm, 0, &[binding(key), binding(key)], &[], None);
    let plan = p.finish().unwrap();
    let subject = |arm: Option<ArmsId>, depth, op| {
        assert_eq!((depth, op), (0, Op::LoadItem));
        let row = plan.region(plan.arm(arm?).region);
        Some(vec![(row.subject, row.arm)])
    };
    let mut returned = ReturnedValues::<&str>::new(&plan, &subject);
    for id in [BindingsId(0), BindingsId(1)] {
        assert_eq!(returned.binding(id, true), Some(BTreeSet::from(["number"])));
        assert_eq!(returned.lists.len(), plan.regions.len());
    }
}

#[test]
fn a_shared_fill_resolves_its_callers_once_per_load() {
    let mut p = PlanBuilder::new(0, 0);
    let mut item = Asm::new();
    item.load_item(0);
    let read = p.code(item);
    let subjects: Vec<_> = ["left", "right"]
        .map(|word| (p.constant(&Value::list(vec![Value::str(word)])), None))
        .into();
    let (_, arms) = p.region(RegionKind::Each, None, None, 0, subjects[0].0, read, 1);
    p.node(0, None, Some(arms[0]), 0, &[binding(read)], &[], None);
    let plan = p.finish().unwrap();
    let calls = std::cell::Cell::new(0);
    let resolve = |_, _, _| {
        calls.set(calls.get() + 1);
        Some(subjects.clone())
    };
    let mut returned = ReturnedValues::<&str>::new(&plan, &resolve);
    assert_eq!(
        returned.binding(BindingsId(0), true),
        Some(BTreeSet::from(["left", "right"]))
    );
    assert_eq!(calls.get(), 1);
}

#[test]
fn settled_derive_chains_are_independent_of_binding_order() {
    let mut p = PlanBuilder::new(0, 0);
    let ty = p.primitive(TypeKind::String);
    let mut body = p.constant(&Value::str("12px"));
    let mut bindings = Vec::new();
    for i in 0..1024 {
        let id = p.derive(&format!("d{i}"), ty, body);
        let mut alias = Asm::new();
        alias.load_derive(id);
        body = p.code(alias);
        if i == 1 || i == 63 || i == 1023 {
            bindings.push(binding(body));
        }
    }
    p.node(0, None, None, 0, &bindings, &[], None);
    let plan = p.finish().unwrap();
    for order in [[1, 0, 2], [0, 1, 2], [2, 1, 0]] {
        let mut returned = unframed::<&str>(&plan);
        for id in order {
            assert_eq!(
                returned.binding(BindingsId(id), true),
                Some(BTreeSet::from(["12px"]))
            );
        }
    }
}

#[test]
fn growing_derive_alternatives_share_their_prefix() {
    let mut p = PlanBuilder::new(0, 0);
    let ty = p.primitive(TypeKind::String);
    let count = 1024;
    let mut body = p.constant(&Value::str("0"));
    for i in 1..=count {
        let id = p.derive(&format!("d{i}"), ty, body);
        let mut branch = Asm::new();
        let prev = branch.label();
        let end = branch.label();
        branch
            .bool(true)
            .jump_if_false(prev)
            .str(p.str(&i.to_string()))
            .jump(end)
            .place(prev)
            .load_derive(id)
            .place(end);
        body = p.code(branch);
    }
    p.node(0, None, None, 0, &[binding(body)], &[], None);
    let plan = p.finish().unwrap();
    let mut returned = unframed::<&str>(&plan);
    for fold in [true, false] {
        let words = returned.binding(BindingsId(0), fold).unwrap();
        assert_eq!(words.len(), count + 1);
        assert!(words.contains("0") && words.contains("1024"));
        let cached: usize = returned.cache.values().flatten().map(Values::len).sum();
        let stored: usize = returned.stores.values().map(Values::len).sum();
        assert!(
            cached + stored <= 3 * count,
            "{cached} cached, {stored} stored"
        );
    }
}

#[test]
fn a_cyclic_derive_has_no_summary() {
    let mut p = PlanBuilder::new(0, 0);
    let ty = p.primitive(TypeKind::String);
    let mut read = Asm::new();
    read.load_derive(DerivesId(0));
    let cycle = p.code(read);
    assert_eq!(p.derive("cycle", ty, cycle), DerivesId(0));
    p.node(0, None, None, 0, &[binding(cycle)], &[], None);
    let plan = p.finish().unwrap();
    let mut returned = unframed::<&str>(&plan);
    assert_eq!(returned.binding(BindingsId(0), true), None);
}

#[test]
fn different_paths_through_one_writer_keep_both_fields_and_the_open_type() {
    let mut p = PlanBuilder::new(0, 0);
    let string = p.primitive(TypeKind::String);
    let pair = p.record("Pair", &[("a", string), ("b", string)]);
    let initial = p.constant(&Value::str("seed"));
    let saved = p.slot("saved", string, initial);
    let mut record = Asm::new();
    record.str(p.str("a")).str(p.str("b")).record(pair);
    let initial = p.code(record);
    let current = p.slot("current", pair, initial);

    for (name, index) in [("first", 0), ("second", 1)] {
        let mut copy = Asm::new();
        copy.load_slot(current).field(index).store_slot(saved);
        let body = p.code(copy);
        p.action(name, &[], &[saved], body);
    }
    let mut update = Asm::new();
    update
        .str(p.str("x"))
        .str(p.str("y"))
        .record(pair)
        .store_slot(current);
    let body = p.code(update);
    p.action("update", &[], &[current], body);

    let mut read = Asm::new();
    read.load_slot(saved);
    let expr = p.code(read);
    p.node(0, None, None, 0, &[binding(expr)], &[], None);
    let plan = p.finish().unwrap();
    let mut returned = unframed::<&str>(&plan);
    assert_eq!(
        returned.binding(BindingsId(0), true),
        Some(BTreeSet::from(["seed", "a", "b", "x", "y", "string"]))
    );
}

// Track string lengths up to four bytes to make each trip around a cycle observable.
impl<'a> Scalar<'a> for usize {
    const NUMBER: Self = 4;
    const STRING: Self = 4;
    const OTHER: Self = 4;

    fn literal(s: &'a str) -> Self {
        s.len().min(Self::STRING)
    }

    fn concat(self, rhs: Self) -> Self {
        (self + rhs).min(Self::STRING)
    }

    fn transform(_: Stdlib, _: impl Iterator<Item = Self>) -> Self {
        Self::STRING
    }
}

#[test]
fn a_writer_can_transform_a_previous_result_more_than_once() {
    let mut p = PlanBuilder::new(0, 0);
    let string = p.primitive(TypeKind::String);
    let initial = p.constant(&Value::str("a"));
    let saved = p.slot("saved", string, initial);
    let mut append = Asm::new();
    append
        .load_slot(saved)
        .str(p.str("x"))
        .simple(Op::Concat)
        .store_slot(saved);
    let body = p.code(append);
    p.action("append", &[], &[saved], body);
    let mut read = Asm::new();
    read.load_slot(saved);
    let expr = p.code(read);
    p.node(0, None, None, 0, &[binding(expr)], &[], None);
    let plan = p.finish().unwrap();
    let mut returned = unframed::<usize>(&plan);
    assert_eq!(
        returned.binding(BindingsId(0), true),
        Some(BTreeSet::from([1, 2, 3, 4]))
    );
}

#[test]
fn string_operations_bound_depth_and_the_cartesian_product_of_alternatives() {
    let mut p = PlanBuilder::new(0, 0);
    let mut bindings = Vec::new();
    for depth in [bytecode::MAX_VALUE_DEPTH, bytecode::MAX_VALUE_DEPTH + 1] {
        let mut expr = Asm::new();
        expr.str(p.str("a"));
        for _ in 0..depth {
            expr.call(Stdlib::Trim);
        }
        bindings.push(binding(p.code(expr)));
    }
    let side = bytecode::MAX_LIST_STEPS.isqrt();
    for width in [side - 1, side + 1] {
        let mut expr = Asm::new();
        for _ in 0..2 {
            for i in 0..width {
                expr.str(p.str(&i.to_string()));
            }
            expr.list(width).call(Stdlib::First).simple(Op::Unwrap);
        }
        expr.simple(Op::Concat);
        bindings.push(binding(p.code(expr)));
    }
    p.node(0, None, None, 0, &bindings, &[], None);
    let plan = p.finish().unwrap();
    let mut returned = unframed::<&str>(&plan);
    assert_eq!(
        returned.binding(BindingsId(0), true),
        Some(BTreeSet::from(["other"]))
    );
    assert_eq!(returned.binding(BindingsId(1), true), None);
    assert_eq!(
        returned.binding(BindingsId(2), true),
        Some(BTreeSet::from(["string"]))
    );
    assert_eq!(returned.binding(BindingsId(3), true), None);
    assert_eq!(
        returned.binding(BindingsId(1), false),
        Some(BTreeSet::from(["a"]))
    );
    assert_eq!(
        returned.binding(BindingsId(3), false).unwrap().len(),
        side as usize + 1
    );
    assert_eq!(returned.binding(BindingsId(3), true), None);
}
