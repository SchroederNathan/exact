use super::*;
use alloc::rc::Rc;
use exact_core::layout_seam::LayoutKind;
use exact_plan::{asm::Asm, builder::PlanBuilder, RegionKind, SlotsId, TypeKind};

#[derive(Default)]
struct ListScope {
    list: Value,
}
impl Scope for ListScope {
    fn slot(&mut self, _: SlotsId, _: usize) -> Result<Value, Trap> {
        Ok(self.list.clone())
    }
    fn executable(&self, _: u32) -> Option<Rc<[exact_core_eval::Step]>> {
        None
    }
    fn cut(&self, _: Option<u32>) -> Option<u16> {
        None
    }
}

fn keyed_region_plan(field: Option<u16>) -> (Plan, u32) {
    let mut b = PlanBuilder::new(1, 1);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let ty = b.primitive(TypeKind::Unit);
    let init = b.constant(&Value::Unit);
    let slot = b.slot("items", ty, init);
    let mut subject = Asm::new();
    subject.load_slot(slot);
    let subject = b.code(subject);
    let mut key = Asm::new();
    key.load_item(0);
    if let Some(i) = field {
        key.field(i);
    }
    let key = b.code(key);
    let (region, _) = b.region(RegionKind::Each, Some(root), None, 0, subject, key, 1);
    (b.finish().unwrap(), region.0)
}

fn lower(p: &Plan) -> template::Forest {
    template::Template::declared(
        p,
        vec![],
        None,
        |_, _| Some(LayoutKind::Container),
        |_, _| Ok(None),
    )
    .unwrap()
    .lower_forest(p, exact_core_eval::lower)
    .unwrap()
}

#[test]
fn direct_item_key_fast_path_evaluates_fields_errors_and_budget() {
    let (p, region) = keyed_region_plan(Some(1));
    let forest = lower(&p);
    let reg = forest.region_exec(&p, region).unwrap();
    assert_eq!(reg.key.as_ref().unwrap().direct_item0(), Some(Some(1)));

    let refusal = |scope: &mut ListScope| {
        let err = forest
            .occurrences(region, &p, scope, &template::Fresh(0))
            .err()
            .unwrap();
        let mounted = forest.render(
            &p,
            scope,
            &Default::default(),
            &Default::default(),
            &mut None,
        );
        assert_eq!(mounted.err().as_ref(), Some(&err));
        let Trap::Reader { cause, .. } = err else {
            panic!("{err:?}")
        };
        *cause
    };
    let mut scope = ListScope {
        list: Value::list(vec![
            Value::record(vec![Value::Number(0.), Value::str("alpha")]),
            Value::record(vec![Value::Number(1.), Value::str("alpha")]),
            Value::record(vec![Value::Number(2.), Value::str("beta")]),
        ]),
    };
    let occ = forest
        .occurrences(region, &p, &mut scope, &template::Fresh(0))
        .unwrap();
    let ids: Vec<&str> = occ.keyed.iter().map(|(_, r)| &*r.identity).collect();
    assert_eq!(ids, vec!["s:alpha", "d1:s:alpha", "s:beta"]);
    assert!(occ.keyed.iter().all(|(_, r)| r.own));

    scope.list = Value::list(vec![Value::record(vec![Value::Number(0.)])]);
    assert_eq!(refusal(&mut scope), Trap::BadField { pc: 3, index: 1 });

    scope.list = Value::list(vec![Value::record(vec![Value::Number(0.), Value::Unit])]);
    assert!(matches!(
        refusal(&mut scope),
        Trap::TypeMismatch { pc: 6, .. }
    ));

    let huge = Value::str(&"k".repeat(exact_plan::strings::MAX_STRING / 2));
    scope.list = Value::list(vec![
        Value::record(vec![Value::Number(0.), huge.clone()]),
        Value::record(vec![Value::Number(1.), huge]),
    ]);
    assert_eq!(refusal(&mut scope), Trap::ValueTooLarge { pc: 6 });

    // Bare `key=item` (field=None) also takes the direct item-0 path and preserves duplicate numbering.
    let (p_bare, region_bare) = keyed_region_plan(None);
    let forest_bare = lower(&p_bare);
    let reg_bare = forest_bare.region_exec(&p_bare, region_bare).unwrap();
    assert_eq!(reg_bare.key.as_ref().unwrap().direct_item0(), Some(None));
    let mut bare_scope = ListScope {
        list: Value::list(vec![Value::str("z"), Value::str("z"), Value::Number(7.)]),
    };
    let bare_occ = forest_bare
        .occurrences(region_bare, &p_bare, &mut bare_scope, &template::Fresh(0))
        .unwrap();
    let bare_ids: Vec<&str> = bare_occ.keyed.iter().map(|(_, r)| &*r.identity).collect();
    assert_eq!(bare_ids, vec!["s:z", "d1:s:z", "n:7"]);
}

#[test]
fn a_forest_knows_from_its_plan_which_rows_can_pass_on_their_children() {
    let mut b = PlanBuilder::new(1, 1);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let items = b.constant(&Value::list(Vec::new()));
    let on = b.constant(&Value::Bool(true));
    let mut key = Asm::new();
    key.load_item(0);
    let key = b.code(key);
    let mut rows = Vec::new();
    // Enough arms for several words of flags.
    for order in 0..90 {
        let (_, arms) = b.region(RegionKind::Each, Some(root), None, order, items, key, 1);
        let arm = Some(arms[0]);
        let mut node = |parent, order| b.node(0, parent, arm, order, &[], &[], None);
        let row = node(None, 0);
        let leaf = node(Some(row), 0);
        node(Some(row), 1);
        let passes = match order % 5 {
            0 => false,
            1 => {
                node(None, 1);
                false
            }
            2 => {
                node(Some(leaf), 0);
                true
            }
            3 => {
                let second = node(None, 1);
                let inner = node(Some(second), 0);
                node(Some(inner), 0);
                true
            }
            _ => {
                b.region(RegionKind::When, Some(row), arm, 2, on, on, 2);
                true
            }
        };
        rows.push((arms[0], passes));
    }
    let p = b.finish().unwrap();
    let forest = lower(&p);
    for (arm, passes) in rows {
        assert_eq!(forest.forwards(arm), passes, "arm {}", arm.0);
        assert!(!forest.scoped(arm.0 as usize), "arm {}", arm.0);
    }
}

#[test]
fn monotonic_and_signed_zero_numeric_keys_number_duplicates_accurately() {
    let (p, region) = keyed_region_plan(None);
    let forest = template::Template::declared(
        &p,
        Vec::new(),
        None,
        |_, _| Some(LayoutKind::Container),
        |_, _| Ok(None),
    )
    .unwrap()
    .lower_forest(&p, exact_core_eval::lower)
    .unwrap();

    // Strictly ascending and strictly descending numeric keys skip duplicate hashing cleanly.
    for nums in [vec![1., 2., 3., 4.], vec![10., 5., 0., -3.]] {
        let mut scope = ListScope {
            list: Value::list(nums.iter().copied().map(Value::Number).collect()),
        };
        let occ = forest
            .occurrences(region, &p, &mut scope, &template::Fresh(0))
            .unwrap();
        let ids: Vec<&str> = occ.keyed.iter().map(|(_, r)| &*r.identity).collect();
        let expected: Vec<String> = nums.iter().map(|n| format!("n:{n}")).collect();
        assert_eq!(ids, expected.iter().map(String::as_str).collect::<Vec<_>>());
    }

    // -0.0 and +0.0 format identically and must fall back to duplicate numbering.
    let mut zeros = ListScope {
        list: Value::list(vec![
            Value::Number(-0.0),
            Value::Number(0.0),
            Value::Number(1.0),
        ]),
    };
    let occ = forest
        .occurrences(region, &p, &mut zeros, &template::Fresh(0))
        .unwrap();
    let ids: Vec<&str> = occ.keyed.iter().map(|(_, r)| &*r.identity).collect();
    assert_eq!(ids, vec!["n:0", "d1:n:0", "n:1"]);
}

#[test]
fn each_site_looks_up_its_siblings_only_at_start_and_finish() {
    use exact_core::keyed::tree::Siblings;

    #[derive(Default)]
    struct Tracked {
        inner: ListScope,
        parts: Siblings<Value>,
        reads: BTreeSet<usize>,
        visits: usize,
    }
    impl Scope for Tracked {
        exact_core_eval::forward_scope!(inner; slot, executable, cut);
        fn siblings(&mut self) -> Option<(&mut Siblings<Value>, &mut BTreeSet<usize>)> {
            self.visits += 1;
            Some((&mut self.parts, &mut self.reads))
        }
    }

    let mut b = PlanBuilder::new(1, 1);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let yes = b.constant(&Value::Bool(true));
    let (_, arms) = b.region(RegionKind::When, Some(root), None, 0, yes, yes, 2);
    for at in 0..4 {
        b.node(0, None, Some(arms[0]), at, &[], &[], None);
    }
    let plan = b.finish().unwrap();
    let forest = lower(&plan);
    let mut scope = Tracked::default();
    let (live, writes) = (Default::default(), Default::default());
    let render = |s: &mut Tracked| {
        forest
            .render(&plan, s, &live, &writes, &mut None)
            .unwrap()
            .0
    };
    assert_eq!(render(&mut scope).len(), 4);
    // One lookup per group and at most two per child, to start and finish.
    assert!(
        scope.visits <= 2 + 2 * 5,
        "{} sibling lookups",
        scope.visits
    );
    assert!(render(&mut scope).is_empty());
}

#[test]
fn only_settled_fields_skip_subject_normalization() {
    let mut b = PlanBuilder::new(1, 1);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let ty = b.primitive(TypeKind::Unit);
    let init = b.constant(&Value::Unit);
    let slot = b.slot("forecast", ty, init);
    let settled = b.derive("daily", ty, init);
    let local = b.derive("local", ty, init);
    b.set_derive_unsettled(local, None);
    let reply = b.resource("weather", "api", &[], ty, None);
    let mut cases = Vec::new();
    let mut add = |computed, emit: &dyn Fn(&mut Asm) -> &mut Asm| {
        let mut code = Asm::new();
        emit(&mut code);
        let expr = b.code(code);
        let order = cases.len() as u32;
        let (region, _) = b.region(RegionKind::Match, Some(root), None, order, expr, expr, 2);
        cases.push((region.0, computed));
    };
    add(false, &|a| a.load_slot(slot).field(0));
    add(false, &|a| a.load_derive(settled).field(0));
    add(true, &|a| a.load_derive(local).field(0));
    add(true, &|a| a.load_resource(reply).field(0));
    add(true, &|a| a.load_slot(slot).field(0).simple(Opcode::Some));
    let p = b.finish().unwrap();
    let forest = lower(&p);
    for (region, computed) in cases {
        assert_eq!(
            forest.region_exec(&p, region).unwrap().computed,
            computed,
            "region {region}"
        );
    }
}

#[test]
fn static_children_need_only_their_own_row_slots() {
    let mut b = PlanBuilder::new(1, 1);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let yes = b.constant(&Value::Bool(true));
    let (_, arms) = b.region(RegionKind::When, Some(root), None, 0, yes, yes, 2);
    for count in 0..=3 {
        let parent = b.node(0, None, Some(arms[0]), count, &[], &[], None);
        for i in 0..count {
            b.node(0, Some(parent), Some(arms[0]), i, &[], &[], None);
        }
    }
    let plan = b.finish().unwrap();
    let forest = lower(&plan);
    let mut scope = ListScope { list: Value::Unit };
    let (rows, _) = forest
        .render(
            &plan,
            &mut scope,
            &Default::default(),
            &Default::default(),
            &mut None,
        )
        .unwrap();
    assert_eq!(rows.len(), 4);
    for (count, row) in rows.iter().enumerate() {
        assert_eq!(row.children.len(), count);
        assert_eq!(row.children.capacity(), count);
    }
}
