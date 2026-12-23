use crate::display_scope::{guard_payload, input_type, reads_at_use, DisplayScope};
use exact_core::vm::KeyTable;
use exact_plan::bytecode::stack::{
    declared, enum_member, type_fits, Detail, Expression, Operand, StackTypes,
};
use exact_plan::{
    bytecode::{instructions, returns_value},
    ArmsId, BindingsRow, Opcode as Op, Plan, Stdlib, TypeKind as Kind, TypesId,
};

use Detail::{Failure, Plain, Typed};
use Kind::{Bool, List, Number, Option as Optional, Record, String};

type Types = StackTypes<{ super::MAX_CHOICE_DEPTH }>;

struct Checked<'a> {
    seen: KeyTable<Option<Operand>>,
    calls: bool,
    scope: Option<&'a DisplayScope<'a>>,
}

enum Goal {
    Choice,
    Input(TypesId, bool),
    Positions,
    Payload(Kind),
    Producer(TypesId, bool),
}

fn choice<const COMPONENTS: bool, const SELECT: u32, const FILTER: bool, const ROWS: u8>(
    p: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    scope: Option<&DisplayScope<'_>>,
    calls: bool,
) -> Option<Kind> {
    let check = result::<COMPONENTS, SELECT, FILTER, ROWS>;
    let mut checked = Checked {
        scope,
        calls,
        seen: KeyTable::default(),
    };
    let mut types = Types::default();
    let (kind, _) = check(p, arm, b, Goal::Choice, &mut checked, 0, &mut types)?;
    Some(kind)
}

pub(crate) fn boolean_choice<const COMPONENTS: bool>(
    p: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
) -> bool {
    choice::<COMPONENTS, 0, false, 1>(p, arm, b, None, false) == Some(Bool)
}

pub(crate) fn filter_choice<const COMPONENTS: bool, const ROWS: u8>(
    scope: &DisplayScope<'_>,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    calls: bool,
) -> bool {
    let check = choice::<COMPONENTS, { crate::GUARD_CALLS }, true, ROWS>;
    check(scope.plan, arm, b, Some(scope), calls) == Some(String)
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn scalar_choice<const SELECT: u32>(
    p: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    calls: bool,
) -> bool {
    matches!(
        choice::<true, SELECT, false, 1>(p, arm, b, None, calls),
        Some(Number | String)
    )
}

// The domain walk bounds the returned values. Check the stack on every path
// to a decision, including predicates and alternatives inside derives.
fn result<const COMPONENTS: bool, const SELECT: u32, const FILTER: bool, const ROWS: u8>(
    plan: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    goal: Goal,
    checked: &mut Checked<'_>,
    depth: usize,
    types: &mut Types,
) -> Option<Operand> {
    // The domain walk bounds filter alternatives separately from the
    // evaluations nested inside their condition.
    let limit = if FILTER {
        exact_core_eval::MAX_CALL_DEPTH
    } else {
        super::MAX_CHOICE_DEPTH - 1
    };
    if depth > limit {
        return None;
    }
    let rotation = crate::paint::rotates(b);
    let guard_calls = SELECT & crate::GUARD_CALLS != 0 && checked.calls;
    // A closure over const parameters lets the compiler omit producer checks for direct rows.
    let computed = || FILTER && ROWS == 2;
    let guard = guard_calls && matches!(goal, Goal::Choice | Goal::Input(..));
    // Direct calls use the guard table. A call inside a typed input still
    // lets a call-free condition use arithmetic on the result.
    let code = plan.code_at(b.expr);
    let direct_call = FILTER && guard && super::Scan::instructions(&code).any(|s| s.op == Op::Call);
    let producer = || computed() && !direct_call;
    let mode = if producer() {
        Expression::Producer
    } else if FILTER && !direct_call {
        Expression::Arithmetic
    } else {
        Expression::Guard
    };
    let (expected, mounted) = match goal {
        Goal::Choice | Goal::Payload(_) | Goal::Positions => (None, FILTER),
        Goal::Input(ty, mounted) | Goal::Producer(ty, mounted) => (Some(ty), FILTER && mounted),
    };
    let scope = checked.scope;
    let inputs = scope.and_then(DisplayScope::callers::<COMPONENTS>);
    let child = |types: &mut Types, checked: &mut Checked<'_>, owner, expr, goal| {
        let inner = BindingsRow { expr, ..*b };
        let check = result::<COMPONENTS, SELECT, FILTER, ROWS>;
        check(plan, owner, &inner, goal, checked, depth + 1, types)
    };
    // Reuse an input only at the same depth, evaluation phase and level of type checking.
    let visit =
        |checked: &mut Checked<'_>, index: usize, depth: usize, mounted: bool, mode: bool| {
            let mode = (u128::from(mounted) << 1) | u128::from(mode);
            let key = ((index as u128) << 64) | ((depth as u128) << 2) | mode;
            checked.seen.get_or_insert_with(key, || None)
        };
    // Settle the roots of each condition and row subject in dependency order.
    // A declared list type alone cannot distinguish a zero maximum from an unknown one.
    if computed() && matches!(goal, Goal::Choice | Goal::Positions | Goal::Payload(_)) {
        for i in scope?.settled_inputs(&code) {
            let (at, fresh) = visit(checked, i, 0, false, true);
            if fresh {
                let row = &plan.derives[i];
                let input = BindingsRow {
                    expr: row.body,
                    ..*b
                };
                let goal = Goal::Producer(row.ty, reads_at_use(plan, row));
                let check = result::<COMPONENTS, SELECT, FILTER, ROWS>;
                let value = check(plan, None, &input, goal, checked, 0, types)?;
                *checked.seen.by_index_mut(at) = Some(value);
            }
        }
    }
    let checked_input = |types: &mut Types, checked: &mut Checked<'_>, reader, op, id, next| {
        let ty = input_type::<COMPONENTS>(plan, reader, op, id, rotation, mounted)?;
        let slot = op == Op::LoadSlot;
        if slot && (!mounted || plan.slots[id as usize].owner.is_none()) {
            return Some((ty, None));
        }
        // A derive that supplies the paint itself still has to obey the
        // guard table. Its typed inputs can use ordinary expressions.
        let in_producer = computed()
            && (!guard || slot || plan.type_(ty).kind != String || !returns_value(&code, next)?);
        let index = id as usize + if slot { plan.derives.len() } else { 0 };
        if in_producer && !slot && !plan.derives[index].unsettled {
            let (at, _) = visit(checked, index, 0, false, true);
            return checked.seen.by_index(at).map(|value| (ty, Some(value)));
        }
        let (at, fresh) = visit(checked, index, depth, mounted, in_producer);
        if !fresh {
            return Some((ty, *checked.seen.by_index(at)));
        }
        let mut check_value = |owner, expr, at_mount| {
            let goal = if in_producer {
                Goal::Producer(ty, at_mount)
            } else {
                Goal::Input(ty, at_mount)
            };
            child(types, checked, owner, expr, goal)
        };
        if slot {
            let local = &plan.slots[id as usize];
            check_value(local.owner, local.init, true)?;
        } else if let Some(args) = inputs.and_then(|i| i.arguments.get(id.into())) {
            // A placeholder takes its value from each caller, even in hidden arms.
            for &(owner, expr) in args {
                check_value(owner, expr, true)?;
            }
        } else {
            let row = &plan.derives[id as usize];
            let mounted = mounted && reads_at_use(plan, row);
            let value = check_value(row.owner, row.body, mounted)?;
            *checked.seen.by_index_mut(at) = Some(value);
        }
        Some((ty, *checked.seen.by_index(at)))
    };
    let elem = expected.and_then(|ty| plan.type_(ty).elem);
    let constraint = elem
        .or(expected)
        .filter(|&ty| FILTER && plan.type_(ty).kind == String && !plan.type_(ty).fields.is_empty());
    let target =
        expected.filter(|_| FILTER || elem.is_none_or(|id| plan.type_(id).fields.is_empty()));
    let (result, value) =
        types.expression(plan, &code, mode, target, |types, step, receiver, next| {
            let arg = step.args[0];
            let mut detail = Plain;
            let can_project = FILTER || matches!(step.op, Op::LoadItem | Op::LoadResource);
            let mut operand_kind = |ty| {
                let row = plan.type_(ty);
                if producer() {
                    detail = declared(plan, ty).1;
                    return Some(row.kind);
                }
                let fits = |to| ty == to || FILTER && type_fits(plan, ty, to);
                detail = match row.kind {
                    Bool | Number => Plain,
                    String => constraint.filter(|&to| fits(to)).map_or(Plain, Typed),
                    Record if can_project && next.op == Op::Field => Typed(ty),
                    Record if FILTER && expected == Some(ty) => Plain,
                    List | Optional if expected.is_some_and(fits) => Plain,
                    _ => return None,
                };
                Some(row.kind)
            };
            let kind = match step.op {
                Op::Str => {
                    let id = exact_plan::StrId(arg as u32);
                    detail = constraint
                        .filter(|&ty| enum_member(plan, ty, id))
                        .map_or(Plain, Typed);
                    String
                }
                Op::LoadSlot | Op::LoadDerive => {
                    let (ty, value) =
                        checked_input(types, checked, arm, step.op, arg as u32, next.pc)?;
                    if producer() && matches!(value, Some((List, Detail::Nested(_)))) {
                        return value;
                    }
                    operand_kind(ty)?
                }
                Op::LoadResource
                    if producer() || SELECT & super::VIEWPORT_GUARD != 0 && rotation =>
                {
                    let resource = plan.resources.get(arg as usize)?;
                    if !producer()
                        && (plan.str(resource.source) != "exactViewport"
                            || plan.type_(resource.ty).kind != Record)
                    {
                        return None;
                    }
                    operand_kind(resource.ty)?
                }
                Op::FailureResource | Op::FailureMutation | Op::FailureMoreResource
                    if producer() =>
                {
                    // Inlined matches need no record in the plan's type table.
                    detail = Failure;
                    Optional
                }
                Op::PendingMutation | Op::FailedMutation if producer() => Bool,
                op if producer() && exact_core_eval::reads_resource(op) => Bool,
                Op::LoadItem | Op::LoadBound | Op::LoadIndex if ROWS != 0 => {
                    let payload = guard_payload::<COMPONENTS, false>;
                    let source = payload(plan, inputs, arm, arg as usize, step.op)?;
                    let input = |types: &mut Types, checked: &mut Checked<'_>, op, id| {
                        checked_input(types, checked, source.arm, op, id, next.pc).map(|v| v.0)
                    };
                    if FILTER {
                        // A region always reads its subject in the same outer frame.
                        let (owner, expr) = (source.arm, source.subject);
                        let index =
                            plan.derives.len() + plan.slots.len() + source.arms.start as usize;
                        let count = step.op == Op::LoadIndex;
                        let (at, fresh) = visit(checked, index, depth, true, count);
                        if fresh {
                            scope?.available::<COMPONENTS>(owner, expr).then_some(())?;
                            if computed() {
                                let goal = match step.op {
                                    Op::LoadIndex => Goal::Positions,
                                    Op::LoadItem => Goal::Payload(List),
                                    _ => Goal::Payload(Optional),
                                };
                                let value = child(types, checked, owner, expr, goal)?;
                                *checked.seen.by_index_mut(at) = Some(value);
                            } else if count {
                                let id = crate::direct(&plan.code_at(expr), Op::LoadSlot)?;
                                let ty = input(types, checked, Op::LoadSlot, id)?;
                                (plan.type_(ty).kind == List).then_some(())?;
                            }
                        }
                        if computed() && !count {
                            return *checked.seen.by_index(at);
                        }
                    }
                    let input = |op, id| input(types, checked, op, id);
                    frame_input(plan, source, step.op, input, operand_kind)?
                }
                Op::Field => match receiver? {
                    (Record, Typed(ty)) => {
                        let field = plan.type_(ty).fields.iter().nth(arg as usize)?;
                        operand_kind(plan.field(field).ty)?
                    }
                    (Record, Failure) if (arg as usize) < Plan::FAILURE_FIELDS.len() => String,
                    _ => return None,
                },
                Op::Call if guard_calls && receiver?.0 == String => {
                    match super::guard_call(b, step.op, arg)? {
                        Stdlib::Trim => String,
                        Stdlib::IsEmpty => Bool,
                        _ => return None,
                    }
                }
                _ => return None,
            };
            Some((kind, detail))
        })?;
    let ty = match goal {
        Goal::Choice => return Some((result, value)),
        Goal::Payload(kind) if computed() => {
            (result == kind).then_some(())?;
            return types.element(plan, value);
        }
        Goal::Positions => return (result == List).then_some((List, value)),
        Goal::Producer(ty, _) | Goal::Input(ty, _) if producer() => {
            types.assign(plan, (result, value), ty)?;
            return Some((result, value));
        }
        Goal::Input(ty, _) => ty,
        _ => return None,
    };
    let row = plan.type_(ty);
    (row.kind == result).then_some(())?;
    if result == String && !row.fields.is_empty() && value != Typed(ty) {
        // A caller owes the declared enum, even if its slot has no writes.
        (!FILTER).then_some(())?;
        super::binding_closed_values_with::<SELECT>(plan, b, true, |v| {
            v.conforms(plan, ty).then_some(())
        })?;
    }
    Some((result, value))
}

// Selection only needs to know what a successfully settled subject can publish.
// Admission also checks the subject body before trusting its declared type.
#[cfg(not(exact_core_no_std))]
pub(crate) fn frame_kind(p: &Plan, arm: Option<ArmsId>, op: Op, depth: u64) -> Option<Kind> {
    let source = guard_payload::<true, false>(p, None, arm, depth as usize, op)?;
    frame_input(
        p,
        source,
        op,
        |op, id| input_type::<true>(p, source.arm, op, id, false, false),
        |item| Some(p.type_(item).kind),
    )
}

fn frame_input(
    p: &Plan,
    source: &exact_plan::RegionsRow,
    op: Op,
    input: impl FnOnce(Op, u32) -> Option<TypesId>,
    project: impl FnOnce(TypesId) -> Option<Kind>,
) -> Option<Kind> {
    if op == Op::LoadIndex {
        return Some(Number);
    }
    let body = p.code_at(source.subject);
    for load in [Op::LoadSlot, Op::LoadDerive] {
        if let Some(id) = crate::direct(&body, load) {
            let row = p.type_(input(load, id)?);
            return match (op, row.kind) {
                (Op::LoadItem, List) | (Op::LoadBound, Optional) => project(row.elem?),
                _ => None,
            };
        }
    }
    let mut kind = None;
    let mut count = 0;
    let mut ops = instructions(&body);
    loop {
        let i = ops.next()?.ok()?;
        let next = match i.op {
            Op::Bool => Bool,
            Op::Str => String,
            Op::Number if i.number.is_finite() => Number,
            Op::Neg if kind == Some(Number) => continue,
            Op::List if op == Op::LoadItem && count == i.args[0] => break,
            Op::Some if op == Op::LoadBound && count == 1 => break,
            _ => return None,
        };
        if kind.replace(next).is_some_and(|k| k != next) {
            return None;
        }
        count += 1;
    }
    (ops.next()?.ok()?.op == Op::Return && ops.next().is_none()).then_some(kind?)
}
