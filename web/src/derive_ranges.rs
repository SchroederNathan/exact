//! Whether a derive that counts through `range` can trap.

use super::*;

pub(super) fn range_may_refuse(
    plan: &Plan,
    body: Code,
    actions: impl Iterator<Item = Code>,
) -> bool {
    if !effects(plan, body).range {
        return false;
    }
    // Contract bounds toFixed's digits at admission. A range count can still
    // trap unless its operand and every possible writer stay within the VM bound.
    let ops = crate::active::walk(plan, vec![body]);
    let is_range = |op: &exact_plan::bytecode::Instruction| {
        op.op == Opcode::Call && op.args[0] == exact_plan::Stdlib::Range as u64
    };
    let mut ranges = ops.iter().enumerate().filter(|(_, op)| is_range(op));
    let Some((at, _)) = ranges.next() else {
        return false;
    };
    if ranges.next().is_some()
        || ops.iter().any(|op| {
            use Opcode::*;
            match op.op {
                Call => !is_range(op) && op.args[0] != exact_plan::Stdlib::Length as u64,
                Number | LoadSlot | LoadDerive | Field | Return => false,
                _ => true,
            }
        })
    {
        return true;
    }
    let Some(count) = ops[..at].last() else {
        return true;
    };
    if count.op != Opcode::LoadSlot {
        return !range_literal(count);
    }
    let slot = count.args[0];
    let mut initial = instructions(plan.code(plan.slots[slot as usize].init));
    let known = initial
        .next()
        .is_some_and(|op| op.is_ok_and(|op| range_literal(&op)))
        && initial.all(|op| op.is_ok_and(|op| op.op == Opcode::Return));
    !known
        || actions
            .into_iter()
            .any(|action| !bounded_range_writes(plan, action, slot))
}

fn range_literal(op: &exact_plan::bytecode::Instruction) -> bool {
    op.op == Opcode::Number
        && op.number.fract() == 0.0
        && (0.0..=f64::from(exact_plan::bytecode::MAX_LIST_STEPS)).contains(&op.number)
}

fn bounded_range_writes(plan: &Plan, action: Code, slot: u64) -> bool {
    let ops = instructions(plan.code(action))
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    let stores =
        |op: &exact_plan::bytecode::Instruction| op.op == Opcode::StoreSlot && op.args[0] == slot;
    !ops.iter().any(stores)
        || !ops.iter().any(|op| crate::expr::fns::target(op.op))
            && ops
                .iter()
                .enumerate()
                .filter(|(_, op)| stores(op))
                .all(|(at, _)| at.checked_sub(1).is_some_and(|i| range_literal(&ops[i])))
}
