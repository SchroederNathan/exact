use crate::display_scope::{guard_source, input_type, reads_at_use, DisplayScope};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use exact_plan::{
    bytecode::instructions, ArmsId, BindingsRow, Opcode as Op, Plan, Stdlib, TypeKind as Kind,
    TypesId,
};

#[derive(Default)]
struct Checked<'a> {
    seen: BTreeSet<(usize, usize, bool, bool)>,
    scope: Option<&'a DisplayScope<'a>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Operand {
    kind: Kind,
    payload: Option<Payload>,
    // Only a literal or a compatible type proves membership. A call such
    // as trim can produce a string outside the argument's declared set.
    member: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Payload {
    Scalar(Kind),
    Typed(TypesId),
    Empty,
}

fn item(kind: Kind, ty: Option<TypesId>) -> Option<Payload> {
    match kind {
        Kind::Bool | Kind::Number | Kind::String => Some(Payload::Scalar(kind)),
        _ => ty.map(Payload::Typed),
    }
}

// A list producer can use helpers that are not filter predicates. Match the
// argument kinds here without linking the standard library's signature strings.
fn producer_call(
    p: &Plan,
    stack: &mut Vec<Operand>,
    call: Stdlib,
) -> Option<(Kind, Option<Payload>)> {
    use Kind::{Bool, List, Number, String};
    use Payload::{Empty, Scalar, Typed};
    use Stdlib::*;
    let last = stack.pop()?;
    let mut take = |kind| stack.pop().filter(|v| v.kind == kind);
    let list = |payload| Some((List, payload));
    let kind = match (call, last.kind, last.payload) {
        (Range, Number, _) => return list(Some(Scalar(Number))),
        (Split, String, _) if take(String).is_some() => return list(Some(Scalar(String))),
        (Slice, Number, _) if take(Number).is_some() => {
            let first = stack.pop().filter(|v| matches!(v.kind, String | List))?;
            return Some((first.kind, first.payload));
        }
        (SortBy, Bool, _) => {
            let keys = take(List)?;
            if matches!(keys.payload, Some(Scalar(Bool) | Typed(_))) {
                return None;
            }
            return list(take(List)?.payload);
        }
        (Concat, List, right) => {
            let left = take(List)?.payload;
            return list(if left == Some(Empty) { right } else { left });
        }
        (Flat, List, Some(Typed(ty))) => {
            let inner = p.type_(ty);
            return list(item(p.type_(inner.elem?).kind, inner.elem))
                .filter(|_| inner.kind == List);
        }
        (Flat, List, value @ (None | Some(Empty))) => return list(value),
        (Join, String, _) if !matches!(take(List)?.payload, Some(Typed(_))) => String,
        (Sum, List, None | Some(Empty | Scalar(Number))) => Number,
        (Length, List | String, _) => Number,
        (IsEmpty, List | String, _) => Bool,
        (Trim | ToLowerCase | ToUpperCase | EscapeHtml, String, _) => String,
        (ToString, Bool | Number | String, _) => String,
        (Min | Max, Number, _) if take(Number).is_some() => Number,
        (Round | Ceil | Floor | Sin | Cos, Number, _) => Number,
        (StartsWith | EndsWith, String, _) if take(String).is_some() => Bool,
        (IndexOf | Includes, _, _) => {
            match (stack.pop()?.kind, last.kind) {
                (List, _) | (String, String) => {}
                _ => return None,
            }
            if call == Includes {
                Bool
            } else {
                Number
            }
        }
        _ => return None,
    };
    Some((kind, None))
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
    check(p, arm, b, Goal::Choice, &mut Checked::default(), 0, false) == Some(Kind::Bool)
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
    check(scope.plan, arm, b, Goal::Choice, &mut checked, 0, true) == Some(Kind::String)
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
        Some(Kind::Number | Kind::String)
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
    // Capturing a Boolean here keeps list operations linked in products without regions.
    let producer = || FILTER && FRAMES && matches!(goal, Goal::Producer(..));
    let (expected, mounted) = match goal {
        Goal::Choice => (None, FILTER),
        Goal::Input(ty, mounted) => (Some(ty), FILTER && mounted),
        Goal::Producer(_, mounted) => (None, mounted),
    };
    let scope = checked.scope;
    let child = |checked: &mut Checked<'_>, owner, expr, goal| {
        let inner = BindingsRow { expr, ..*b };
        let check = result::<COMPONENTS, SELECT, FILTER, FRAMES>;
        check(plan, owner, &inner, goal, checked, depth + 1, calls).map(|_| ())
    };
    let checked_input = |checked: &mut Checked<'_>, reader, op, id, index_only: bool| {
        let ty = input_type::<COMPONENTS>(plan, reader, op, id, rotation, mounted)?;
        let slot = op == Op::LoadSlot;
        if slot && (!mounted || plan.slots[id as usize].owner.is_none()) {
            return Some(ty);
        }
        let index = id as usize + if slot { plan.derives.len() } else { 0 };
        if !checked.seen.insert((index, depth, mounted, index_only)) {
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
        } else if let Some(expr) = super::domain::alternative_body(plan, id) {
            let row = &plan.derives[id as usize];
            check_value(row.owner, expr, mounted && reads_at_use(plan, row))?;
        } else if COMPONENTS && mounted {
            scope?.check_arguments(id, |arm, expr| check_value(arm, expr, true))?;
        } else {
            return None;
        }
        Some(ty)
    };
    let constraint = expected
        .map(|ty| plan.type_(ty).elem.unwrap_or(ty))
        .filter(|&ty| {
            FILTER && plan.type_(ty).kind == Kind::String && !plan.type_(ty).fields.is_empty()
        });
    let mut stack: Vec<Operand> = Vec::new();
    let pair = |stack: &mut Vec<Operand>| {
        let right = stack.pop()?;
        let left = stack.pop()?;
        if left.kind != right.kind {
            return None;
        }
        match left.kind {
            Kind::Bool | Kind::Number | Kind::String => {}
            Kind::List if [left.payload, right.payload].contains(&Some(Payload::Empty)) => {}
            _ if left.payload? != right.payload? => return None,
            _ => {}
        }
        Some(left.kind)
    };
    let mut joins: BTreeMap<usize, (Vec<Operand>, Vec<Operand>)> = BTreeMap::new();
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
        let incoming = joins.remove(&step.pc);
        if !falls_through {
            (stack, locals) = incoming?;
            falls_through = true;
        } else if incoming.is_some_and(|(other, saved)| other != stack || saved != locals) {
            return None;
        }
        let arg = step.args[0];
        let mut member = false;
        let mut payload = None;
        let mut operand_kind = |mut ty| {
            let mut row = plan.type_(ty);
            while row.kind == Kind::Record
                && (FILTER || matches!(step.op, Op::LoadItem | Op::LoadResource))
                && ops.peek()?.as_ref().ok()?.op == Op::Field
            {
                // A jump into a projection could supply a different record.
                let field = ops.next()?.ok()?;
                if joins.contains_key(&field.pc) {
                    return None;
                }
                let id = row.fields.iter().nth(field.args[0] as usize)?;
                ty = plan.field(id).ty;
                row = plan.type_(ty);
                if !FILTER {
                    break;
                }
            }
            member =
                row.kind == Kind::String && constraint.is_some_and(|to| enum_fits(plan, ty, to));
            match row.kind {
                Kind::Option if producer() => payload = row.elem.map(Payload::Typed),
                Kind::Record if producer() => payload = Some(Payload::Typed(ty)),
                Kind::List if producer() => payload = item(plan.type_(row.elem?).kind, row.elem),
                Kind::List | Kind::Option
                    if FILTER && expected.is_some_and(|to| container_fits(plan, ty, to)) => {}
                Kind::Record | Kind::List | Kind::Option if Some(ty) != expected => return None,
                _ => {}
            }
            Some(row.kind)
        };
        let kind = match step.op {
            Op::Bool => Kind::Bool,
            Op::Str => {
                member = constraint
                    .is_some_and(|ty| enum_member(plan, ty, exact_plan::StrId(arg as u32)));
                Kind::String
            }
            Op::Number if f64::from_bits(arg).is_finite() => Kind::Number,
            Op::LoadSlot | Op::LoadDerive => {
                let ty = checked_input(checked, arm, step.op, arg as u32, producer())?;
                operand_kind(ty)?
            }
            Op::LoadResource if producer() => operand_kind(plan.resources.get(arg as usize)?.ty)?,
            Op::LoadResource if SELECT & super::VIEWPORT_GUARD != 0 && rotation => {
                let resource = plan.resources.get(arg as usize)?;
                let row = plan.type_(resource.ty);
                if plan.str(resource.source) != "exactViewport" || row.kind != Kind::Record {
                    return None;
                }
                operand_kind(resource.ty)?
            }
            Op::LoadItem | Op::LoadBound | Op::LoadIndex if FRAMES => {
                let source = guard_source::<COMPONENTS>(plan, arm, arg, step.op)?;
                // Each region owns its arms. Its subject always runs in the same outer frame.
                let index = plan.derives.len() + plan.slots.len() + source.arms.start as usize;
                let count = step.op == Op::LoadIndex;
                if FILTER && checked.seen.insert((index, depth, true, count)) {
                    scope?
                        .available::<COMPONENTS>(source.arm, source.subject)
                        .then_some(())?;
                    if count {
                        let goal = Goal::Producer(Kind::List, true);
                        child(checked, source.arm, source.subject, goal)?;
                    }
                }
                // An outer item can supply a field of the list being counted.
                let input = |arm, op, id| checked_input(checked, arm, op, id, false);
                frame_input(plan, source, step.op, input, operand_kind)?
            }
            Op::BindLocal if producer() || stack.last()?.kind == Kind::Bool => {
                locals.push(stack.pop()?);
                continue;
            }
            Op::LoadLocal => {
                stack.push(*locals.get(arg as usize)?);
                continue;
            }
            Op::DropLocal => {
                locals.pop()?;
                continue;
            }
            Op::Unwrap if producer() && stack.last()?.kind == Kind::Option => {
                let Payload::Typed(ty) = stack.pop()?.payload? else {
                    return None;
                };
                operand_kind(ty)?
            }
            Op::Pop if producer() => {
                stack.pop()?;
                continue;
            }
            Op::Record if producer() => {
                let ty = TypesId(arg as u32);
                let fields = plan.type_(ty).fields;
                stack.truncate(stack.len().checked_sub(fields.len as usize)?);
                payload = Some(Payload::Typed(ty));
                Kind::Record
            }
            Op::List if producer() => {
                let start = stack.len().checked_sub(arg as usize)?;
                payload = Some(Payload::Empty);
                for value in &stack[start..] {
                    let ty = match value.kind {
                        Kind::Record => value.payload,
                        _ => item(value.kind, None),
                    };
                    if payload != Some(Payload::Empty) && payload != ty {
                        return None;
                    }
                    payload = ty;
                }
                stack.truncate(start);
                Kind::List
            }
            Op::Map | Op::Filter if producer() && stack.last()?.kind == Kind::List => {
                // The callback runs in a separate frame and cannot supply the outer result.
                callback_end = arg as usize;
                if step.op == Op::Map {
                    stack.last_mut()?.payload = None;
                }
                continue;
            }
            Op::Call if producer() => {
                let (kind, result) =
                    producer_call(plan, &mut stack, Stdlib::from_wire(arg as u8)?)?;
                payload = result;
                kind
            }
            Op::Concat if producer() && pair(&mut stack)? == Kind::String => Kind::String,
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem
                if producer() && pair(&mut stack)? == Kind::Number =>
            {
                Kind::Number
            }
            Op::List | Op::Some | Op::None => {
                let ty = expected?;
                let row = plan.type_(ty);
                let count = match (step.op, row.kind) {
                    (Op::List, Kind::List) => arg,
                    (Op::Some, Kind::Option) => 1,
                    (Op::None, Kind::Option) => 0,
                    _ => return None,
                };
                let item = plan.type_(row.elem?);
                if stack.len() as u64 != count
                    || plan.list_length_violation(ty, stack.len()).is_some()
                    || !matches!(item.kind, Kind::Bool | Kind::Number | Kind::String)
                    || !FILTER && !item.fields.is_empty()
                    || stack
                        .iter()
                        .any(|v| v.kind != item.kind || !item.fields.is_empty() && !v.member)
                {
                    return None;
                }
                stack.clear();
                row.kind
            }
            Op::Call if guard_calls && stack.pop()?.kind == Kind::String => {
                match super::guard_call(b, step.op, arg)? {
                    Stdlib::Trim => Kind::String,
                    Stdlib::IsEmpty => Kind::Bool,
                    _ => return None,
                }
            }
            Op::Neg if stack.last()?.kind == Kind::Number => continue,
            Op::Not if stack.last()?.kind == Kind::Bool => continue,
            Op::Eq | Op::Ne if pair(&mut stack).is_some() => Kind::Bool,
            Op::Lt | Op::Le | Op::Gt | Op::Ge
                if matches!(pair(&mut stack)?, Kind::Number | Kind::String) =>
            {
                Kind::Bool
            }
            Op::JumpIfFalse | Op::JumpIfNone | Op::Jump => {
                // A short-circuit expression on the right of a comparison
                // leaves its left operand on the stack across both jumps.
                falls_through = step.op != Op::Jump;
                if step.op == Op::JumpIfFalse && stack.pop()?.kind != Kind::Bool
                    || step.op == Op::JumpIfNone
                        && (!producer() || stack.last()?.kind != Kind::Option)
                {
                    return None;
                }
                if stack.len() + locals.len() > super::MAX_CHOICE_DEPTH
                    || joins
                        .insert(arg as usize, (stack.clone(), locals.clone()))
                        .is_some_and(|(other, saved)| other != stack || saved != locals)
                {
                    return None;
                }
                continue;
            }
            Op::Return => {
                let [value] = stack.as_slice() else {
                    return None;
                };
                if !locals.is_empty() || !joins.is_empty() || ops.next().is_some() {
                    return None;
                }
                if let Goal::Producer(kind, _) = goal {
                    return (value.kind == kind).then_some(kind);
                }
                if let Some(ty) = expected {
                    let row = plan.type_(ty);
                    if row.kind != value.kind {
                        return None;
                    }
                    if value.kind == Kind::String && !row.fields.is_empty() && !value.member {
                        // A caller owes the declared enum, even if its slot has no writes.
                        if FILTER {
                            return None;
                        }
                        super::binding_closed_values_with::<SELECT>(plan, b, true, |v| {
                            v.conforms(plan, ty).then_some(())
                        })?;
                    }
                }
                return Some(value.kind);
            }
            _ => return None,
        };
        // A list producer can transform a list before supplying an index.
        match kind {
            Kind::Bool | Kind::Number | Kind::String => {}
            _ if producer() => {}
            Kind::Record if FILTER && stack.is_empty() && expected.is_some() => {}
            Kind::List | Kind::Option if stack.is_empty() && expected.is_some() => {}
            _ => return None,
        }
        stack.push(Operand {
            kind,
            member,
            payload,
        });
    }
    None
}

fn container_fits(p: &Plan, source: TypesId, target: TypesId) -> bool {
    let (from, to) = (p.type_(source), p.type_(target));
    let (Some(a), Some(b)) = (from.elem, to.elem) else {
        return false;
    };
    from.kind == to.kind
        && (a == b
            || p.type_(a).kind == Kind::String
                && p.type_(b).kind == Kind::String
                && enum_fits(p, a, b))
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
        guard_source::<true>(p, arm, depth, op)?,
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
        return Some(Kind::Number);
    }
    let body = p.code_at(source.subject);
    for load in [Op::LoadSlot, Op::LoadDerive] {
        if let Some(id) = crate::direct(&body, load) {
            let row = p.type_(input(source.arm, load, id)?);
            return match (op, row.kind) {
                (Op::LoadItem, Kind::List) | (Op::LoadBound, Kind::Option) => project(row.elem?),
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
            Op::Bool => Kind::Bool,
            Op::Str => Kind::String,
            Op::Number if f64::from_bits(i.args[0]).is_finite() => Kind::Number,
            Op::Neg if kind == Some(Kind::Number) => continue,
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
