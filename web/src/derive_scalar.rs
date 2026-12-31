use super::*;

// A short comparison against a literal costs less than keeping the slot
// in every row's scope. An empty list tests length without visiting elements.
pub(super) fn state_test(plan: &Plan, body: Code) -> bool {
    use Opcode::*;
    let mut ops = instructions(plan.code(body)).map(Result::unwrap);
    if !ops
        .next()
        .is_some_and(|i| i.op == LoadSlot && plan.slots[i.args[0] as usize].owner.is_none())
    {
        return false;
    }
    ops.enumerate().all(|(at, i)| {
        at < 8
            && match i.op {
                Field | Bool | Number | Record | None | Eq | Ne | Not | Return => true,
                Str => plan.str(exact_plan::StrId(i.args[0] as u32)).len() <= 32,
                List => i.args[0] == 0,
                _ => false,
            }
    })
}

// An aggregate like pending(add) || pending(remove) can stay true while
// either request settles. Even a conditional reader can test the aggregate
// directly when it does no list work, owns no state and cannot refuse.
pub(crate) fn pending_group(plan: &Plan, id: u32) -> bool {
    fn flags(plan: &Plan, id: u32, left: &mut usize, reads: &mut usize) -> bool {
        use Opcode::*;
        let d = &plan.derives[id as usize];
        settled_root(plan, id as usize)
            && plan.type_(d.ty).kind == TypeKind::Bool
            && instructions(plan.code(d.body))
                .map(Result::unwrap)
                .all(|op| {
                    if *left == 0 {
                        return false;
                    }
                    *left -= 1;
                    match op.op {
                        PendingMutation => {
                            *reads += 1;
                            let slot = plan.mutations[op.args[0] as usize].slot;
                            plan.slots[slot.0 as usize].owner.is_none()
                        }
                        LoadDerive => flags(plan, op.args[0] as u32, left, reads),
                        BindLocal | LoadLocal | DropLocal | Bool | Not | Jump | JumpIfFalse
                        | Return => true,
                        _ => false,
                    }
                })
    }
    if plan.facts.development
        || plan.facts.test_hooks
        || plan.mutations.len() + plan.resources.len() < 2
    {
        return false;
    }
    *checks(plan, id).pending_group.get_or_init(|| {
        let d = &plan.derives[id as usize];
        if settled_root(plan, id as usize)
            && plan.type_(d.ty).kind == TypeKind::Bool
            && status_test(plan, d.body, true)
        {
            return true;
        }
        let mut reads = 0;
        // Count each occurrence, including repeated references to a shared child.
        flags(plan, id, &mut 128, &mut reads) && reads >= 2
    })
}

/// A read of the first item or of a literal position. A negative position counts from the end.
pub(crate) fn fixed_lookup(read: &[u8]) -> Option<String> {
    fixed_position(&mut instructions(read).map(Result::unwrap).peekable())
}

pub(super) fn fixed_position(
    ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>,
) -> Option<String> {
    let calls = |i: &Instruction, f: Stdlib| i.op == Opcode::Call && i.args[0] == f as u64;
    if ops.next_if(|i| calls(i, Stdlib::First)).is_some() {
        return Some("?.[0]".into());
    }
    let mut n = ops.next_if(|i| i.op == Opcode::Number)?.number;
    // A release can already have folded the negation into the number.
    if ops.next_if(|i| i.op == Opcode::Neg).is_some() {
        n = -n;
    }
    ops.next_if(|i| calls(i, Stdlib::At))?;
    Some(if n == f64::from(n as u32) {
        format!("?.[{}]", n as u32)
    } else {
        format!("?.at({})", exact_plan::bytecode::js_number(n))
    })
}

pub(super) fn record_inputs(
    inputs: &mut BTreeSet<String>,
    records: BTreeMap<String, (usize, BTreeSet<&str>)>,
) {
    // A complete set of direct fields has the record's structural equality.
    // Four projections pay for one call that selects just those fields.
    for (value, (width, fields)) in records {
        if inputs.contains(&value) {
            continue;
        }
        if fields.len() == width {
            inputs.insert(value);
        } else if fields.len() >= 4 && value.ends_with("('')") {
            let paths = fields.into_iter().collect::<Vec<_>>().join(",r");
            inputs.insert(format!("(r=>[r{paths}])({value})"));
        } else {
            inputs.extend(fields.into_iter().map(|path| format!("{value}{path}")));
        }
    }
}

// Two different paths through an alias keep one input for the record.
pub(super) fn forwarded_field<'a>(
    plan: &'a Plan,
    id: u32,
    projection: &Projection,
    fields: &mut BTreeMap<&'a str, String>,
) -> bool {
    if !projection.suffix.starts_with("?.[") || projection.row_index.is_some() {
        return false;
    }
    let source = checks(plan, id)
        .forwarded
        .get_or_init(|| forwarded_resource(plan, id));
    let Some(source) = source else {
        return false;
    };
    let path = format!("{source}{}", projection.suffix);
    let field = fields.entry(source).or_insert_with(|| path.clone());
    if *field != path {
        field.clone_from(source);
    }
    true
}

// Keep the field path through a resource alias. A literal choice can
// discard its other arm without evaluating either side of the derive.
fn forwarded_resource(plan: &Plan, id: u32) -> Option<String> {
    let d = &plan.derives[id as usize];
    if plan.type_(d.ty).kind != TypeKind::Record || finite_writes::needs_derive_check(plan, id) {
        return None;
    }
    let body = d.body;
    let code = plan.code(body);
    let mut ops = instructions(code).map(Result::unwrap);
    let mut load = ops.next()?;
    if load.op == Opcode::Bool {
        let branch = ops.next()?;
        if branch.op != Opcode::JumpIfFalse {
            return None;
        }
        load = if load.args[0] != 0 {
            ops.next()?
        } else {
            ops.find(|op| op.pc == branch.args[0] as usize)?
        };
    }
    let id = load.args[0] as u32;
    if load.op != Opcode::LoadResource || plan.pagination(exact_plan::ResourcesId(id)).is_some() {
        return None;
    }
    let mut value = resource_input(plan, id);
    for op in ops {
        if op.op != Opcode::Field {
            return exact_plan::bytecode::returns_value(code, op.pc)?.then_some(value);
        }
        value.push_str(&format!("?.[{}]", op.args[0]));
    }
    None
}

// A row index can turn a read of global state into a row-dependent input.
// Share only plain slot names, after projection and removal of covered fields.
pub(super) fn group_slots(plan: &Plan, id: u32, deps: &mut Vec<String>) {
    const WIDTH: usize = 32;
    let d = &plan.derives[id as usize];
    if deps.len() < WIDTH
        || !plan.facts.release_single_session
        || plan.facts.tx_split
        || plan.facts.development
        || plan.facts.test_hooks
        || !plan.repeated(d.owner)
        || effects(plan, d.body).instance
    {
        return;
    }
    let slot = |s: &str| {
        s.strip_prefix('s')
            .is_some_and(|n| n.parse::<u32>().is_ok())
    };
    let reads: Vec<_> = deps
        .iter()
        .filter(|s| slot(s))
        .map(String::as_str)
        .collect();
    if reads.len() >= WIDTH {
        crate::expr::Helper::SlotGroup.require(plan);
        let group = format!("$readSlots({id},()=>[{}])", reads.join(","));
        deps.retain(|s| !slot(s));
        deps.push(group);
    }
}
