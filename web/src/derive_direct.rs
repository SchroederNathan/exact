//! Derive bodies that cost less to run than to look up in the cache.
use super::effects;
use crate::plan::Plan;
use exact_plan::bytecode::{instructions, Instruction};
use exact_plan::{Code, Opcode, Stdlib, TypeKind};

// A present item must not read the fallback to build a cache key. A derive
// tracks its own inputs. A resource holds its value unless a read joins pages.
pub(super) fn item_or_fallback(plan: &Plan, body: Code, joined: bool) -> bool {
    let Some((_, next)) = item_fallback(plan, body) else {
        return false;
    };
    match next.op {
        Opcode::LoadResource => plan
            .pagination(exact_plan::ResourcesId(next.args[0] as u32))
            .is_none(),
        Opcode::LoadDerive => {
            let d = &plan.derives[next.args[0] as usize];
            joined
                || d.owner.is_none()
                    && crate::plan::direct(plan, d.body)
                        .is_some_and(|i| i.op == Opcode::LoadResource)
        }
        _ => false,
    }
}

pub(super) fn fallback_resource(plan: &Plan, body: Code) -> Option<(u64, u32)> {
    let (depth, mut read) = item_fallback(plan, body)?;
    if read.op == Opcode::LoadDerive {
        read = crate::plan::direct(plan, plan.derives[read.args[0] as usize].body)?;
    }
    (read.op == Opcode::LoadResource).then_some((depth, read.args[0] as u32))
}

fn item_fallback(plan: &Plan, body: Code) -> Option<(u64, Instruction)> {
    use Opcode::*;
    let mut ops = instructions(plan.code(body)).map(Result::unwrap);
    let mut take = |op| ops.next().filter(|i| i.op == op);
    let item = take(LoadItem)?;
    let missing = take(JumpIfNone)?;
    take(Unwrap)?;
    take(BindLocal)?;
    take(LoadLocal).filter(|i| i.args[0] == 0)?;
    take(DropLocal)?;
    let done = take(Jump)?;
    take(Pop).filter(|i| i.pc as u64 == missing.args[0])?;
    let read = ops.next()?;
    let end = ops.next()?;
    (end.op == Return && end.pc as u64 == done.args[0] && ops.next().is_none())
        .then_some((item.args[0], read))
}

// A short status test can read its flags directly. A combined cache input
// can also run outside the selected branch, so every flag must be global.
pub(super) fn status_test(plan: &Plan, body: Code, combined: bool) -> bool {
    use Opcode::*;
    let mut flags = 0;
    for (i, op) in instructions(plan.code(body)).enumerate() {
        if i >= 16 {
            return false;
        }
        let op = op.unwrap();
        let id = op.args[0] as usize;
        match op.op {
            PendingResource | FailedResource => {
                if combined && !plan.resources[id].each.is_empty() {
                    return false;
                }
            }
            PendingMutation | FailedMutation => {
                if combined
                    && plan.slots[plan.mutations[id].slot.0 as usize]
                        .owner
                        .is_some()
                {
                    return false;
                }
            }
            Bool | Not | JumpIfFalse | Jump | BindLocal | LoadLocal | DropLocal | Return => {
                continue
            }
            _ => return false,
        }
        flags += 1;
    }
    flags >= if combined { 2 } else { 1 }
}

// A short scalar expression can cost less than comparing its enclosing list.
// An ordering can read two long strings unless one operand is numeric. A prefix,
// suffix or equality test reads no more characters than its literal has.
pub(super) fn row_scalar(plan: &Plan, body: Code, remaining: &mut usize) -> bool {
    use Opcode::*;
    let mut numeric = false;
    let mut short_text = false;
    let mut joins = Vec::new();
    instructions(plan.code(body)).all(|i| {
        if *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        let i = i.unwrap();
        // The literal at the end of one arm says nothing about the other arm.
        short_text &= !joins.contains(&(i.pc as u64));
        let cheap = match i.op {
            LoadSlot | LoadItem | LoadIndex | Field | Bool | Number | Str | Not | BindLocal
            | LoadLocal | DropLocal | Jump | JumpIfFalse | Return => true,
            // A plain resource holds its value. Reading pages can assemble a list.
            LoadResource => {
                let id = exact_plan::ResourcesId(i.args[0] as u32);
                plan.pagination(id).is_none()
                    && plan.resource(id).each.is_empty()
                    && !effects(plan, body).instance
            }
            Neg | Add | Sub | Mul => !effects(plan, body).instance,
            // A record that holds only the literal compares like the literal.
            Record => {
                short_text && plan.type_(exact_plan::TypesId(i.args[0] as u32)).fields.len == 1
            }
            Eq | Ne => numeric || short_text,
            Lt | Gt | Le | Ge => numeric,
            Call => {
                short_text
                    && matches!(
                        Stdlib::from_wire(i.args[0] as u8),
                        Option::Some(Stdlib::StartsWith | Stdlib::EndsWith)
                    )
            }
            LoadDerive => {
                let id = i.args[0] as usize;
                let child = &plan.derives[id];
                // The switch already has a direct reader. Count the field
                // against this row's budget and leave the other arm lazy.
                let switch = i.pc == 0
                    && super::settled_root(plan, id)
                    && super::eager_input(plan, id as u32)
                    && plan.type_(child.ty).kind == TypeKind::Bool
                    && matches!(crate::plan::pair(plan, child.body), Option::Some([load, field])
                        if matches!(load.op, LoadSlot | LoadResource) && field.op == Field);
                (child.owner.is_some() || switch)
                    && (matches!(plan.type_(child.ty).kind, TypeKind::Bool | TypeKind::String)
                        || plan.type_(child.ty).kind == TypeKind::Number
                            && !effects(plan, child.body).instance)
                    && row_scalar(plan, child.body, remaining)
            }
            _ => false,
        };
        if matches!(i.op, Jump | JumpIfFalse) {
            joins.push(i.args[0]);
        }
        numeric = matches!(i.op, Number | LoadIndex);
        short_text = i.op == Record && cheap
            || i.op == Str && plan.str(exact_plan::StrId(i.args[0] as u32)).len() <= 32;
        cheap
    })
}

// Matching an optional record reads it once from its own cache. One arm is a
// field of it and the other a literal, so neither adds an input.
pub(super) fn optional_field(plan: &Plan, body: Code) -> bool {
    use Opcode::*;
    let ops: Vec<_> = instructions(plan.code(body))
        .map(|i| i.unwrap().op)
        .collect();
    // `item?.field ?? literal` wraps the field and unwraps it again.
    let through = [
        Some, DropLocal, Jump, Pop, None, JumpIfNone, Unwrap, BindLocal, LoadLocal,
    ];
    let Option::Some(rest) =
        ops.strip_prefix(&[LoadDerive, JumpIfNone, Unwrap, BindLocal, LoadLocal, Field])
    else {
        return false;
    };
    plan.facts.derive_cache.get()
        && matches!(
            rest.strip_prefix(&through).unwrap_or(rest),
            [DropLocal, Jump, Pop, Str | Number | Bool, Return]
        )
        && !effects(plan, body).instance
}

// A single source checks its own inputs. A projection or comparison
// with a bounded literal can read that source without a second cache.
pub(super) fn row_field(plan: &Plan, body: Code) -> bool {
    use Opcode::{Eq, Field, Ge, Gt, Le, LoadDerive, Lt, Ne, Number, Return, Str};
    let mut ops = instructions(plan.code(body)).map(Result::unwrap);
    if !plan.facts.derive_cache.get() {
        return false;
    }
    let Some(source) = ops.next().filter(|i| i.op == LoadDerive) else {
        return false;
    };
    let mut tail = ops.peekable();
    let field = tail.next_if(|i| i.op == Field).is_some();
    while tail.next_if(|i| i.op == Field).is_some() {}
    let mut text = false;
    if let Some(literal) = tail.next_if(|i| matches!(i.op, Str | Number | Opcode::None)) {
        text = literal.op == Str;
        if text && plan.str(exact_plan::StrId(literal.args[0] as u32)).len() > 32 {
            return false;
        }
        if !tail.next().is_some_and(|i| {
            matches!(i.op, Eq | Ne) || literal.op == Number && matches!(i.op, Lt | Le | Gt | Ge)
        }) {
            return false;
        }
    } else if !field {
        return false;
    }
    // Neither arm introduces a second read.
    if tail.next_if(|i| i.op == Opcode::JumpIfFalse).is_some() {
        let literal = |i: Instruction| matches!(i.op, Str | Opcode::Bool | Number);
        if !tail.next().is_some_and(literal)
            || !tail.next().is_some_and(|i| i.op == Opcode::Jump)
            || !tail.next().is_some_and(literal)
        {
            return false;
        }
    }
    if !tail.next().is_some_and(|i| i.op == Return) || tail.next().is_some() {
        return false;
    }
    // An eager source registers its own local slots on every read.
    let local = effects(plan, body).instance;
    if text && (!field || local) {
        return super::eager_input(plan, source.args[0] as u32);
    }
    !local
}

// Follow the false path of an initial field test. A lowered conjunction
// can pass that false value through a local to the next test.
pub(super) fn row_guard(
    plan: &Plan,
    scope: &super::Scope,
    d: &exact_plan::DerivesRow,
) -> Option<String> {
    use Opcode::{BindLocal, Bool, DropLocal, Field, JumpIfFalse, LoadItem, LoadLocal, Return};
    if plan.type_(d.ty).kind != TypeKind::Bool {
        return None;
    }
    let mut ops = instructions(plan.code(d.body)).map(Result::unwrap);
    let (item, field) = (ops.next()?, ops.next()?);
    if (item.op, field.op) != (LoadItem, Field) || effects(plan, d.body).instance {
        return None;
    }
    let mut value = ops.next()?;
    loop {
        let bound = value.op == BindLocal;
        if bound {
            let read = ops.next()?;
            if read.op != LoadLocal || read.args[0] != 0 {
                return None;
            }
            value = ops.next()?;
        }
        if value.op != JumpIfFalse {
            return None;
        }
        let target = value.args[0] as usize;
        let saved = ops.find(|i| i.pc == target)?;
        let expected = if bound { LoadLocal } else { Bool };
        if saved.op != expected || saved.args[0] != 0 {
            return None;
        }
        if bound && ops.next()?.op != DropLocal {
            return None;
        }
        value = ops.next()?;
        if value.op == Return {
            let row = scope.item(plan, item.args[0])?;
            return Some(format!("if(!{row}[{}])return false;", field.args[0]));
        }
    }
}

// A direct list gives the exact record layout for this frame. A map
// can change that layout, and an option frame has no list subject.
fn item_width(plan: &Plan, scope: &super::Scope, depth: u64) -> Option<usize> {
    let region = plan.region(scope.frame_region(depth)?);
    if region.kind != exact_plan::RegionKind::Each {
        return None;
    }
    let read = crate::plan::direct(plan, region.subject)?;
    let id = read.args[0] as usize;
    let list = match read.op {
        Opcode::LoadSlot => plan.slots[id].ty,
        Opcode::LoadDerive => plan.derives[id].ty,
        Opcode::LoadResource => plan.resources[id].ty,
        _ => return None,
    };
    let item = plan.type_(plan.type_(list).elem?);
    (item.kind == TypeKind::Record && item.fields.len > 1).then_some(item.fields.len as usize)
}

impl super::Projection {
    pub(super) fn record_width(
        &self,
        plan: &Plan,
        scope: &super::Scope,
        op: Opcode,
        operand: u64,
        offset: u32,
    ) -> Option<usize> {
        if plan.facts.development || plan.facts.test_hooks || self.row_index.is_some() {
            return None;
        }
        // A nested path, a length or a comparison can ignore part of a field.
        self.suffix
            .strip_prefix("?.[")?
            .strip_suffix(']')?
            .parse::<u32>()
            .ok()?;
        let ty = match op {
            Opcode::LoadItem => return item_width(plan, scope, operand + u64::from(offset)),
            Opcode::LoadSlot => plan.slots[operand as usize].ty,
            Opcode::LoadDerive
                if scope.component_def.is_none() && super::settled_root(plan, operand as usize) =>
            {
                plan.derives[operand as usize].ty
            }
            _ => return None,
        };
        let ty = plan.type_(ty);
        (ty.kind == TypeKind::Record && ty.fields.len > 1).then_some(ty.fields.len as usize)
    }
}
