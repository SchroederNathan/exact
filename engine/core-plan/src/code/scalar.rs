use crate::display_scope::{guard_payload, input_type, reads_at_use, DisplayScope};
use exact_core::vm::KeyTable;
use exact_plan::bytecode::stack::{declared, enum_member, type_fits, Detail, Operand, StackTypes};
use exact_plan::{
    bytecode::instructions, ArmsId, BindingsRow, Opcode as Op, Plan, Stdlib, TypeKind as Kind,
    TypesId,
};

use Detail::{Failure, Plain, Typed};
use Kind::{Bool, List, Number, Option as Optional, Record, String};

type Types = StackTypes<{ super::MAX_CHOICE_DEPTH }>;

#[derive(Default)]
struct Checked<'a> {
    seen: KeyTable<Option<Operand>>,
    calls: bool,
    scope: Option<&'a DisplayScope<'a>>,
}

enum Goal {
    Choice,
    Input(TypesId, bool),
    Positions(bool),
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
        ..Default::default()
    };
    let mut types = Types::default();
    Some(check(p, arm, b, Goal::Choice, &mut checked, 0, &mut types)?.0)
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
) -> bool {
    let check = choice::<COMPONENTS, { crate::GUARD_CALLS }, true, ROWS>;
    check(scope.plan, arm, b, Some(scope), true) == Some(String)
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

// A jump can end a paint alternative or just a subexpression of its guard.
// Follow the exit until an instruction uses the value or returns it unchanged.
fn returned(code: &[u8], next: usize) -> Option<bool> {
    let mut reader = exact_plan::bytes::Reader::new(code);
    reader.bytes(next).ok()?;
    loop {
        let step = exact_plan::bytecode::decode(&mut reader).ok()?;
        match step.op {
            Op::DropLocal => {}
            Op::Jump => {
                let skip = (step.args[0] as usize).checked_sub(reader.position())?;
                reader.bytes(skip).ok()?;
            }
            op => return Some(op == Op::Return),
        }
    }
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
    if depth == super::MAX_CHOICE_DEPTH {
        return None;
    }
    let rotation = crate::paint::rotates(b);
    let guard_calls = SELECT & crate::GUARD_CALLS != 0 && checked.calls;
    // Capturing the mode by reference retains the list producer in direct row products.
    let computed = || FILTER && ROWS == 2;
    let producer = || computed() && !matches!(goal, Goal::Choice | Goal::Input(..));
    let (expected, mounted) = match goal {
        Goal::Choice | Goal::Payload(_) => (None, FILTER),
        Goal::Positions(mounted) => (None, mounted),
        Goal::Input(ty, mounted) | Goal::Producer(ty, mounted) => (Some(ty), FILTER && mounted),
    };
    let scope = checked.scope;
    let inputs = scope.and_then(DisplayScope::callers::<COMPONENTS>);
    let child = |types: &mut Types, checked: &mut Checked<'_>, owner, expr, goal| {
        let inner = BindingsRow { expr, ..*b };
        let check = result::<COMPONENTS, SELECT, FILTER, ROWS>;
        check(plan, owner, &inner, goal, checked, depth + 1, types)
    };
    // A shorter path or a check at mount cannot stand in for an earlier read.
    let visit = |checked: &mut Checked<'_>, index: usize, mounted: bool, mode: u128| {
        let mode = (u128::from(mounted) << 2) | mode;
        let key = ((index as u128) << 64) | ((depth as u128) << 3) | mode;
        checked.seen.get_or_insert_with(key, || None)
    };
    let code = plan.code_at(b.expr);
    let checked_input = |types: &mut Types, checked: &mut Checked<'_>, reader, op, id, next| {
        let ty = input_type::<COMPONENTS>(plan, reader, op, id, rotation, mounted)?;
        let slot = op == Op::LoadSlot;
        if slot && (!mounted || plan.slots[id as usize].owner.is_none()) {
            return Some(ty);
        }
        // A derive that supplies the paint itself still has to obey the
        // guard table. Its typed inputs can use ordinary expressions.
        let in_producer = computed()
            && (producer() || slot || plan.type_(ty).kind != String || !returned(&code, next)?);
        let index = id as usize + if slot { plan.derives.len() } else { 0 };
        // Slots and settled derives check their declared types before a row can mount.
        let positions = in_producer
            && !slot
            && reads_at_use(plan, &plan.derives[id as usize])
            && matches!(goal, Goal::Positions(_))
            && crate::direct(&code, op).is_some();
        let mode = u128::from(in_producer) + u128::from(positions);
        let (_, fresh) = visit(checked, index, mounted, mode);
        if !fresh {
            return Some(ty);
        }
        let mut check_value = |owner, expr, at_mount| {
            let goal = match (in_producer, positions) {
                (_, true) => Goal::Positions(at_mount),
                (true, _) => Goal::Producer(ty, at_mount),
                _ => Goal::Input(ty, at_mount),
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
            check_value(row.owner, row.body, mounted && reads_at_use(plan, row))?;
        }
        Some(ty)
    };
    let constraint = expected
        .map(|ty| plan.type_(ty).elem.unwrap_or(ty))
        .filter(|&ty| FILTER && plan.type_(ty).kind == String && !plan.type_(ty).fields.is_empty());
    let (result, value) = types.expression(
        plan,
        &code,
        producer(),
        expected.filter(|&ty| {
            FILTER
                || plan
                    .type_(ty)
                    .elem
                    .is_none_or(|id| plan.type_(id).fields.is_empty())
        }),
        |types, step, receiver, next| {
            let arg = step.args[0];
            let mut detail = Plain;
            let can_project = FILTER || matches!(step.op, Op::LoadItem | Op::LoadResource);
            let mut operand_kind = |ty| {
                let row = plan.type_(ty);
                if producer() {
                    detail = declared(plan, ty).1;
                    return Some(row.kind);
                }
                let fits = |to| FILTER && type_fits(plan, ty, to);
                detail = match row.kind {
                    String => constraint
                        .filter(|&to| type_fits(plan, ty, to))
                        .map_or(Plain, Typed),
                    Record if can_project && next.op == Op::Field => Typed(ty),
                    List | Optional if expected.is_some_and(fits) => Plain,
                    Record | List | Optional if Some(ty) != expected => return None,
                    _ => Plain,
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
                    let ty = checked_input(types, checked, arm, step.op, arg as u32, next.pc)?;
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
                    let source = guard_payload::<COMPONENTS, false>(
                        plan,
                        inputs,
                        arm,
                        arg as usize,
                        step.op,
                    )?;
                    // Each region owns its arms. Its subject always runs in the same outer frame.
                    let index = plan.derives.len() + plan.slots.len() + source.arms.start as usize;
                    let count = step.op == Op::LoadIndex;
                    if FILTER {
                        let (owner, expr) = (source.arm, source.subject);
                        let read_item = computed() && !count;
                        let mode = u128::from(count) | (u128::from(read_item) << 1);
                        let (at, fresh) = visit(checked, index, true, mode);
                        if fresh {
                            scope?.available::<COMPONENTS>(owner, expr).then_some(())?;
                            if count && !computed() {
                                let id = crate::direct(&plan.code_at(expr), Op::LoadSlot)?;
                                let ty = checked_input(
                                    types,
                                    checked,
                                    owner,
                                    Op::LoadSlot,
                                    id,
                                    next.pc,
                                )?;
                                (plan.type_(ty).kind == List).then_some(())?;
                            } else if count {
                                child(types, checked, owner, expr, Goal::Positions(true))?;
                            } else if read_item {
                                let kind = if step.op == Op::LoadItem {
                                    List
                                } else {
                                    Optional
                                };
                                let value =
                                    child(types, checked, owner, expr, Goal::Payload(kind))?;
                                *checked.seen.by_index_mut(at) = Some(value);
                            }
                        }
                        if read_item {
                            return *checked.seen.by_index(at);
                        }
                    }
                    let input = |arm, op, id| checked_input(types, checked, arm, op, id, next.pc);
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
            match kind {
                Bool | Number | String => {}
                _ if producer() => {}
                Record if matches!(detail, Typed(_)) => {}
                Record if FILTER && expected.is_some() => {}
                List | Optional if expected.is_some() => {}
                _ => return None,
            }
            Some((kind, detail))
        },
    )?;
    let ty = match goal {
        Goal::Choice => return Some((result, value)),
        Goal::Payload(kind) if computed() => {
            (result == kind).then_some(())?;
            return types.element(plan, value);
        }
        Goal::Positions(_) => return (result == List).then_some((List, value)),
        Goal::Producer(ty, _) if computed() => {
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
    frame_input(
        p,
        guard_payload::<true, false>(p, None, arm, depth as usize, op)?,
        op,
        |owner, op, id| input_type::<true>(p, owner, op, id, false, false),
        |item| Some(p.type_(item).kind),
    )
}

fn frame_input(
    p: &Plan,
    source: &exact_plan::RegionsRow,
    op: Op,
    input: impl FnOnce(Option<ArmsId>, Op, u32) -> Option<TypesId>,
    project: impl FnOnce(TypesId) -> Option<Kind>,
) -> Option<Kind> {
    if op == Op::LoadIndex {
        return Some(Number);
    }
    let body = p.code_at(source.subject);
    for load in [Op::LoadSlot, Op::LoadDerive] {
        if let Some(id) = crate::direct(&body, load) {
            let row = p.type_(input(source.arm, load, id)?);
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
