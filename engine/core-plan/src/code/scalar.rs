use crate::display_scope::{guard_payload, input_type, reads_at_use, DisplayScope};
use alloc::vec::Vec;
use exact_core::vm::KeyTable;
use exact_plan::{
    bytecode::instructions, ArmsId, BindingsRow, Opcode as Op, Plan, Stdlib, TypeKind as Kind,
    TypesId,
};

use Detail::{Empty, Failure, Member, Nested, Plain, Scalar, Typed};
use Kind::{Bool, List, Number, Option as Optional, Record, String};

#[derive(Default)]
struct Checked<'a> {
    seen: KeyTable<Option<Operand>>,
    nested: Vec<Operand>,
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
    Failure,
    Scalar(Kind),
    Typed(TypesId),
    Nested(usize),
}

// A callback or a match can produce nested types absent from the plan's type table.
fn payload(nested: &mut Vec<Operand>, value: Operand) -> Detail {
    match value {
        (List | Optional, _) => {
            nested.push(value);
            Nested(nested.len() - 1)
        }
        (Record, detail) => detail,
        (kind, _) => Scalar(kind),
    }
}

fn item(p: &Plan, ty: TypesId) -> Detail {
    match p.type_(ty).kind {
        kind @ (Bool | Number | String) => Scalar(kind),
        _ => Typed(ty),
    }
}

fn declared(p: &Plan, ty: TypesId) -> Operand {
    let row = p.type_(ty);
    let detail = match row.kind {
        Record => Typed(ty),
        _ => row.elem.map_or(Plain, |id| item(p, id)),
    };
    (row.kind, detail)
}

fn element(p: &Plan, nested: &[Operand], detail: Detail) -> Option<Operand> {
    Some(match detail {
        Nested(i) => nested[i],
        Failure => (Record, Failure),
        Typed(ty) => declared(p, ty),
        Scalar(kind) => (kind, Plain),
        _ => return None,
    })
}

fn combine(p: &Plan, nested: &[Operand], a: Operand, b: Operand) -> Option<Operand> {
    let (mut x, mut y) = (a, b);
    for _ in 0..super::MAX_CHOICE_DEPTH {
        if x == y {
            return Some(a);
        }
        (x.0 == y.0).then_some(())?;
        match (x.0, x.1, y.1) {
            (String, _, _) => return Some((String, Plain)),
            (Record, Failure, Typed(ty)) | (Record, Typed(ty), Failure) => {
                return p.is_failure_record(ty).then_some(a)
            }
            (List | Optional, Empty, _) => return Some(b),
            (List | Optional, _, Empty) => return Some(a),
            (List | Optional, ..) => {
                x = element(p, nested, x.1)?;
                y = element(p, nested, y.1)?;
            }
            _ => return None,
        }
    }
    None
}

// An index can count the result of a list operation. Check its arguments
// without linking the standard library's signature strings.
fn producer_call(
    p: &Plan,
    nested: &[Operand],
    stack: &mut Vec<Operand>,
    call: Stdlib,
) -> Option<Operand> {
    use Stdlib::*;
    if call == PerformanceNow {
        return Some((Number, Plain));
    }
    // Lowering appends the format locale after the authored arguments.
    if call.localized() && stack.pop()?.0 != String {
        return None;
    }
    let (kind, detail) = stack.pop()?;
    let mut take = |kind| stack.pop().filter(|v| v.0 == kind).map(|v| v.1);
    let router = || p.router.map(|id| Typed(p.slot(id).ty));
    let entry = || {
        let element = |ty, name| {
            let index = p.field_index(ty, name)?;
            let field = p.type_(ty).fields.iter().nth(index)?;
            p.type_(p.field(field).ty).elem
        };
        let tab = element(p.slot(p.router?).ty, "tabs")?;
        Some(Typed(element(tab, "stack")?))
    };
    let result = match (call, kind, detail) {
        (Stack | Top, Record, _) if detail == router()? => {
            return Some((if call == Stack { List } else { Record }, entry()?));
        }
        (Depth, Record, _) if detail == router()? => Number,
        (Back, Record, _) if detail == router()? => return Some((Record, detail)),
        (Params, String, _) if take(Record)? == router()? => return Some((List, Scalar(String))),
        (Push | Go | Replace | Reset | Open | Select, String, _) if take(Record)? == router()? => {
            return Some((Record, router()?));
        }
        (Fragment, Record, _) if detail == entry()? => String,
        (SearchParam, String, _) if take(Record)? == entry()? => String,
        (First, List, _) => return Some((Optional, detail)),
        (At, Number, _) => return Some((Optional, take(List)?)),
        (ParseNumber, String, _) => return Some((Optional, Scalar(Number))),
        (CalendarDiff, String, _) => {
            take(String)?;
            take(String)?;
            return Some((Optional, Scalar(Number)));
        }
        (Range, Number, _) => return Some((List, Scalar(Number))),
        (Split, String, _) if take(String).is_some() => return Some((List, Scalar(String))),
        (Slice, Number, _) if take(Number).is_some() => {
            return stack.pop().filter(|v| matches!(v.0, String | List))
        }
        (SortBy, Bool, _) if matches!(take(List)?, Scalar(String | Number) | Empty) => {
            return Some((List, take(List)?))
        }
        (Concat, List, right) => return combine(p, nested, (List, take(List)?), (List, right)),
        (Flat, List, Empty) => return Some((List, Empty)),
        (Flat, List, _) => return element(p, nested, detail).filter(|v| v.0 == List),
        (Join, String, _) if matches!(take(List)?, Scalar(_) | Empty) => String,
        (Sum, List, Empty | Scalar(Number)) => Number,
        (Length, List | String, _) => Number,
        (IsEmpty, List | String, _) => Bool,
        (
            Trim | ToLowerCase | ToUpperCase | EscapeHtml | EncodeURIComponent | EncodeRouteSegment,
            String,
            _,
        ) => String,
        (ToFixed | FormatDecimal, Number, _) if take(Number).is_some() => String,
        (FormatNumber, Number | String, _) => {
            take(String)?;
            take(Number)?;
            String
        }
        (FormatDate | FormatTime | FormatDay, String, _) => {
            take(Number)?;
            if call == FormatDay {
                take(Number)?;
            }
            match (call, stack.pop()?.0) {
                (_, Number) | (FormatDate, String) => String,
                _ => return None,
            }
        }
        (T, List, Empty | Scalar(String)) | (ReplaceAll, String, _) => {
            take(String)?;
            take(String)?;
            String
        }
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
    Positions(bool),
    Payload(Kind),
    Producer(TypesId, bool),
}

// Lowering tests an option just before unwrapping it. For sortBy it loads
// the same local twice and maps the second copy to one key per item.
#[derive(PartialEq)]
enum Prefix {
    Present,
    Local(u64),
    Copies,
    Keys,
    Direction,
}

pub(crate) fn boolean_choice<const COMPONENTS: bool>(
    p: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
) -> bool {
    let check = result::<COMPONENTS, 0, false, true>;
    check(p, arm, b, Goal::Choice, &mut Checked::default(), 0, false).is_some_and(|v| v.0 == Bool)
}

pub(crate) fn filter_choice<const COMPONENTS: bool, const PAYLOADS: bool>(
    scope: &DisplayScope<'_>,
    arm: Option<ArmsId>,
    b: &BindingsRow,
) -> bool {
    let check = result::<COMPONENTS, { crate::GUARD_CALLS }, true, PAYLOADS>;
    let mut checked = Checked {
        scope: Some(scope),
        ..Default::default()
    };
    check(scope.plan, arm, b, Goal::Choice, &mut checked, 0, true).is_some_and(|v| v.0 == String)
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
        Some((Number | String, _))
    )
}

// The domain walk bounds the returned values. Check the stack on every path
// to a decision, including predicates and alternatives inside derives.
fn result<const COMPONENTS: bool, const SELECT: u32, const FILTER: bool, const PAYLOADS: bool>(
    plan: &Plan,
    arm: Option<ArmsId>,
    b: &BindingsRow,
    goal: Goal,
    checked: &mut Checked<'_>,
    depth: usize,
    calls: bool,
) -> Option<Operand> {
    if depth == super::MAX_CHOICE_DEPTH {
        return None;
    }
    let rotation = crate::paint::rotates(b);
    let guard_calls = SELECT & crate::GUARD_CALLS != 0 && calls;
    let producer = FILTER
        && PAYLOADS
        && matches!(
            goal,
            Goal::Positions(_) | Goal::Payload(_) | Goal::Producer(..)
        );
    let (expected, mounted) = match goal {
        Goal::Choice | Goal::Payload(_) => (None, FILTER),
        Goal::Input(ty, mounted) => (Some(ty), FILTER && mounted),
        Goal::Positions(mounted) => (None, mounted),
        Goal::Producer(ty, mounted) => (Some(ty), mounted),
    };
    let scope = checked.scope;
    let inputs = scope.filter(|_| COMPONENTS).and_then(|s| s.inputs.as_ref());
    let child = |checked: &mut Checked<'_>, owner, expr, goal| {
        let inner = BindingsRow { expr, ..*b };
        let check = result::<COMPONENTS, SELECT, FILTER, PAYLOADS>;
        check(plan, owner, &inner, goal, checked, depth + 1, calls)
    };
    // A shorter path or a check at mount cannot stand in for an earlier read.
    let key = |index: usize, mounted: bool, mode: u128| {
        let mode = (u128::from(mounted) << 2) | mode;
        ((index as u128) << 64) | ((depth as u128) << 3) | mode
    };
    let checked_input = |checked: &mut Checked<'_>, reader, op, id, in_producer: bool| {
        let ty = input_type::<COMPONENTS>(plan, reader, op, id, rotation, mounted)?;
        let slot = op == Op::LoadSlot;
        if slot && (!mounted || plan.slots[id as usize].owner.is_none()) {
            return Some(ty);
        }
        let index = id as usize + if slot { plan.derives.len() } else { 0 };
        // Only a direct alias can pass on the request for positions alone.
        let positions = in_producer
            && matches!(goal, Goal::Positions(_))
            && crate::direct(&plan.code_at(b.expr), op).is_some();
        let mode = u128::from(in_producer) + u128::from(positions);
        if !checked
            .seen
            .get_or_insert_with(key(index, mounted, mode), || None)
            .1
        {
            return Some(ty);
        }
        let mut check_value = |owner, expr, at_mount| {
            let goal = if positions {
                Goal::Positions(at_mount)
            } else if in_producer {
                Goal::Producer(ty, at_mount)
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
    let merge = |stack: &mut [Operand], other: &[Operand], nested: &[Operand]| {
        (stack.len() == other.len()).then_some(())?;
        for (a, &b) in stack.iter_mut().zip(other) {
            *a = combine(plan, nested, *a, b)?;
        }
        Some(())
    };
    let mut joins = KeyTable::<Option<(Vec<Operand>, Vec<Operand>)>>::new();
    let mut saved_values = exact_plan::bytecode::MAX_VALUE_NODES as usize;
    // Short-circuit guards save their left Boolean until the deciding arm
    // uses or drops it. Both paths must return to the same local scope.
    let mut locals = Vec::new();
    let mut falls_through = true;
    let mut skip_to = 0;
    let mut callbacks = Vec::<(usize, Vec<Operand>, Option<Detail>, bool)>::new();
    let mut prefix = None;
    let join = |pc: u64, level: usize| (level as u128) << 64 | u128::from(pc);
    let mut ops = exact_plan::bytecode::instructions_of(plan.code_at(b.expr)).peekable();
    while let Some(step) = ops.next() {
        let step = step.ok()?;
        if step.pc < skip_to {
            continue;
        }
        // A callback and its caller can both branch to the same end offset.
        let target = loop {
            let target = joins.get_index(join(step.pc as u64, callbacks.len()));
            let incoming = target.and_then(|i| joins.by_index_mut(i).take());
            if !falls_through {
                (stack, locals) = incoming?;
                falls_through = true;
            } else if let Some((other, saved)) = incoming {
                (saved == locals).then_some(())?;
                merge(&mut stack, &other, &checked.nested)?;
            }
            if !producer || callbacks.last().is_none_or(|&(end, ..)| end != step.pc) {
                break target;
            }
            let [output] = stack[..] else { return None };
            let (_, saved, filtered, keys) = callbacks.pop()?;
            prefix = keys.then_some(Prefix::Keys);
            stack = saved;
            locals.truncate(locals.len().checked_sub(2)?);
            let item = match filtered {
                Some(input) if output.0 == Bool => input,
                Some(_) => return None,
                None => payload(&mut checked.nested, output),
            };
            stack.push((List, item));
        };
        let pair = |stack: &mut Vec<Operand>| {
            Some(combine(plan, &checked.nested, stack.pop()?, stack.pop()?)?.0)
        };
        let arg = step.args[0];
        // A jump into the sequence bypasses its proof.
        let prior = prefix.take().filter(|_| target.is_none());
        if producer {
            prefix = match step.op {
                Op::JumpIfNone => Some(Prefix::Present),
                Op::LoadLocal if prior == Some(Prefix::Local(arg)) => Some(Prefix::Copies),
                Op::LoadLocal => Some(Prefix::Local(arg)),
                Op::Bool if prior == Some(Prefix::Keys) => Some(Prefix::Direction),
                _ => None,
            };
        }
        let mut detail = Plain;
        let mut operand_kind = |ty| {
            let row = plan.type_(ty);
            match row.kind {
                String if constraint.is_some_and(|to| enum_fits(plan, ty, to)) => detail = Member,
                Optional | List if producer => detail = item(plan, row.elem?),
                Record
                    if producer
                        || (FILTER || matches!(step.op, Op::LoadItem | Op::LoadResource))
                            && ops.peek()?.as_ref().ok()?.op == Op::Field =>
                {
                    detail = Typed(ty)
                }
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
            Op::Number if step.number.is_finite() => Number,
            Op::LoadSlot | Op::LoadDerive => {
                let ty = checked_input(checked, arm, step.op, arg as u32, producer)?;
                operand_kind(ty)?
            }
            Op::LoadResource if producer => operand_kind(plan.resources.get(arg as usize)?.ty)?,
            Op::PendingResource
            | Op::CurrentResource
            | Op::FailedResource
            | Op::HasMoreResource
            | Op::CappedResource
            | Op::PendingMoreResource
            | Op::FailedMoreResource
            | Op::PendingMutation
            | Op::FailedMutation
                if producer =>
            {
                Bool
            }
            Op::FailureResource | Op::FailureMutation | Op::FailureMoreResource if producer => {
                // Inlined matches need no record in the plan's type table.
                detail = Failure;
                Optional
            }
            Op::LoadResource if SELECT & super::VIEWPORT_GUARD != 0 && rotation => {
                let resource = plan.resources.get(arg as usize)?;
                let row = plan.type_(resource.ty);
                if plan.str(resource.source) != "exactViewport" || row.kind != Record {
                    return None;
                }
                operand_kind(resource.ty)?
            }
            Op::LoadItem | Op::LoadBound | Op::LoadIndex if PAYLOADS => {
                let source =
                    guard_payload::<COMPONENTS, false>(plan, inputs, arm, arg as usize, step.op)?;
                // Each region owns its arms. Its subject always runs in the same outer frame.
                let index = plan.derives.len() + plan.slots.len() + source.arms.start as usize;
                let count = step.op == Op::LoadIndex;
                if FILTER {
                    let read_item = producer && !count;
                    let mode = u128::from(count) | (u128::from(read_item) << 1);
                    let (at, fresh) = checked
                        .seen
                        .get_or_insert_with(key(index, true, mode), || None);
                    if fresh {
                        scope?
                            .available::<COMPONENTS>(source.arm, source.subject)
                            .then_some(())?;
                        let check = |checked: &mut Checked<'_>, goal| {
                            child(checked, source.arm, source.subject, goal)
                        };
                        if count {
                            check(checked, Goal::Positions(true))?;
                        } else if read_item {
                            let kind = if step.op == Op::LoadBound {
                                Optional
                            } else {
                                List
                            };
                            let value = check(checked, Goal::Payload(kind))?;
                            *checked.seen.by_index_mut(at) = Some(value);
                        }
                    }
                    if read_item {
                        stack.push((*checked.seen.by_index(at))?);
                        continue;
                    }
                }
                let input = |arm, op, id| checked_input(checked, arm, op, id, false);
                frame_input(plan, source, step.op, input, operand_kind)?
            }
            Op::BindLocal if producer || stack.last()?.0 == Bool => {
                locals.push(stack.pop()?);
                continue;
            }
            Op::LoadLocal => {
                stack.push(*locals.get(arg as usize)?);
                continue;
            }
            // A producer merges only records with the same declared type.
            Op::Field if producer || target.is_none() => match stack.pop()? {
                (Record, Typed(ty)) => {
                    let field = plan.type_(ty).fields.iter().nth(arg as usize)?;
                    operand_kind(plan.field(field).ty)?
                }
                (Record, Failure) if (arg as usize) < Plan::FAILURE_FIELDS.len() => String,
                _ => return None,
            },
            Op::DropLocal => {
                locals.pop()?;
                continue;
            }
            Op::Some if producer => {
                detail = payload(&mut checked.nested, stack.pop()?);
                Optional
            }
            Op::None if producer => {
                detail = Empty;
                Optional
            }
            Op::Unwrap if producer && prior == Some(Prefix::Present) => {
                let inner = stack.pop()?.1;
                stack.push(element(plan, &checked.nested, inner)?);
                continue;
            }
            Op::Pop if producer => {
                stack.pop()?;
                continue;
            }
            Op::Record if producer => {
                let ty = TypesId(arg as u32);
                let record = plan.type_(ty);
                (record.kind == Record).then_some(())?;
                let start = stack.len().checked_sub(record.fields.len as usize)?;
                for (value, field) in stack.drain(start..).zip(record.fields.iter()) {
                    let expected = declared(plan, plan.field(field).ty);
                    combine(plan, &checked.nested, value, expected)?;
                }
                detail = Typed(ty);
                Record
            }
            Op::List if producer => {
                let start = stack.len().checked_sub(arg as usize)?;
                detail = Empty;
                for value in stack.drain(start..) {
                    let next = payload(&mut checked.nested, value);
                    detail = combine(plan, &checked.nested, (List, detail), (List, next))?.1;
                }
                List
            }
            Op::Map | Op::Filter if producer && stack.last()?.0 == List => {
                let end = arg as usize;
                let keys = step.op == Op::Map && prior == Some(Prefix::Copies);
                if stack.last()?.1 == Empty {
                    skip_to = end;
                    prefix = keys.then_some(Prefix::Keys);
                } else {
                    let input = stack.pop()?.1;
                    locals.extend([element(plan, &checked.nested, input)?, (Number, Plain)]);
                    let filtered = (step.op == Op::Filter).then_some(input);
                    callbacks.push((end, core::mem::take(&mut stack), filtered, keys));
                }
                continue;
            }
            Op::Call if producer => {
                let call = Stdlib::from_wire(arg as u8)?;
                if call == Stdlib::SortBy && prior != Some(Prefix::Direction) {
                    return None;
                }
                let operand = producer_call(plan, &checked.nested, &mut stack, call)?;
                stack.push(operand);
                continue;
            }
            Op::Concat if producer && pair(&mut stack)? == String => String,
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem
                if producer && pair(&mut stack)? == Number =>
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
                match super::guard_call(b, step.op, arg)? {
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
                // List literals leave earlier items on the stack. Bound the
                // total work of saving branches independently of guard depth.
                falls_through = step.op != Op::Jump;
                if step.op == Op::JumpIfFalse && stack.pop()?.0 != Bool
                    || step.op == Op::JumpIfNone && (!producer || stack.last()?.0 != Optional)
                    || !producer && stack.len() + locals.len() > super::MAX_CHOICE_DEPTH
                {
                    return None;
                }
                if producer {
                    saved_values = saved_values.checked_sub(stack.len() + locals.len())?;
                }
                let save = || Some((stack.clone(), locals.clone()));
                let (at, fresh) = joins.get_or_insert_with(join(arg, callbacks.len()), save);
                if !fresh {
                    let (other, saved) = joins.by_index_mut(at).as_mut()?;
                    (*saved == locals).then_some(())?;
                    merge(other, &stack, &checked.nested)?;
                }
                continue;
            }
            Op::Return => {
                let (result, value) = stack.pop()?;
                if !stack.is_empty()
                    || !locals.is_empty()
                    || !callbacks.is_empty()
                    || joins.values().iter().any(Option::is_some)
                    || ops.next().is_some()
                {
                    return None;
                }
                let ty = match goal {
                    Goal::Choice => return Some((result, value)),
                    Goal::Payload(kind) => {
                        (result == kind).then_some(())?;
                        return element(plan, &checked.nested, value);
                    }
                    Goal::Positions(_) => return (result == List).then_some((List, value)),
                    Goal::Producer(ty, _) => {
                        combine(plan, &checked.nested, (result, value), declared(plan, ty))?;
                        return Some((result, value));
                    }
                    Goal::Input(ty, _) => ty,
                };
                let row = plan.type_(ty);
                (row.kind == result).then_some(())?;
                if result == String && !row.fields.is_empty() && value != Member {
                    // A caller owes the declared enum, even if its slot has no writes.
                    (!FILTER).then_some(())?;
                    super::binding_closed_values_with::<SELECT>(plan, b, true, |v| {
                        v.conforms(plan, ty).then_some(())
                    })?;
                }
                return Some((result, value));
            }
            _ => return None,
        };
        // A list producer can transform a list before supplying an index.
        match kind {
            Bool | Number | String => {}
            _ if producer => {}
            Record if matches!(detail, Typed(_)) => {}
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
