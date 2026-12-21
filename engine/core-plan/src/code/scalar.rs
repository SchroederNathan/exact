use crate::display_scope::{guard_payload, input_type, reads_at_use, DisplayScope};
use alloc::vec::Vec;
use exact_core::vm::KeyTable;
use exact_plan::{
    bytecode::instructions, ArmsId, BindingsRow, Opcode as Op, Plan, Stdlib, TypeKind as Kind,
    TypesId,
};

use Detail::{Empty, ListOf, Member, Plain, Rows, Scalar, Typed};
use Kind::{Bool, List, Number, Option as Optional, Record, String};

#[derive(Default)]
struct Checked<'a> {
    seen: KeyTable<()>,
    scope: Option<&'a DisplayScope<'a>>,
}

type Operand = (Kind, Detail);

#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Plain,
    // Trim can take a string outside its enum. Only literals and typed reads
    // prove membership in the expected set.
    Member,
    Empty,
    Scalar(Kind),
    Typed(TypesId),
    ListOf(Kind),
    Rows(TypesId),
}

fn item(p: &Plan, ty: TypesId) -> Detail {
    match p.type_(ty).kind {
        kind @ (Bool | Number | String) => Scalar(kind),
        _ => Typed(ty),
    }
}

// A match can carry a list through either a typed option or an inline some().
fn payload(value: Operand) -> Detail {
    match value {
        (List, Scalar(kind)) => ListOf(kind),
        (List, Typed(ty)) => Rows(ty),
        (Record, detail) => detail,
        (kind, _) => Scalar(kind),
    }
}

fn combine(a: Operand, b: Operand) -> Option<Operand> {
    if a.0 != b.0 {
        return None;
    }
    match (a.0, a.1, b.1) {
        (_, x, y) if x == y => Some(a),
        (String, _, _) => Some((String, Plain)),
        (Optional, Empty, _) => Some(b),
        (Optional, _, Empty) => Some(a),
        (List, Empty, _) | (List, Plain, Scalar(_) | Typed(_)) => Some(b),
        (List, _, Empty | Plain) => Some(a),
        _ => None,
    }
}

// An index can count the result of a list operation. Check its arguments
// without linking the standard library's signature strings.
fn producer_call(p: &Plan, stack: &mut Vec<Operand>, call: Stdlib) -> Option<Operand> {
    use Stdlib::*;
    let (kind, detail) = stack.pop()?;
    let mut take = |kind| stack.pop().filter(|v| v.0 == kind).map(|v| v.1);
    let result = match (call, kind, detail) {
        (First, List, _) => return Some((Optional, detail)),
        (At, Number, _) => return Some((Optional, take(List)?)),
        (ParseNumber, String, _) => return Some((Optional, Scalar(Number))),
        (Range, Number, _) => return Some((List, Scalar(Number))),
        (Split, String, _) if take(String).is_some() => return Some((List, Scalar(String))),
        (Slice, Number, _) if take(Number).is_some() => {
            return stack.pop().filter(|v| matches!(v.0, String | List))
        }
        (SortBy, Bool, _) if !matches!(take(List)?, Scalar(Bool) | Typed(_)) => {
            return Some((List, take(List)?))
        }
        (Concat, List, right) => return combine((List, take(List)?), (List, right)),
        (Flat, List, Typed(ty)) if p.type_(ty).kind == List => {
            return Some((List, item(p, p.type_(ty).elem?)))
        }
        (Flat, List, Plain | Empty) => return Some((List, detail)),
        (Join, String, _) if !matches!(take(List)?, Typed(_)) => String,
        (Sum, List, Plain | Empty | Scalar(Number)) => Number,
        (Length, List | String, _) => Number,
        (IsEmpty, List | String, _) => Bool,
        (
            Trim | ToLowerCase | ToUpperCase | EscapeHtml | EncodeURIComponent | EncodeRouteSegment,
            String,
            _,
        ) => String,
        (ToFixed | FormatDecimal, Number, _) if take(Number).is_some() => String,
        (ReplaceAll, String, _) if take(String).is_some() && take(String).is_some() => String,
        (ToString, Bool | Number | String, _) => String,
        (Min | Max, Number, _) if take(Number).is_some() => Number,
        (Round | Ceil | Floor | Sin | Cos, Number, _) => Number,
        (StartsWith | EndsWith, String, _) if take(String).is_some() => Bool,
        (IndexOf | Includes, _, _) => match (stack.pop()?.0, kind) {
            (List, _) | (String, String) if call == Includes => Bool,
            (List, _) | (String, String) => Number,
            _ => return None,
        },
        _ => return None,
    };
    Some((result, Plain))
}

enum Goal {
    Choice,
    Input(TypesId, bool),
    // The subject must produce a list. Its intermediate derives can be scalars.
    Producer(Kind, bool),
}

pub(crate) fn boolean_choice<const COMPONENTS: bool>(
    p: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
) -> bool {
    let check = result::<COMPONENTS, 0, false, true>;
    check(p, arm, b, Goal::Choice, &mut Checked::default(), 0, false) == Some(Bool)
}

pub(crate) fn filter_choice<const COMPONENTS: bool, const FRAMES: bool>(
    scope: &DisplayScope<'_>,
    arm: Option<ArmsId>,
    b: &BindingsRow,
) -> bool {
    let check = result::<COMPONENTS, { crate::GUARD_CALLS }, true, FRAMES>;
    let mut checked = Checked {
        scope: Some(scope),
        ..Default::default()
    };
    check(scope.plan, arm, b, Goal::Choice, &mut checked, 0, true) == Some(String)
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn scalar_choice<const SELECT: u32>(
    p: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    calls: bool,
) -> bool {
    let check = result::<true, SELECT, false, true>;
    matches!(
        check(p, arm, b, Goal::Choice, &mut Checked::default(), 0, calls),
        Some(Number | String)
    )
}

// The domain walk bounds the returned values. Check the stack on every path
// to a decision, including predicates and alternatives inside derives.
fn result<const COMPONENTS: bool, const SELECT: u32, const FILTER: bool, const FRAMES: bool>(
    plan: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    goal: Goal,
    checked: &mut Checked<'_>,
    depth: usize,
    calls: bool,
) -> Option<Kind> {
    if depth == super::MAX_CHOICE_DEPTH {
        return None;
    }
    let rotation = crate::paint::rotates(b);
    let guard_calls = SELECT & crate::GUARD_CALLS != 0 && calls;
    let producer = || FILTER && FRAMES && matches!(goal, Goal::Producer(..));
    let (expected, mounted) = match goal {
        Goal::Choice => (None, FILTER),
        Goal::Input(ty, mounted) => (Some(ty), FILTER && mounted),
        Goal::Producer(_, mounted) => (None, mounted),
    };
    let scope = checked.scope;
    let inputs = scope.filter(|_| COMPONENTS).and_then(|s| s.inputs.as_ref());
    let child = |checked: &mut Checked<'_>, owner, expr, goal| {
        let inner = BindingsRow { expr, ..*b };
        let check = result::<COMPONENTS, SELECT, FILTER, FRAMES>;
        check(plan, owner, &inner, goal, checked, depth + 1, calls).map(|_| ())
    };
    // A shorter path or a check at mount cannot stand in for an earlier read.
    let first = |seen: &mut KeyTable<()>, index: usize, mounted: bool, index_only: bool| {
        let mode = (u128::from(mounted) << 1) | u128::from(index_only);
        let key = ((index as u128) << 64) | ((depth as u128) << 2) | mode;
        seen.get_or_insert_with(key, || ()).1
    };
    let checked_input = |checked: &mut Checked<'_>, reader, op, id, index_only: bool| {
        let ty = input_type::<COMPONENTS>(plan, reader, op, id, rotation, mounted)?;
        let slot = op == Op::LoadSlot;
        if slot && (!mounted || plan.slots[id as usize].owner.is_none()) {
            return Some(ty);
        }
        let index = id as usize + if slot { plan.derives.len() } else { 0 };
        if !first(&mut checked.seen, index, mounted, index_only) {
            return Some(ty);
        }
        let mut check_value = |owner, expr, at_mount| {
            let goal = if index_only {
                Goal::Producer(plan.type_(ty).kind, at_mount)
            } else {
                Goal::Input(ty, at_mount)
            };
            child(checked, owner, expr, goal)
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
    let mut stack: Vec<Operand> = Vec::new();
    let pair = |stack: &mut Vec<Operand>| Some(combine(stack.pop()?, stack.pop()?)?.0);
    let merge = |stack: &mut [Operand], other: &[Operand]| {
        if stack.len() != other.len() {
            return None;
        }
        for (a, &b) in stack.iter_mut().zip(other) {
            *a = combine(*a, b)?;
        }
        Some(())
    };
    let mut joins = KeyTable::<Option<(Vec<Operand>, Vec<Operand>)>>::new();
    // Short-circuit guards save their left Boolean until the deciding arm
    // uses or drops it. Both paths must return to the same local scope.
    let mut locals = Vec::new();
    let mut falls_through = true;
    let mut callback_end = 0;
    let mut ops = exact_plan::bytecode::instructions_of(plan.code_at(b.expr)).peekable();
    while let Some(step) = ops.next() {
        let step = step.ok()?;
        if step.pc < callback_end {
            continue;
        }
        // Jumps are forward. Consume each saved frame at its destination.
        let incoming = joins
            .get_index(step.pc as u128)
            .and_then(|i| joins.by_index_mut(i).take());
        if !falls_through {
            (stack, locals) = incoming?;
            falls_through = true;
        } else if let Some((other, saved)) = incoming {
            (saved == locals).then_some(())?;
            merge(&mut stack, &other)?;
        }
        let arg = step.args[0];
        let mut detail = Plain;
        let mut operand_kind = |mut ty| {
            let mut row = plan.type_(ty);
            while row.kind == Record
                && (FILTER || matches!(step.op, Op::LoadItem | Op::LoadResource))
                && ops.peek()?.as_ref().ok()?.op == Op::Field
            {
                // A jump into a projection could supply a different record.
                let field = ops.next()?.ok()?;
                if joins.contains_key(field.pc as u128) {
                    return None;
                }
                let id = row.fields.iter().nth(field.args[0] as usize)?;
                ty = plan.field(id).ty;
                row = plan.type_(ty);
                if !FILTER {
                    break;
                }
            }
            match row.kind {
                String if constraint.is_some_and(|to| enum_fits(plan, ty, to)) => detail = Member,
                Optional if producer() => {
                    let elem = row.elem?;
                    let inner = plan.type_(elem);
                    detail = if inner.kind == List {
                        payload((List, item(plan, inner.elem?)))
                    } else {
                        item(plan, elem)
                    };
                }
                Record if producer() => detail = Typed(ty),
                List if producer() => detail = item(plan, row.elem?),
                List | Optional
                    if FILTER && expected.is_some_and(|to| container_fits(plan, ty, to)) => {}
                Record | List | Optional if Some(ty) != expected => return None,
                _ => {}
            }
            Some(row.kind)
        };
        let kind = match step.op {
            Op::Bool => Bool,
            Op::Str => {
                if constraint.is_some_and(|ty| enum_member(plan, ty, exact_plan::StrId(arg as u32)))
                {
                    detail = Member;
                }
                String
            }
            Op::Number if f64::from_bits(arg).is_finite() => Number,
            Op::LoadSlot | Op::LoadDerive => {
                let ty = checked_input(checked, arm, step.op, arg as u32, producer())?;
                operand_kind(ty)?
            }
            Op::LoadResource if producer() => operand_kind(plan.resources.get(arg as usize)?.ty)?,
            Op::LoadResource if SELECT & super::VIEWPORT_GUARD != 0 && rotation => {
                let resource = plan.resources.get(arg as usize)?;
                let row = plan.type_(resource.ty);
                if plan.str(resource.source) != "exactViewport" || row.kind != Record {
                    return None;
                }
                operand_kind(resource.ty)?
            }
            Op::LoadItem | Op::LoadBound | Op::LoadIndex if FRAMES => {
                let source =
                    guard_payload::<COMPONENTS, false>(plan, inputs, arm, arg as usize, step.op)?;
                // Each region owns its arms. Its subject always runs in the same outer frame.
                let index = plan.derives.len() + plan.slots.len() + source.arms.start as usize;
                let count = step.op == Op::LoadIndex;
                if FILTER && first(&mut checked.seen, index, true, count) {
                    scope?
                        .available::<COMPONENTS>(source.arm, source.subject)
                        .then_some(())?;
                    if count {
                        let goal = Goal::Producer(List, true);
                        child(checked, source.arm, source.subject, goal)?;
                    }
                }
                // An outer item can supply a field of the list being counted.
                let input = |arm, op, id| checked_input(checked, arm, op, id, false);
                frame_input(plan, source, step.op, input, operand_kind)?
            }
            Op::BindLocal if producer() || stack.last()?.0 == Bool => {
                locals.push(stack.pop()?);
                continue;
            }
            Op::LoadLocal => {
                stack.push(*locals.get(arg as usize)?);
                continue;
            }
            Op::Field if producer() => {
                let (Record, Typed(ty)) = stack.pop()? else {
                    return None;
                };
                let field = plan.type_(ty).fields.iter().nth(arg as usize)?;
                operand_kind(plan.field(field).ty)?
            }
            Op::DropLocal => {
                locals.pop()?;
                continue;
            }
            Op::Some if producer() => {
                detail = payload(stack.pop()?);
                Optional
            }
            Op::None if producer() => {
                detail = Empty;
                Optional
            }
            Op::Unwrap if producer() => match stack.pop()? {
                (Optional, ListOf(kind)) => {
                    detail = Scalar(kind);
                    List
                }
                (Optional, Rows(ty)) => {
                    detail = Typed(ty);
                    List
                }
                (Optional, Typed(ty)) => operand_kind(ty)?,
                (Optional, Scalar(kind)) => kind,
                _ => return None,
            },
            Op::Pop if producer() => {
                stack.pop()?;
                continue;
            }
            Op::Record if producer() => {
                let ty = TypesId(arg as u32);
                let fields = plan.type_(ty).fields;
                stack.truncate(stack.len().checked_sub(fields.len as usize)?);
                detail = Typed(ty);
                Record
            }
            Op::List if producer() => {
                let start = stack.len().checked_sub(arg as usize)?;
                detail = Empty;
                for (kind, value) in stack.drain(start..) {
                    let next = match kind {
                        Bool | String | Number => Scalar(kind),
                        Record => value,
                        _ => Plain,
                    };
                    detail = combine((List, detail), (List, next))?.1;
                }
                List
            }
            Op::Map | Op::Filter if producer() && stack.last()?.0 == List => {
                // The callback runs in a separate frame and cannot supply the outer result.
                callback_end = arg as usize;
                if step.op == Op::Map {
                    stack.last_mut()?.1 = Plain;
                }
                continue;
            }
            Op::Call if producer() => {
                let call = Stdlib::from_wire(arg as u8)?;
                let operand = producer_call(plan, &mut stack, call)?;
                stack.push(operand);
                continue;
            }
            Op::Concat if producer() && pair(&mut stack)? == String => String,
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem
                if producer() && pair(&mut stack)? == Number =>
            {
                Number
            }
            Op::List | Op::Some | Op::None => {
                let ty = expected?;
                let row = plan.type_(ty);
                let count = match (step.op, row.kind) {
                    (Op::List, List) => arg,
                    (Op::Some, Optional) => 1,
                    (Op::None, Optional) => 0,
                    _ => return None,
                };
                let item = plan.type_(row.elem?);
                if stack.len() as u64 != count
                    || plan.list_length_violation(ty, stack.len()).is_some()
                    || !matches!(item.kind, Bool | Number | String)
                    || !FILTER && !item.fields.is_empty()
                    || stack.iter().any(|&(kind, value)| {
                        kind != item.kind || !item.fields.is_empty() && value != Member
                    })
                {
                    return None;
                }
                stack.clear();
                row.kind
            }
            Op::Call if guard_calls && stack.pop()?.0 == String => {
                match super::guard_call(b, arg)? {
                    Stdlib::Trim => String,
                    Stdlib::IsEmpty => Bool,
                    _ => return None,
                }
            }
            Op::Neg if stack.last()?.0 == Number => continue,
            Op::Not if stack.last()?.0 == Bool => continue,
            Op::Eq | Op::Ne if pair(&mut stack).is_some() => Bool,
            Op::Lt | Op::Le | Op::Gt | Op::Ge if matches!(pair(&mut stack)?, Number | String) => {
                Bool
            }
            Op::JumpIfFalse | Op::JumpIfNone | Op::Jump => {
                // A short-circuit expression on the right of a comparison
                // leaves its left operand on the stack across both jumps.
                falls_through = step.op != Op::Jump;
                if step.op == Op::JumpIfFalse && stack.pop()?.0 != Bool
                    || step.op == Op::JumpIfNone && (!producer() || stack.last()?.0 != Optional)
                {
                    return None;
                }
                if stack.len() + locals.len() > super::MAX_CHOICE_DEPTH {
                    return None;
                }
                let (at, fresh) =
                    joins.get_or_insert_with(arg.into(), || Some((stack.clone(), locals.clone())));
                if !fresh {
                    let (other, saved) = joins.by_index_mut(at).as_mut()?;
                    (*saved == locals).then_some(())?;
                    merge(other, &stack)?;
                }
                continue;
            }
            Op::Return => {
                let &[(result, value)] = stack.as_slice() else {
                    return None;
                };
                if !locals.is_empty()
                    || joins.values().iter().any(Option::is_some)
                    || ops.next().is_some()
                {
                    return None;
                }
                if let Goal::Producer(kind, _) = goal {
                    return (result == kind).then_some(kind);
                }
                if let Some(ty) = expected {
                    let row = plan.type_(ty);
                    if row.kind != result {
                        return None;
                    }
                    if result == String && !row.fields.is_empty() && value != Member {
                        // A caller owes the declared enum, even if its slot has no writes.
                        if FILTER {
                            return None;
                        }
                        super::binding_closed_values_with::<SELECT>(plan, b, true, |v| {
                            v.conforms(plan, ty).then_some(())
                        })?;
                    }
                }
                return Some(result);
            }
            _ => return None,
        };
        // A list producer can transform a list before supplying an index.
        match kind {
            Bool | Number | String => {}
            _ if producer() => {}
            Record if FILTER && stack.is_empty() && expected.is_some() => {}
            List | Optional if stack.is_empty() && expected.is_some() => {}
            _ => return None,
        }
        stack.push((kind, detail));
    }
    None
}

fn container_fits(p: &Plan, source: TypesId, target: TypesId) -> bool {
    let (from, to) = (p.type_(source), p.type_(target));
    let (Some(a), Some(b)) = (from.elem, to.elem) else {
        return false;
    };
    from.kind == to.kind
        && (a == b || p.type_(a).kind == String && p.type_(b).kind == String && enum_fits(p, a, b))
        && p.list_maximum(target)
            .is_none_or(|limit| p.list_maximum(source).is_some_and(|max| max <= limit))
}

fn enum_member(p: &Plan, ty: TypesId, member: exact_plan::StrId) -> bool {
    p.type_(ty)
        .fields
        .iter()
        .any(|f| p.str(p.field(f).name) == p.str(member))
}

fn enum_fits(p: &Plan, source: TypesId, target: TypesId) -> bool {
    let from = p.type_(source).fields;
    source == target
        || p.type_(target).fields.is_empty()
        || !from.is_empty() && from.iter().all(|f| enum_member(p, target, p.field(f).name))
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
            Op::Number if f64::from_bits(i.args[0]).is_finite() => Number,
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
