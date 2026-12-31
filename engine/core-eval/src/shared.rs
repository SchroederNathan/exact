//! An at-read derive runs in the frame that owns it. Its value is the same for
//! every reader there while the frame's cells, slots and items stand.
//!
//! Fixed products with no eligible body link [`op::load_derive`] and omit the cache.
use super::*;
use exact_plan::bytecode::CheckedInputs;

/// Calls, callbacks and record construction warrant a lookup on their own.
/// So does a conditional over two or more at-read derives: each level of a
/// chain of them would run the levels below it once for every path.
/// A repeated input can be two adjacent loads or one load bound to a
/// local. Follow lazy arguments too, as they can refuse navigation.
fn candidate(plan: &Plan, derive: u32, checked: &mut CheckedInputs) -> bool {
    use exact_plan::bytecode::{input_instructions, instructions, Instruction};
    use Opcode::*;
    let Option::Some(row) = plan.unsettled_body(derive) else {
        return false;
    };
    let code = plan.code_at(row.body);
    let works = |s: Instruction| match s.op {
        #[cfg(exact_functions)]
        CallFn => (plan.functions.get(s.args[0] as usize))
            .is_some_and(|row| row.form() != exact_plan::FunctionForm::Arithmetic),
        op => matches!(op, Call | Map | Filter | Record),
    };
    let branches = |s: &Instruction| {
        s.op == LoadDerive && {
            let input = s.args[0] as u32;
            plan.unsettled_body(input).is_some() && plan.component_prop(input).is_none()
        }
    };
    let direct = instructions(&code).any(|s| s.is_ok_and(works))
        || instructions(&code).flatten().any(|s| s.op == JumpIfFalse)
            && instructions(&code)
                .flatten()
                .filter(branches)
                .nth(1)
                .is_some();
    if !direct {
        let mut head = instructions(&code).flatten();
        let repeated = head.next().is_some_and(|a| {
            a.op == LoadDerive
                && plan.unsettled_body(a.args[0] as u32).is_some()
                && head.next().is_some_and(|b| {
                    b.op == BindLocal || b.op == LoadDerive && a.args[0] == b.args[0]
                })
        });
        if !repeated {
            return false;
        }
    }
    let allowed = |step: Instruction| match step.op {
        Call => Stdlib::from_wire(step.args[0] as u8).is_some_and(repeatable),
        LoadParam | StoreSlot | Command | Send | Refresh | MoreResource | RetryResource
        | CallActionProp => false,
        _ => true,
    };
    if direct {
        return checked.check(plan, &code, allowed);
    }
    // A repeated input must fit the same budget whichever reader runs first.
    let mut steps = input_instructions(plan, &code).enumerate();
    steps.all(|(index, step)| index < 64 && step.is_ok_and(allowed))
}

/// A route verb journals each refusal, and a measured box marks its reader for the next
/// render.
fn repeatable(call: Stdlib) -> bool {
    use Stdlib::*;
    calls::pure(call)
        || matches!(
            call,
            T | Top | Stack | Depth | Params | SearchParam | Fragment | PerformanceNow
        )
}

/// A lone load in an ordinary binding cannot reuse its result. A load in
/// a callback, an arm or another derive can run again at the same site.
fn readers(plan: &Plan) -> Vec<Option<bool>> {
    use exact_core::vm::KeyTable;
    use exact_plan::{bytecode::instructions, Code};
    let mut loads = alloc::vec![0u8; plan.derives.len()];
    let mut count = |body, sites| {
        let code = plan.code_at(body);
        for derive in exact_plan::bytecode::loaded_derives(&code) {
            if let Some(n) = loads.get_mut(derive.0 as usize) {
                *n = n.saturating_add(sites);
            }
        }
    };
    // Long bodies can be shared by many sites. Decode each range once,
    // but count every site so a repeated load cannot look like a lone one.
    let mut long = KeyTable::new();
    plan.each_step_body(&mut |body| {
        if body.len >= 4096 {
            long.bump_pair(body.offset, body.len);
        } else {
            count(body, 1);
        }
    });
    for (offset, len, sites) in long.iter_pairs() {
        count(Code { offset, len }, sites.min(u8::MAX as usize) as u8);
    }
    for node in plan.nodes.iter().filter(|n| n.arm.is_none()) {
        for id in node.bindings.iter() {
            let code = plan.code_at(plan.binding(id).expr);
            let mut end = 0;
            for step in instructions(&code).flatten() {
                if matches!(step.op, Opcode::Map | Opcode::Filter) {
                    end = end.max(step.args[0] as usize);
                } else if step.op == Opcode::LoadDerive && step.pc >= end {
                    if let Some(n @ 1) = loads.get_mut(step.args[0] as usize) {
                        *n = 0;
                    }
                }
            }
        }
    }
    loads
        .into_iter()
        .map(|n| (n == 0).then_some(false))
        .collect()
}

/// Whether a plan has a derive whose value readers can share.
pub fn shares(plan: &Plan) -> bool {
    let mut checked = CheckedInputs::default();
    plan.derives.iter().any(|d| d.unsettled)
        && readers(plan)
            .iter()
            .enumerate()
            .any(|(i, v)| v.is_none() && candidate(plan, i as u32, &mut checked))
}

#[cfg(exact_shared_derives)]
pub(crate) use cache::{read, Input};
#[cfg(exact_shared_derives)]
pub use cache::{Shareable, Shared};

#[cfg(not(exact_shared_derives))]
pub type Shared = ();

#[cfg(exact_shared_derives)]
mod cache {
    use super::*;
    use alloc::{collections::BTreeSet, rc::Rc};
    use core::cell::RefCell;

    /// Eligibility is fixed for the session, even when a guard changes its reads.
    #[derive(Default)]
    pub struct Shareable(RefCell<Option<Box<Eligibility>>>);

    struct Eligibility {
        found: Vec<Option<bool>>,
        counted: bool,
        checked: CheckedInputs,
    }

    impl Shareable {
        fn get(&self, plan: &Plan, derive: u32, ordinary: bool) -> bool {
            let mut cache = self.0.borrow_mut();
            let state = cache.get_or_insert_with(|| {
                Box::new(Eligibility {
                    found: alloc::vec![None; plan.derives.len()],
                    counted: false,
                    checked: CheckedInputs::default(),
                })
            });
            let id = derive as usize;
            if let Some(share) = state.found[id] {
                return share;
            }
            let share = candidate(plan, derive, &mut state.checked);
            // An executing load in a derive, callback or arm already proves
            // reuse is possible. Only a plain binding needs a second site.
            if share && ordinary && !state.counted {
                for (known, reader) in state.found.iter_mut().zip(readers(plan)) {
                    if known.is_none() {
                        *known = reader;
                    }
                }
                state.counted = true;
            }
            *state.found[id].get_or_insert(share)
        }
    }

    #[test]
    fn only_a_plain_binding_needs_the_reader_count() {
        use exact_plan::{asm::Asm, builder::PlanBuilder, BindingKind, BindingsRow, TypeKind};

        let mut b = PlanBuilder::new(0, 1);
        let number = b.primitive(TypeKind::Number);
        let mut price = Asm::new();
        price.number(2.75).call(Stdlib::Floor);
        let body = b.code(price);
        let row = b.derive("row", number, body);
        let tax = b.derive("tax", number, body);
        for id in [row, tax] {
            b.set_derive_unsettled(id, None);
        }
        let mut nested = Asm::new();
        nested.load_derive(row);
        let code = b.code(nested);
        b.derive("total", number, code);
        let mut plain = Asm::new();
        plain.load_derive(tax);
        let binding = BindingsRow {
            kind: BindingKind::Style,
            id: 0,
            expr: b.code(plain),
            written: true,
        };
        b.node(0, None, None, 0, &[binding], &[], None);
        let plan = b.finish().unwrap();

        for plain_first in [false, true] {
            let cache = Shareable::default();
            if plain_first {
                assert!(!cache.get(&plan, tax.0, true));
            }
            assert!(cache.get(&plan, row.0, false));
            assert_eq!(cache.0.borrow().as_ref().unwrap().counted, plain_first);
            assert!(!cache.get(&plan, tax.0, true));
            assert!(cache.get(&plan, row.0, false));
        }
    }

    /// A window observes the frame inputs actually read, including through another
    /// derive. Payload depths are relative to the reader during evaluation.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Input {
        Slot(SlotsId),
        Prop(u32),
        Item(u16),
        Index(u16),
        Bound(u16),
    }

    impl Fuel {
        pub(crate) fn record(&mut self, input: Input) {
            if let Some(reads) = &mut self.inputs {
                if !reads.contains(&input) {
                    reads.push(input);
                }
            }
        }
    }

    /// A derive's value with what its evaluation read and spent.
    struct Kept {
        value: Value,
        cells: BTreeSet<usize>,
        inputs: Vec<Input>,
        cut: u16,
        lists: usize,
        calls: usize,
        levels: usize,
    }

    /// The values one frame holds, in the order of their derives.
    #[derive(Default)]
    pub struct Shared(Vec<(u32, Rc<Kept>)>);

    impl Shared {
        fn find(&self, derive: u32) -> Result<usize, usize> {
            self.0.binary_search_by_key(&derive, |(id, _)| *id)
        }
    }

    /// Run `body`, or answer with the value an earlier reader of the same frame left. The
    /// reader subscribes to the same cells and spends the same steps either way.
    pub(crate) fn read(
        f: &mut Frame<'_>,
        derive: u32,
        region: Option<u32>,
        cut: u16,
        body: impl FnOnce(&mut Frame<'_>) -> Result<Value, Trap>,
    ) -> Result<Value, Trap> {
        let ordinary = region.is_none() && cut == 0 && f.depth == 0 && f.callbacks.is_empty();
        if !f
            .scope
            .shareable()
            .is_some_and(|s| s.get(f.plan, derive, ordinary))
        {
            return body(f);
        }
        if let Some(value) = kept(f, derive, region, cut) {
            return Ok(value);
        }
        let outer = f.fuel.inputs.replace(Vec::new());
        let (lists, calls) = (f.fuel.lists, f.fuel.calls);
        let deepest = core::mem::replace(&mut f.fuel.deepest, f.depth);
        let earlier = f.scope.reads().map(core::mem::take);
        let result = body(f);
        let mut cells = match (f.scope.reads(), earlier) {
            (Some(reads), Some(earlier)) => {
                let cells = core::mem::replace(reads, earlier);
                reads.extend(&cells);
                cells
            }
            _ => BTreeSet::new(),
        };
        let inputs = core::mem::replace(&mut f.fuel.inputs, outer).unwrap();
        let value = result?;
        for &input in &inputs {
            // Only a window subscribes to an owned slot. Replay it through the
            // next reader's scope instead of copying the window's subscription.
            if let Input::Slot(id) = input {
                cells.remove(&(id.0 as usize));
            }
            f.fuel.record(input);
        }
        let frame = region.filter(|_| !inputs.is_empty());
        let levels = f.fuel.deepest - f.depth;
        f.fuel.deepest = f.fuel.deepest.max(deepest);
        if region.is_none() && !inputs.is_empty() {
            return Ok(value);
        }
        let kept = Kept {
            value: value.clone(),
            cells,
            inputs,
            cut,
            lists: f.fuel.lists - lists,
            calls: f.fuel.calls - calls,
            levels,
        };
        if let Some(values) = f.scope.values(frame) {
            if let Err(at) = values.find(derive) {
                values.0.insert(at, (derive, Rc::new(kept)));
            }
        }
        Ok(value)
    }

    fn kept(f: &mut Frame<'_>, derive: u32, region: Option<u32>, cut: u16) -> Option<Value> {
        let mut find = |frame| {
            let values = f.scope.values(frame)?;
            Some(values.0[values.find(derive).ok()?].1.clone())
        };
        let kept = find(None).or_else(|| find(Some(region?)))?;
        // Past a limit the body runs, so the trap names the instruction that passed it.
        if f.depth + kept.levels > MAX_CALL_DEPTH
            || f.fuel.calls + kept.calls > MAX_CALLS
            || f.fuel.lists + kept.lists > MAX_LISTS
        {
            return None;
        }
        // Replay the same local reads through this reader's window and key observers.
        // The derive may have been filled by a reader at a different lexical depth.
        let depth = |d: u16| d.checked_sub(kept.cut)?.checked_add(cut);
        for &input in &kept.inputs {
            use Input::*;
            let input = match input {
                Slot(id) => {
                    f.scope.slot(id, 0).ok()?;
                    input
                }
                Prop(id) => {
                    f.scope.component_prop(f.plan, id, 0, f.depth).ok()??;
                    input
                }
                Item(d) => {
                    let d = depth(d)?;
                    f.scope.item(d, 0).ok()?;
                    Item(d)
                }
                Index(d) => {
                    let d = depth(d)?;
                    f.scope.index(d, 0).ok()?;
                    Index(d)
                }
                Bound(d) => {
                    let d = depth(d)?;
                    f.scope.bound(d, 0).ok()?;
                    Bound(d)
                }
            };
            f.fuel.record(input);
        }
        f.fuel.lists += kept.lists;
        f.fuel.calls += kept.calls;
        f.fuel.deepest = f.fuel.deepest.max(f.depth + kept.levels);
        if let Some(reads) = f.scope.reads() {
            reads.extend(&kept.cells);
        }
        Some(kept.value.clone())
    }
}
