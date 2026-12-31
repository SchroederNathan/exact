use super::{Plan, Scope, Version};
use exact_plan::{ArmsId, Code, Opcode};
use std::collections::{BTreeMap, BTreeSet};

#[derive(PartialEq)]
pub(super) enum ModeTest {
    Comparison(String),
    Position(Vec<exact_plan::StrId>),
}

impl ModeTest {
    pub(super) fn is_text(&self) -> bool {
        matches!(self, Self::Comparison(test) if test.starts_with("===\""))
    }
}

// A leading list of literals cannot take its items from another branch.
// For both includes and indexOf keep the first match, so a hit at a
// different position still checks the new amount of list work.
pub(super) fn mode_test(
    plan: &Plan,
    field: bool,
    before: &[u8],
    ops: &mut std::iter::Peekable<impl Iterator<Item = exact_plan::bytecode::Instruction>>,
) -> Option<ModeTest> {
    use exact_plan::{
        Opcode::{Call, List, Number, Str},
        Stdlib, StrId,
    };
    let next = ops.peek()?;
    // Reading a numeric field can check finiteness, so retain its value.
    if matches!(next.op, Str | Opcode::None) || (!field && next.op == Number) {
        return comparison_key(plan, ops.next()?, *ops.peek()?).map(ModeTest::Comparison);
    }
    if next.op != Call
        || !matches!(
            Stdlib::from_wire(next.args[0] as u8),
            Some(Stdlib::Includes | Stdlib::IndexOf)
        )
    {
        return None;
    }
    let mut items = exact_plan::bytecode::instructions(before)
        .map(Result::unwrap)
        .peekable();
    let mut words = Vec::new();
    while let Some(word) = items.next_if(|i| i.op == Str) {
        if words.len() == 4 {
            return None;
        }
        words.push(StrId(word.args[0] as u32));
    }
    let list = items.next()?;
    (list.op == List && list.args[0] as usize == words.len() && items.next().is_none())
        .then_some(ModeTest::Position(words))
}

// Equality and inequality change together. Keep the direction and boundary
// of an ordered comparison so distinct tests fall back to the input.
fn comparison_key(
    plan: &Plan,
    literal: exact_plan::bytecode::Instruction,
    next: exact_plan::bytecode::Instruction,
) -> Option<String> {
    use exact_plan::bytecode::{js_binary_operator, js_number_literal};
    use exact_plan::Stdlib;
    use Opcode::{Eq, Ge, Gt, Le, Lt, Ne, Number, Str};
    let op = next.op;
    match (literal.op, op) {
        (Opcode::None, Eq | Ne) => Some("===null".into()),
        (Str, Eq | Ne | Opcode::Call) => {
            let text = crate::resource::quote(plan.str(exact_plan::StrId(literal.args[0] as u32)));
            if op != Opcode::Call {
                return Some(format!("==={text}"));
            }
            let method = Stdlib::from_wire(next.args[0] as u8)?;
            matches!(method, Stdlib::StartsWith | Stdlib::EndsWith)
                .then(|| format!(".{}({text})", method.name()))
        }
        (Number, Eq | Ne | Lt | Le | Gt | Ge) => {
            let operator = js_binary_operator(op).unwrap_or("===");
            Some(format!("{operator}{}", js_number_literal(literal.number)?))
        }
        _ => None,
    }
}

/// Compare the leading selections separately, keeping the guard and all
/// remaining reads as inputs. A test cannot take operands across a join.
pub(super) fn row_choices(
    plan: &Plan,
    scope: &Scope,
    (owner, body): (Option<ArmsId>, Code),
    kind: Version,
    inline: bool,
    mut record: impl FnMut((String, String)),
    mut enqueue: impl FnMut(Code),
) -> Option<Code> {
    use Opcode::{Bool, Jump, JumpIfFalse, LoadDerive, LoadSlot};
    if !super::projects_rows(plan, scope, kind) {
        return None;
    }
    let arm = owner?;
    let mut ops = exact_plan::bytecode::instructions(plan.code(body))
        .map(Result::unwrap)
        .peekable();
    let mut end = u64::from(body.len);
    let mut first = ops.next()?;
    if let Some(branch) =
        ops.next_if(|i| matches!(first.op, LoadSlot | LoadDerive) && i.op == JumpIfFalse)
    {
        end = branch.args[0];
        first = ops.next()?;
    }
    let start = first.pc as u32;
    let mut consumed = None;
    while let Some(choice) = super::row_choice(plan, scope, arm, inline, first, &mut ops) {
        let next = ops.peek()?.pc;
        if next as u64 > end {
            break;
        }
        record(choice);
        consumed = Some(next as u32);
        if inline {
            break;
        }
        // A disjunction skips a literal arm before its next comparison.
        let Some(branch) = ops.next_if(|i| i.op == JumpIfFalse) else {
            break;
        };
        let jump = if ops.next_if(|i| i.op == Bool).is_some() {
            let Some(jump) = ops.next_if(|i| i.op == Jump) else {
                break;
            };
            if ops.peek()?.pc as u64 != branch.args[0] {
                break;
            }
            jump
        } else {
            branch
        };
        end = end.min(jump.args[0]);
        first = ops.next()?;
    }
    let n = consumed?;
    if start != 0 {
        enqueue(Code { len: start, ..body });
    }
    Some(Code {
        offset: body.offset + n,
        len: body.len - n,
    })
}

pub(super) fn derived_label<'a>(
    plan: &'a Plan,
    id: u32,
    kind: Version,
    ops: &mut std::iter::Peekable<impl Iterator<Item = exact_plan::bytecode::Instruction>>,
) -> Option<&'a str> {
    let derive = &plan.derives[id as usize];
    // A visit guard recognizes only the whole value of a resource's derive.
    if kind == Version::Resource
        || matches!(kind, Version::Visit { .. })
            && crate::derive::effects(plan, derive.body).resource
    {
        return None;
    }
    let text = ops.next_if(|i| i.op == Opcode::Str)?;
    let label = plan.str(exact_plan::StrId(text.args[0] as u32));
    (!label.is_empty()
        && matches!(ops.peek()?.op, Opcode::Eq | Opcode::Ne)
        && plan.type_(derive.ty).kind == exact_plan::TypeKind::String
        && crate::derive::validates(plan, id))
    .then_some(label)
}

pub(super) fn project_labels(
    plan: &Plan,
    scope: &Scope,
    kind: Version,
    labels: BTreeMap<u32, &str>,
    values: &mut BTreeSet<String>,
    choices: &mut Vec<(String, String)>,
) -> Result<(), String> {
    for (id, label) in labels {
        let value = crate::derive::call(plan, id, scope)?;
        if matches!(kind, Version::Membership(view) if view.contains(&value)) {
            values.insert(value);
        } else {
            let test = format!("{}==={value}", crate::resource::quote(label));
            choices.push((test, value));
        }
    }
    Ok(())
}
