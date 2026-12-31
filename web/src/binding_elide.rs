//! Proven O(1) scalar-leaf value-binding `kept()` elision.
//!
//! Structural rows rely on `kept()` for `node._row === row` object identity in `patch()`, so
//! structural rows keep exact-equality domination only. Scalar value bindings (text, attribute,
//! and style strings) never carry row identity; eliding `kept()` on proven O(1) scalar leaves
//! eliminates thousands of `bindingCache` / `cacheRefs` / `scopeRetire` entries on dynamic lists
//! while keeping unbounded reads and non-scalar (recursive list/record) equality
//! cached under `P1`.
use crate::{expr::Scope, plan::Plan};
use exact_plan::{bytecode::Instruction, Code, Opcode, Stdlib, TypeKind};

/// Maximum bytecode instruction count for a proven O(1) scalar leaf binding.
const MAX_LEAF_OPS: usize = 32;

// A nested label can read its item through several local declarations.
// Crossing a bound arm changes what depth zero means in the next body.
fn item_label(plan: &Plan, site: exact_plan::NodesId, scope: &Scope, deps: &[String]) -> bool {
    use exact_kernel_style::{NodeType, PropId};
    let node = plan.node(site);
    if node.node_type != NodeType::Text as u8
        || !scope.flat
        || scope.root_text
        || !scope.uses_route_frames(plan)
        || scope.shift() != 0
        // Only an outer loop supplies another row whose edits can be skipped.
        || (0..2).any(|depth| {
            scope
                .frame_region(depth)
                .is_none_or(|id| plan.region(id).kind != exact_plan::RegionKind::Each)
        })
        || plan.facts.test_hooks
        || node.handlers.len != 0
        || crate::plan::first_prop(plan, &node, PropId::NavigationKey).is_some()
        || !matches!(plan.sole_children(Some(site), node.arm), Some(([], [])))
    {
        return false;
    }
    let mut item = false;
    let codes = crate::bindings::node_inputs(plan, site).collect();
    let other = plan.any_instruction(codes, |op| match op.op {
        Opcode::LoadItem => {
            item = true;
            op.args[0] != 0
        }
        Opcode::LoadIndex | Opcode::LoadBound => true,
        Opcode::LoadDerive => {
            let owner = plan.derives[op.args[0] as usize].owner;
            owner.is_some()
                && !scope
                    .owner_offset(plan, owner)
                    .is_ok_and(|depth| scope.frame_offset(plan, depth.into()) == 0)
        }
        // A guarded or paged resource does not give us its whole value here.
        Opcode::LoadResource => !deps.contains(&format!("resources[{}].value", op.args[0])),
        op => crate::active::reads_request_state(op),
    });
    item && !other
}

pub(crate) enum RowPlan {
    Shared(std::rc::Rc<str>),
    Label(String),
    Local(String, Vec<usize>),
}

/// True when a dynamic scalar value binding in `bindings::wrap` should omit `kept()` wrapping.
pub(crate) fn elide_value_binding(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    development: bool,
) -> Result<bool, String> {
    if development {
        return Ok(false);
    }
    let cached =
        scope.flat && plan.facts.derive_cache.get() && !scope.alternatives && scope.visit.is_none();
    if let Some(enclosing) = scope.enclosing_kept.as_deref() {
        // The row owns the element and the local derive supplies its string.
        if let Some(op) =
            crate::plan::direct(plan, code).filter(|op| cached && op.op == Opcode::LoadDerive)
        {
            let derive = &plan.derives[op.args[0] as usize];
            if derive.owner.is_some() && plan.type_(derive.ty).kind == TypeKind::String {
                return Ok(true);
            }
        }
        // A row can compare the entire viewport while this binding reads only its width.
        let norm = if crate::resource::sources::platforms(plan)
            && crate::derive::effects(plan, code).resource
        {
            crate::derive::binding_inputs(plan, code, scope, false)?.values
        } else {
            crate::bindings::inputs(plan, vec![code], scope)?
        };
        let key = crate::shapes::inputs(plan, scope, norm);
        if key == enclosing {
            return Ok(true);
        }
    }
    Ok(scalar_leaf(plan, code, cached).is_some())
}

/// Prove a scalar leaf without relying on a cached condition or row predicate.
pub(crate) fn is_proven_o1_scalar_leaf(plan: &Plan, code: Code) -> bool {
    scalar_leaf(plan, code, false).is_some()
}

/// Neither literal adds an input beyond the condition.
pub(crate) fn literal_choice(ops: &[Instruction]) -> bool {
    cached_choice(ops, literal)
}

fn literal(op: Opcode) -> bool {
    use Opcode as Op;
    matches!(op, Op::Bool | Op::Number | Op::Str | Op::None)
}

/// A choice by a derived condition whose two answers use only the operations of `answer`.
fn cached_choice(ops: &[Instruction], answer: fn(Opcode) -> bool) -> bool {
    use Opcode as Op;
    let [guard, body @ .., end] = ops else {
        return false;
    };
    if guard.op != Op::LoadDerive || end.op != Op::Return {
        return false;
    }
    // An inlined function can bind its argument to a local.
    let choice = match body {
        [bind, read, inner @ .., drop]
            if bind.op == Op::BindLocal
                && read.op == Op::LoadLocal
                && read.args[0] == 0
                && drop.op == Op::DropLocal =>
        {
            inner
        }
        _ => body,
    };
    matches!(choice, [branch, answers @ ..]
        if branch.op == Op::JumpIfFalse && answers.iter().all(|i| i.op == Op::Jump || answer(i.op)))
}

fn scalar_leaf(plan: &Plan, code: Code, mut allow_derive: bool) -> Option<()> {
    let ops = crate::plan::decode(plan, code).ok()?;
    (1..=MAX_LEAF_OPS).contains(&ops.len()).then_some(())?;
    // The row frame already holds a field that an answer reads.
    let answer = |op| literal(op) || matches!(op, Opcode::LoadItem | Opcode::Field);
    if allow_derive && cached_choice(&ops, answer) {
        return Some(());
    }
    let scalar = |ty| {
        matches!(
            plan.type_(ty).kind,
            TypeKind::Number | TypeKind::Bool | TypeKind::String
        )
    };
    if allow_derive && ops[0].op == Opcode::LoadDerive {
        use Opcode as Op;
        let (end, body) = ops[1..].split_last()?;
        // A potentially refusing read leaves its transitive inputs in the
        // binding key. The derive already checks them at this same read.
        if body.is_empty() && end.op == Op::Return && !plan.facts.test_hooks {
            let id = ops[0].args[0] as u32;
            let derive = &plan.derives[id as usize];
            if matches!(
                plan.type_(derive.ty).kind,
                TypeKind::String | TypeKind::Bool
            ) && !crate::expr::capture_thunk(plan, derive)
                && crate::derive::read_may_refuse(plan, id)
            {
                return Some(());
            }
        }
        // A label can read a scalar field from the row's cached item.
        // A computed record may do work of its own, so keep its label cache.
        if body.first().is_some_and(|field| field.op == Op::Field) {
            let record = plan.derives.get(ops[0].args[0] as usize)?;
            let ty = plan.field_type(record.ty, body[0].args[0] as usize)?;
            let text = matches!(&body[1..], [cast]
                if cast.op == Op::Call && cast.args[0] == Stdlib::ToString as u64);
            (record.owner.is_some()
                && scalar(ty)
                && end.op == Op::Return
                && (body.len() == 1 || text))
                .then_some(())?;
            let source = crate::plan::decode(plan, record.body).ok()?;
            return matches!(&source[..], [item, path @ .., ret]
                if item.op == Op::LoadItem && ret.op == Op::Return
                    && path.iter().all(|op| op.op == Op::Field))
            .then_some(());
        }
        // Formatting a cached boolean depends only on that flag.
        if matches!(body, [call] if call.op == Op::Call
            && call.args[0] == Stdlib::ToString as u64 && end.op == Op::Return
            && plan.type_(plan.derives[ops[0].args[0] as usize].ty).kind == TypeKind::Bool)
        {
            return Some(());
        }
    }
    let predicates = allow_derive && !plan.facts.test_hooks && crate::routes::joined(plan);
    let mut remaining = MAX_LEAF_OPS - ops.len();

    // Abstract stack tracks whether each value is statically proven to be a primitive scalar
    // (number, bool, string, none, unit). `Eq`/`Ne` require at least one proven scalar operand
    // so composite list/record equality (which lowers to recursive `equal()`) stays cached.
    let mut stack: Vec<bool> = Vec::with_capacity(8);
    let mut locals: Vec<bool> = Vec::new();
    // Pending conditional branches: (saved_locals, saved_stack) for matching `Jump` / join.
    let mut branches: Vec<(Vec<bool>, Vec<bool>)> = Vec::new();
    // A join combines the result of the first branch with the top of the second.
    let mut joins: Vec<(usize, bool)> = Vec::new();

    for ins in &ops {
        while joins.last().is_some_and(|&(end, _)| end <= ins.pc) {
            let (_, yes) = joins.pop()?;
            let no = stack.last_mut()?;
            *no &= yes;
        }
        let id = ins.args[0] as usize;
        match ins.op {
            Opcode::Number
            | Opcode::Bool
            | Opcode::Str
            | Opcode::None
            | Opcode::Unit
            | Opcode::LoadIndex => stack.push(true),
            Opcode::LoadSlot => stack.push(scalar(plan.slots.get(id)?.ty)),
            // Count a predicate's body at each use, including repeated reads.
            Opcode::LoadDerive
                if predicates && crate::derive::row_predicate(plan, id, &mut remaining) =>
            {
                stack.push(true);
            }
            // A computed binding already reads an eager derive to check its key.
            // Conditional keys can omit that read and repeated uses can share it.
            // A row caches its own derives, but a captured argument runs inline.
            Opcode::LoadDerive if allow_derive && ops.len() > 2 => {
                let derive = plan.derives.get(id)?;
                if !scalar(derive.ty)
                    || !crate::derive::effects(plan, derive.body).nonliteral
                    || ops.iter().any(|i| {
                        matches!(
                            i.op,
                            Opcode::JumpIfFalse | Opcode::JumpIfNone | Opcode::CountScalars
                        )
                    })
                    || crate::expr::capture_thunk(plan, derive)
                    || derive.owner.is_none() && !crate::derive::eager_input(plan, id as u32)
                {
                    return None;
                }
                allow_derive = false;
                stack.push(true);
            }
            Opcode::LoadItem | Opcode::LoadParam | Opcode::LoadBound => stack.push(false),
            // A record field or an optional payload can be composite.
            Opcode::Field | Opcode::Some | Opcode::Unwrap => *stack.last_mut()? = false,
            Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                (id > ins.pc).then_some(())?;
                if ins.op == Opcode::JumpIfFalse {
                    stack.pop()?;
                } else {
                    stack.last()?;
                }
                branches.push((locals.clone(), stack.clone()));
            }
            Opcode::Jump => {
                let (saved_locals, saved_stack) = branches.pop()?;
                let yes = stack.pop()?;
                (id > ins.pc && stack.len() == saved_stack.len()).then_some(())?;
                locals = saved_locals;
                stack = saved_stack;
                joins.push((id, yes));
            }
            Opcode::Pop => {
                stack.pop()?;
            }
            Opcode::BindLocal => locals.push(stack.pop()?),
            Opcode::LoadLocal => stack.push(*locals.get(id)?),
            Opcode::DropLocal => {
                locals.pop()?;
            }
            Opcode::Return if branches.is_empty() && joins.is_empty() => {}
            op => {
                let arity = if op == Opcode::Call {
                    let function = Stdlib::from_wire(id as u8)?;
                    match function {
                        f if crate::expr::scalar_math(f) => f.arity(),
                        Stdlib::ToString
                        | Stdlib::Length
                        | Stdlib::IsEmpty
                        | Stdlib::ToFixed
                        | Stdlib::FormatDecimal => function.arity(),
                        _ => return None,
                    }
                } else if op == Opcode::CallFn {
                    // Validation restricts the body to numeric operations on arguments.
                    // Count its work at every call, even when several calls share it.
                    let row = plan.functions.get(id)?;
                    for step in exact_plan::bytecode::instructions_of(plan.code_at(row.body)) {
                        step.ok()?;
                        remaining = remaining.checked_sub(1)?;
                    }
                    usize::from(row.arity)
                } else {
                    crate::expr::primitive_arity(op)?
                };
                let base = stack.len().checked_sub(arity)?;
                if matches!(op, Opcode::Eq | Opcode::Ne) && !stack[base..].contains(&true) {
                    return None;
                }
                stack.truncate(base);
                stack.push(true);
            }
        }
    }
    (branches.is_empty() && joins.is_empty()).then_some(())
}

/// A list of scalar text has no per-item state to retire. The containing
/// row owns its one cached expansion. Platform observations also need to
/// skip unchanged subtrees outside the list.
pub(crate) fn passive_lists(plan: &Plan) -> bool {
    use exact_core_regions::template::delivered;
    use exact_kernel_style::NodeType;
    use exact_plan::RegionKind;
    if !plan.facts.release_single_session
        || plan.facts.derive_cache.get()
        || plan.mutations.is_empty()
        || plan.router.is_some()
    {
        return false;
    }
    *plan.facts.passive_lists.get_or_init(|| {
        if !plan.component_uses.is_empty()
            || !plan.resource_pages.is_empty()
            || crate::resource::sources::platforms(plan)
            || crate::bindings::row_controls_or_local_state(plan)
            || crate::mode::retained(plan)
        {
            return false;
        }
        let mut lists = plan
            .regions
            .iter()
            .filter(|r| r.kind == RegionKind::Each)
            .peekable();
        lists.peek().is_some()
            && lists.all(|r| {
                let Some(id) = r.parent else { return false };
                let container = plan.node(id);
                if r.arm.is_some()
                    || container.arm.is_some()
                    || container.node_type != NodeType::View as u8
                    || plan.nodes_at(Some(id), None).next().is_some()
                    || plan.regions_at(Some(id), None).count() != 1
                    || delivered::resource(plan.code(r.subject)).is_none()
                    || !delivered::own(plan.code(r.key))
                {
                    return false;
                }
                scalar_text_arm(plan, r.arms.iter().next())
            })
    })
}

fn scalar_text_arm(plan: &Plan, arm: Option<exact_plan::ArmsId>) -> bool {
    use exact_core_regions::template::delivered;
    let ([index], []) = plan.children(None, arm) else {
        return false;
    };
    let child = exact_plan::NodesId(*index as u32);
    let row = plan.node(child);
    row.node_type == exact_kernel_style::NodeType::Text as u8
        && row.handlers.len == 0
        && matches!(plan.children(Some(child), arm), ([], []))
        && row.bindings.iter().all(|b| {
            let code = plan.binding(b).expr;
            delivered::own(plan.code(code)) && is_proven_o1_scalar_leaf(plan, code)
        })
}

// The outer item already owns the entire expansion. Keep the qualified DOM
// key on every child, but no separate cache for text computed from that child.
fn nested_text(plan: &Plan, site: exact_plan::NodesId) -> bool {
    use exact_core_regions::template::delivered;
    use exact_plan::RegionKind;
    let row = plan.node(site);
    let Some(arm) = row.arm else { return false };
    let list = plan.region(plan.arm(arm).region);
    let (Some(outer), Some(parent)) = (list.arm, list.parent) else {
        return false;
    };
    list.kind == RegionKind::Each
        && plan.region(plan.arm(outer).region).kind == RegionKind::Each
        && row.parent.is_none()
        && plan.node(parent).arm == Some(outer)
        && plan.node(parent).node_type == exact_kernel_style::NodeType::View as u8
        && matches!(plan.children(Some(parent), Some(outer)), ([], [_]))
        && !plan.facts.tx_split
        && plan.component_uses.is_empty()
        && plan.slots.iter().all(|s| s.owner.is_none())
        && plan.derives.iter().all(|d| d.owner.is_none())
        && !crate::mode::retained(plan)
        && !crate::list_window::enabled(plan)
        && delivered::own(plan.code(list.subject))
        && delivered::own(plan.code(list.key))
        && scalar_text_arm(plan, Some(arm))
}

/// Follow the scalar state that this instance of `arm` has initialized, in place of the version
/// that all its instances share.
pub(crate) fn compare_own_state(
    plan: &Plan,
    arm: exact_plan::ArmsId,
    scope: &Scope,
    deps: &mut [String],
) {
    for &(index, slot) in plan.local_slots(arm) {
        let kind = plan.type_(plan.slots[slot as usize].ty).kind;
        if !matches!(kind, TypeKind::Number | TypeKind::Bool | TypeKind::String) {
            continue;
        }
        let version = crate::bindings::instance_version(index);
        if let Some(input) = deps.iter_mut().find(|s| **s == version) {
            *input = scope.slot(plan, slot, index);
        }
    }
}

pub(crate) fn enter_row(
    plan: &Plan,
    id: usize,
    shaped: bool,
    scope: &Scope,
    development: bool,
) -> Result<(Option<RowPlan>, Option<Scope>), String> {
    if shaped
        || scope.direct_rows
        || !plan.facts.binding_graph.get()
        || (passive_lists(plan)
            && !plan
                .regions_at(Some(exact_plan::NodesId(id as u32)), None)
                .any(|(_, r)| r.kind == exact_plan::RegionKind::Each))
    {
        return Ok((None, None));
    }
    if !development && nested_text(plan, exact_plan::NodesId(id as u32)) {
        let mut inner = scope.clone();
        inner.direct_rows = true;
        return Ok((None, Some(inner)));
    }
    let crate::bindings::RowInputs { mut deps, fast } = crate::bindings::row_plan(plan, id, scope)?;
    // A keyed control can check the slots its arm just initialized. Enclosing
    // lists and panels still need the declaration version across all rows.
    let site = exact_plan::NodesId(id as u32);
    let node = plan.node(site);
    if let Some(arm) = node.arm.filter(|_| {
        !development
            && fast.is_empty()
            && scope.instances
            && node.parent.is_none()
            && node.handlers.len > 0
            && plan.repeated(node.arm)
    }) {
        compare_own_state(plan, arm, scope, &mut deps);
    }
    let keyed = (plan.facts.tx_split || plan.facts.release_single_session)
        && !development
        && fast.is_empty();
    let label = (keyed && item_label(plan, site, scope, &deps)).then(|| {
        let mut inputs = deps.clone();
        inputs.push("items[0]".into());
        format!("[{}]", inputs.join(","))
    });
    let constant = deps.is_empty() && fast.is_empty();
    // The same script compares a child with its parent and guards the row at runtime.
    let inputs = crate::shapes::inputs(plan, scope, deps);
    if keyed {
        if scope.enclosing_kept.as_deref() == Some(&inputs) {
            return Ok((None, None));
        }
        let inputs: std::rc::Rc<str> = inputs.into();
        let mut inner = scope.clone();
        inner.enclosing_kept = Some(inputs.clone());
        let row = label.map_or(RowPlan::Shared(inputs), RowPlan::Label);
        return Ok((Some(row), Some(inner)));
    }
    let rp = RowPlan::Local(inputs, fast);
    // Without a key, a button with no changing inputs can still own its literal caption.
    if !development && constant {
        if node.node_type == exact_kernel_style::NodeType::Control as u8
            && crate::resource::range_rows::sole_text(plan, site, &node)
                .and_then(|(_, text)| crate::plan::literal_string(plan, plan.binding(text).expr))
                .is_some()
        {
            let mut inner = scope.clone();
            inner.direct_rows = true;
            return Ok((Some(rp), Some(inner)));
        }
    }
    Ok((Some(rp), None))
}

pub(crate) fn row_with(
    plan: &Plan,
    id: usize,
    scope: &Scope,
    rp: RowPlan,
    row: String,
    census: &mut crate::census::Census,
) -> Result<String, String> {
    let (inputs, fast): (&str, &[usize]) = match &rp {
        RowPlan::Label(inputs) => {
            // On a miss the callback still receives its full frame.
            let compute = census.view_functions.read(plan, scope, &row);
            return Ok(format!("kept('n{id}',k,{inputs},{compute},items)"));
        }
        RowPlan::Shared(inputs) => (inputs, &[]),
        RowPlan::Local(inputs, fast) => (inputs, fast),
    };
    let id = format!("'n{id}'");
    if fast.is_empty() {
        let body = if scope.flat { row } else { format!("({row})") };
        return Ok(crate::bindings::keep_with_inputs(
            plan, scope, &id, inputs, &body, census,
        ));
    }
    let slots = crate::resource::comma(fast.iter());
    Ok(if scope.flat {
        let version = census.view_functions.read(plan, scope, inputs);
        let compute = census.view_functions.callback(plan, scope, &row);
        let env = crate::shapes::capture(plan, scope);
        format!("leaf({id},k,{version},{compute},[{slots}]{env})")
    } else {
        format!("leaf({id},k,()=>{inputs},()=>({row}),[{slots}])")
    })
}

#[cfg(test)]
#[path = "binding_elide_tests.rs"]
mod tests;
