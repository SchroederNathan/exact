//! The declared dependency graph is emitted data, not discovered by executing a derive.
use crate::control_emission::{optional, select};
use crate::visit_writes::finite_writes;
use crate::{expr::Scope, plan::Plan, resource::slots};
use exact_plan::bytecode::{
    instructions, page_derive, page_projection, Instruction, PageProjection,
};
use exact_plan::{Code, Opcode, Stdlib, TypeKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) type Pending = std::rc::Rc<std::cell::RefCell<VecDeque<u32>>>;
pub(crate) type CalleeMap = std::rc::Rc<std::cell::RefCell<CalleeCapture>>;

#[path = "derive_effects.rs"]
mod analysis;
pub(crate) use analysis::{effects, list_steps, takes_item, Effects};
use analysis::{group_lists, mapped_groups};

#[path = "derive_scalar.rs"]
mod scalar;
pub(crate) use scalar::{fixed_lookup, pending_group};
use scalar::{fixed_position, state_test};

#[path = "derive_emit.rs"]
mod emit;
pub(crate) use emit::{
    derive_id, emit_definitions, emit_reachable_definitions_checked, DeriveEntry,
};
use emit::{instantiate_callees, CalleeCapture, StructuredDerive, CALLEE_MARK};
#[path = "derive_direct.rs"]
mod direct;
use direct::{item_or_fallback, optional_field, row_field, row_scalar, status_test};
#[path = "derive_ranges.rs"]
mod ranges;
use ranges::range_may_refuse;

pub(crate) fn equality() -> &'static str {
    crate::expr::Helper::Equal.source()
}

#[cfg(test)]
pub(crate) fn runtime(scoped: bool, journal: bool, root_only: bool) -> String {
    cache_runtime(scoped, journal, root_only, false, false)
}

pub(crate) fn needed(plan: &Plan) -> bool {
    !plan.facts.derive_functions.borrow().is_empty()
        || (plan.facts.tx_split && !plan.derives.is_empty())
}

pub(crate) fn for_page(plan: &Plan, scoped: bool, journal: bool, root_only: bool) -> String {
    cache_runtime(
        scoped,
        journal,
        root_only,
        group_lists(plan),
        crate::expr::Helper::ListSteps.needed(plan),
    )
}

fn cache_runtime(
    scoped: bool,
    journal: bool,
    root_only: bool,
    groups: bool,
    steps: bool,
) -> String {
    select(
        include_str!("derive.js"),
        &[
            ("groups", groups),
            ("group_arg", groups || steps),
            ("steps", steps),
            // The unscoped range runtime has no owner path or retirement journal.
            ("journal", journal && !root_only),
            ("scoped", scoped && !root_only),
        ],
    )
}

fn field_view(flat: PageProjection) -> String {
    format!("pageView(resources[{}],{})", flat.resource, flat.field)
}

fn loaded_view(plan: &Plan, op: Opcode, id: u32) -> Option<(String, exact_plan::TypesId)> {
    match op {
        Opcode::LoadResource => {
            let resource = exact_plan::ResourcesId(id);
            plan.pagination(resource)?;
            let item = plan.type_(plan.resource(resource).ty).elem?;
            Some((format!("pageView(resources[{id}],-1)"), item))
        }
        Opcode::LoadDerive => {
            page_derive(plan, id as usize).map(|flat| (field_view(flat), flat.item))
        }
        _ => None,
    }
}

/// A virtualized subject can visit the staged suffix without requesting the aggregate.
pub(crate) fn page_view(plan: &Plan, code: Code) -> Option<String> {
    Some(typed_view(plan, code)?.0)
}

pub(crate) fn scalar_page_item(plan: &Plan, scope: &Scope, depth: u64) -> bool {
    use exact_plan::TypeKind::{Bool, Number, String};
    if plan.resource_pages.is_empty() {
        return false;
    }
    scope
        .frame_region(depth)
        .and_then(|id| typed_view(plan, plan.region(id).subject))
        .is_some_and(|(_, item)| matches!(plan.type_(item).kind, Bool | Number | String))
}

fn typed_view(plan: &Plan, code: Code) -> Option<(String, exact_plan::TypesId)> {
    if plan.resource_pages.is_empty() {
        return None;
    }
    let body = plan.code(code);
    if let Some(flat) = page_projection(plan, body) {
        return Some((field_view(flat), flat.item));
    }
    let first = crate::plan::direct(plan, code)?;
    loaded_view(plan, first.op, first.args[0] as u32)
}

pub(crate) fn length_input(
    plan: &Plan,
    ops: &[Instruction],
    callback_end: Option<usize>,
) -> Option<String> {
    if plan.resource_pages.is_empty() {
        return None;
    }
    let length = ops.get(1)?;
    if callback_end == Some(length.pc)
        || length.op != Opcode::Call
        || length.args[0] != exact_plan::Stdlib::Length as u64
    {
        return None;
    }
    Some(loaded_view(plan, ops[0].op, ops[0].args[0] as u32)?.0)
}

fn resource_input(plan: &Plan, id: u32) -> String {
    if plan.pagination(exact_plan::ResourcesId(id)).is_some() {
        format!("resources[{id}].version")
    } else {
        format!("resources[{id}].value")
    }
}

pub(crate) fn request_input(plan: &Plan, op: Opcode, id: u32) -> Option<String> {
    Some(match op {
        Opcode::LoadResource => resource_input(plan, id),
        Opcode::PendingResource => format!("resources[{id}].pending"),
        Opcode::FailedResource => format!("resources[{id}].failed"),
        Opcode::FailureResource => format!("resources[{id}].failure"),
        Opcode::PendingMutation => format!("mutations[{id}].pending"),
        Opcode::PendingKey => format!("sendKeys(mutations[{id}])"),
        Opcode::FailedMutation | Opcode::FailureMutation => format!("mutations[{id}].failure"),
        _ => return crate::expr::page_read(plan, op, id),
    })
}

pub(crate) fn inputs(plan: &Plan, code: Code, scope: &Scope) -> Result<Vec<String>, String> {
    Ok(printed_inputs(plan, code, scope, false)?.values)
}

/// The page prints these inputs, so it also defines the field reader they call.
pub(crate) fn printed_inputs(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    value_binding: bool,
) -> Result<BindingInputs, String> {
    let inputs = binding_inputs(plan, code, scope, value_binding)?;
    if inputs.values.iter().any(|s| s.starts_with("$rf(")) {
        crate::expr::Helper::ResourceField.require(plan);
    }
    Ok(inputs)
}

#[derive(PartialEq)]
pub(crate) struct BindingInputs {
    pub values: Vec<String>,
    pub separate_frame: bool,
}

// Several conditional bindings can reach the same derive in different rows.
// Keep the projection next to its read. Resolve frames, instance keys and
// component arguments in the caller.
struct InputBody {
    conditional: bool,
    reads: Vec<(Opcode, u64, Projection)>,
}

struct Projection {
    suffix: String,
    row_index: Option<(u64, i32)>,
}

impl InputBody {
    fn new(plan: &Plan, code: Code) -> Self {
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.input_body_decodes);
        let ops: Vec<_> = instructions(plan.code(code)).map(Result::unwrap).collect();
        let mut ends = Vec::new();
        let mut conditional = false;
        let mut reads = vec![];
        for (at, i) in ops.iter().enumerate() {
            use Opcode::*;
            while ends.last().is_some_and(|&end| i.pc >= end) {
                ends.pop();
            }
            if matches!(i.op, Map | Filter) {
                ends.push(i.args[0] as usize);
            }
            conditional |= matches!(i.op, JumpIfFalse | JumpIfNone);
            let collection = matches!(i.op, LoadSlot | LoadDerive | LoadItem | LoadBound);
            if !collection && i.op != LoadIndex && !crate::active::reads_request_state(i.op) {
                continue;
            }
            let nav = i.op == LoadSlot && plan.router.is_some_and(|r| r.0 == i.args[0] as u32);
            let projection = projected(
                plan,
                i,
                &ops[at + 1..],
                if nav { "nav".into() } else { String::new() },
                collection,
                ends.last().copied().unwrap_or(usize::MAX),
            );
            reads.push((i.op, i.args[0], projection));
        }
        Self { conditional, reads }
    }
}

pub(crate) fn binding_inputs(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    value_binding: bool,
) -> Result<BindingInputs, String> {
    let mut inputs = BTreeSet::new();
    let mut records = BTreeMap::new();
    let mut fields = BTreeMap::new();
    let root = InputBody::new(plan, code);
    let can_forward =
        scope.flat && !scope.root_text && scope.uses_route_frames(plan) && !plan.facts.development;
    // A flat indexed reader receives the joined frame on a miss.
    let project = value_binding
        && can_forward
        && crate::expr::indexed(plan)
        && scope.frame_region(0).is_some();
    let rows = project || scope.pending_derives.is_some() && scope.frame_region(0).is_some();
    // Only a projected reader knows the declaring frame of a nested choice.
    let guard_item = !plan.facts.development
        && !plan.facts.test_hooks
        && scope.component_def.is_none()
        && (rows
            || scope
                .frame_region(0)
                .is_some_and(|r| scope.only_item_frame(r)));
    // Keep instruction adjacency while traversing conditional derives. Pulling
    // one here could evaluate an untaken branch and change its refusal boundary.
    let mut lexical = false;
    let mut pending = Vec::new();
    let mut seen = BTreeSet::new();
    let expand = root.conditional || scope.component_def.is_some();
    let mut first = Some((code, 0, &root));
    while let Some((code, offset, body)) = first.take().or_else(|| pending.pop()) {
        if guard_item && body.conditional && body.reads.len() == 2 {
            if let Some((depth, id)) = direct::fallback_resource(plan, code) {
                if let Some(item) = scope.item(plan, depth + u64::from(offset)) {
                    let fallback = resource_input(plan, id);
                    inputs.insert(format!("{item}===null&&{fallback}"));
                    // A flat standalone caller already adds its whole row.
                    if scope.flat && !can_forward {
                        lexical = true;
                    } else {
                        inputs.insert(item);
                    }
                    continue;
                }
            }
        }
        let index = |depth| {
            scope
                .index(plan, depth + u64::from(offset))
                .ok_or("derive index")
        };
        for &(op, operand, ref projection) in &body.reads {
            let id = operand as u32;
            let mut value = match op {
                Opcode::LoadIndex if rows => index(operand)?,
                Opcode::LoadItem | Opcode::LoadBound if rows => scope
                    .item(plan, operand + u64::from(offset))
                    .ok_or("derive item")?,
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    lexical = true;
                    continue;
                }
                // The router projection already includes nav or routeTop().
                Opcode::LoadSlot if plan.router.is_some_and(|r| r.0 == id) => String::new(),
                Opcode::LoadSlot => scope.slot(
                    plan,
                    id,
                    slots(plan)
                        .binary_search(&id)
                        .map_err(|_| crate::bindings::missing::why(plan, id, code))?,
                ),
                Opcode::LoadDerive
                    if scope
                        .component_def
                        .is_some_and(|(_, start, len, _)| id >= start && id < start + len) =>
                {
                    let (_, start, _, _) = scope.component_def.unwrap();
                    format!("$p[{}]", id - start)
                }
                Opcode::LoadDerive => {
                    let body = plan.derives[id as usize].body;
                    // Branches and component bodies collect the reads directly.
                    // Literal bodies already have an empty list of reads.
                    if !expand && !effects(plan, body).nonliteral {
                        continue;
                    }
                    if (expand || !eager_input(plan, id)) && !pending_group(plan, id) {
                        if scalar::forwarded_field(plan, id, projection, &mut fields) {
                            continue;
                        }
                        // Each derive has one declaring arm, so every path to it
                        // from this caller uses the same offset.
                        if !seen.insert(id) {
                            continue;
                        }
                        let owner = plan.derives[id as usize].owner;
                        let offset = if rows && owner.is_some() {
                            scope.owner_offset(plan, owner)?
                        } else {
                            0
                        };
                        let reads = checks(plan, id)
                            .inputs
                            .get_or_init(|| InputBody::new(plan, body));
                        pending.push((body, offset, reads));
                        continue;
                    }
                    read(plan, id, scope, projection.suffix.starts_with("?.["))?
                }
                op => match request_input(plan, op, id) {
                    Some(value) => value,
                    None => continue,
                },
            };
            if let Some(width) = projection.record_width(plan, scope, op, operand, offset) {
                let (_, fields) = records
                    .entry(value)
                    .or_insert_with(|| (width, BTreeSet::new()));
                fields.insert(projection.suffix.as_str());
                continue;
            }
            value.push_str(&projection.suffix);
            // Resolve the declaring row here. Two readers can reach it at different depths.
            if let Some((depth, offset)) = projection.row_index.filter(|_| rows) {
                value.push_str(&row_lookup(&index(depth)?, offset));
            }
            inputs.insert(value);
        }
    }
    inputs.extend(fields.into_values());
    scalar::record_inputs(&mut inputs, records);
    // A direct reader outside a cached derive needs the whole frame.
    if lexical && !scope.flat {
        inputs.extend(scope.values(plan));
    }
    let mut values: Vec<_> = inputs.into_iter().collect();
    // A whole value covers its fields and length. Keep development reads for
    // list step accounting.
    if !plan.facts.development {
        values.dedup_by(|field, record| {
            field.strip_prefix(record.as_str()).is_some_and(|suffix| {
                suffix.starts_with("?.[") || suffix.starts_with("?.length") || suffix == r#"==="""#
            })
        });
    }
    // Shorten paths after sorting and removing covered fields so each
    // remaining read stays in place and the calls pay for the helper.
    if values.len() >= 4
        && values
            .iter()
            .filter_map(|s| resource_field(s))
            .nth(3)
            .is_some()
    {
        for input in &mut values {
            if let Some((id, field, rest)) = resource_field(input) {
                *input = format!("$rf({id},{field}){rest}");
            }
        }
    }
    Ok(BindingInputs {
        values,
        separate_frame: project || !lexical && can_forward,
    })
}

// Only the first field is shared. Nested fields keep their optional access.
fn resource_field(input: &str) -> Option<(&str, &str, &str)> {
    let (id, path) = input.strip_prefix("resources[")?.split_once("].value?.[")?;
    let (field, rest) = path.split_once(']')?;
    Some((id, field, rest))
}

pub(crate) fn eager_input(plan: &Plan, id: u32) -> bool {
    page_derive(plan, id as usize).is_none() && !lazy_input(plan, id)
}

// A refusing input stays at the body read. Its declared dependencies still
// determine when the parent's cached value can be reused.
fn lazy_input(plan: &Plan, id: u32) -> bool {
    let derive = &plan.derives[id as usize];
    crate::expr::capture_thunk(plan, derive) || read_may_refuse(plan, id)
}

#[derive(Default)]
pub(crate) struct BodyChecks {
    read: std::cell::OnceCell<bool>,
    candidate: std::cell::OnceCell<bool>,
    inputs: std::cell::OnceCell<InputBody>,
    forwarded: std::cell::OnceCell<Option<String>>,
    pending_group: std::cell::OnceCell<bool>,
}

/// Cache only checks of the declared body. Route selection still decides if it validates.
fn checks<'a>(plan: &'a Plan, id: u32) -> &'a BodyChecks {
    &plan
        .facts
        .derive_checks
        .get_or_init(|| plan.derives.iter().map(|_| BodyChecks::default()).collect())[id as usize]
}

/// A row field converted directly to text, by lexical depth and field index.
pub(crate) fn row_field_text(plan: &Plan, code: Code) -> Option<(u64, u64)> {
    let mut ops = instructions(plan.code(code));
    let item = ops.next()?.ok()?;
    let field = ops.next()?.ok()?;
    let stringify = ops.next()?.ok()?;
    let end = ops.next()?.ok()?;
    (item.op == Opcode::LoadItem
        && field.op == Opcode::Field
        && stringify.op == Opcode::Call
        && stringify.args[0] == Stdlib::ToString as u64
        && end.op == Opcode::Return
        && ops.next().is_none())
    .then_some((item.args[0], field.args[0]))
}

pub(crate) fn literal_op(op: Opcode) -> bool {
    use Opcode::*;
    matches!(
        op,
        Str | Number | Bool | List | Record | None | Some | Return
    )
}

pub(crate) fn read_may_refuse(plan: &Plan, id: u32) -> bool {
    *checks(plan, id).read.get_or_init(|| check_read(plan, id))
}

fn check_read(plan: &Plan, id: u32) -> bool {
    let derive = &plan.derives[id as usize];
    let body = derive.body;
    let e = effects(plan, body);
    // Publication has already settled literal roots, including aliases of literals.
    if derive.owner.is_none() && !derive.unsettled && !e.computed {
        return false;
    }
    if e.refuses || string_checks(plan, body) {
        return true;
    }
    let numeric = e.arithmetic && crate::active::numeric(plan, derive.ty);
    (numeric || e.list_work)
        && crate::lowering::lower(plan, body).map_or(true, |lowered| {
            numeric && !lowered.value.finite_by_construction()
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Count {
    Length,
    Above(u32),
    Is(u32),
}

impl Count {
    pub(crate) fn field(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Length => "?.length".into(),
            Self::Above(0) => "?.length>0".into(),
            Self::Above(n) => format!("?.length>{n}").into(),
            Self::Is(n) => format!("?.length==={n}").into(),
        }
    }
}

// Complementary tests change together. Consume only the count and an
// optional constant so the caller still visits every other input.
pub(crate) fn count_input(
    plan: &Plan,
    source: &Instruction,
    ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>,
) -> Option<Count> {
    use Count::*;
    use Opcode::{Call, Eq, Ge, Gt, Le, Lt, Ne, Number};
    let call = ops.next_if(|i| {
        i.op == Call
            && matches!(
                Stdlib::from_wire(i.args[0] as u8),
                Some(Stdlib::Length | Stdlib::IsEmpty)
            )
    })?;
    if call.args[0] == Stdlib::IsEmpty as u64 {
        return Some(Above(0));
    }
    let Some(i) = ops.next_if(|i| i.op == Number && i.number == f64::from(i.number as u32)) else {
        return Some(Length);
    };
    let n = i.number as u32;
    // Keep the short length key for text inputs except for the existing empty test.
    let id = source.args[0] as usize;
    if n > 0
        && match source.op {
            Opcode::LoadSlot => plan.type_(plan.slots[id].ty).kind == TypeKind::String,
            Opcode::LoadDerive => plan.type_(plan.derives[id].ty).kind == TypeKind::String,
            _ => false,
        }
    {
        return Some(Length);
    }
    Some(match ops.peek().map(|op| op.op) {
        Some(Gt | Le) => Above(n),
        Some(Ge | Lt) if n > 0 => Above(n - 1),
        Some(Eq | Ne) if n == 0 => Above(0),
        Some(Eq | Ne) => Is(n),
        _ => Length,
    })
}

fn none_test(ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>) -> bool {
    ops.next_if(|i| i.op == Opcode::None).is_some()
        && ops
            .next_if(|i| matches!(i.op, Opcode::Eq | Opcode::Ne))
            .is_some()
}

/// After a row index, accept at() with an optional fixed distance from that row.
pub(crate) fn row_offset(ops: &mut impl Iterator<Item = Instruction>) -> Option<i32> {
    let mut call = ops.next()?;
    let mut offset = 0;
    if call.op == Opcode::Number {
        let n = call.number as i32;
        if call.number != f64::from(n) {
            return None;
        }
        offset = match ops.next()?.op {
            Opcode::Add => n,
            Opcode::Sub => n.checked_neg()?,
            _ => return None,
        };
        call = ops.next()?;
    }
    (call.op == Opcode::Call && call.args[0] == Stdlib::At as u64).then_some(offset)
}

// A negative position counts from the end, as it does in the expression.
pub(crate) fn row_lookup(index: &str, offset: i32) -> String {
    if offset == 0 {
        format!("?.[{index}]")
    } else {
        format!("?.at({index}{offset:+})")
    }
}

// A direct projection carries exactly the value read. A row index is a nonnegative
// integer. A root slot can hold a negative or fractional index, so use the
// same lookup as the expression. The slot remains an input in its own right.
fn projected(
    plan: &Plan,
    source: &Instruction,
    ops: &[Instruction],
    mut value: String,
    collection: bool,
    end: usize,
) -> Projection {
    let calls = |i: &Instruction, f: Stdlib| i.op == Opcode::Call && i.args[0] == f as u64;
    // The next call or index at the boundary consumes the mapped list,
    // not the final read inside its callback.
    let mut reads = ops.iter().take_while(|i| i.pc < end).copied().peekable();
    let navigation = value == "nav";
    if navigation && reads.next_if(|i| calls(i, Stdlib::Top)).is_some() {
        value = "routeTop()".into();
    }
    while let Some(i) = reads.next_if(|i| i.op == Opcode::Field) {
        value.push_str(&format!("?.[{}]", i.args[0]));
    }
    let mut view = Projection {
        suffix: value,
        row_index: None,
    };
    // Equality and inequality with "" observe the same two states. A separate
    // read of the text still contributes its full value.
    let mut test = reads.clone();
    if !navigation
        && test.next().is_some_and(|i| {
            i.op == Opcode::Str && plan.str(exact_plan::StrId(i.args[0] as u32)).is_empty()
        })
        && test
            .next()
            .is_some_and(|i| matches!(i.op, Opcode::Eq | Opcode::Ne))
    {
        view.suffix.push_str(r#"==="""#);
        return view;
    }
    if !collection {
        return view;
    }
    let stack = view.suffix == "nav" && reads.next_if(|i| calls(i, Stdlib::Stack)).is_some();
    let lookup = fixed_position(&mut reads.clone());
    let field = if none_test(&mut reads.clone()) {
        "===null"
    } else if let Some(count) = count_input(plan, source, &mut reads) {
        &*count.field()
    } else if let Some(lookup) = &lookup {
        lookup
    } else {
        let Some(i) = reads.next() else {
            return view;
        };
        if i.op == Opcode::LoadIndex {
            view.row_index = row_offset(&mut reads).map(|offset| (i.args[0], offset));
            if view.row_index.is_none() {
                return view;
            }
        } else if !reads.next().is_some_and(|op| calls(&op, Stdlib::At)) {
            return view;
        }
        match i.op {
            Opcode::LoadSlot if plan.slots[i.args[0] as usize].owner.is_none() => {
                let Ok(index) = slots(plan).binary_search(&(i.args[0] as u32)) else {
                    return view;
                };
                &format!("?.at(s{index})")
            }
            Opcode::LoadIndex => "",
            _ => return view,
        }
    };
    if stack {
        view.suffix.push_str(".stack");
    }
    view.suffix.push_str(field);
    view
}

// An instance slot needs only the key to find its value. Row reads
// need the surrounding arrays on a joined release page.
fn needs_frames(plan: &Plan, body: Code) -> bool {
    plan.facts.development
        || plan.facts.test_hooks
        || !crate::routes::joined(plan)
        || effects(plan, body).frames
}

#[derive(PartialEq, Eq, Hash)]
pub(crate) enum Reader {
    Body(Code, exact_plan::TypesId, bool),
    Field(usize, u64),
}

pub(crate) fn call(plan: &Plan, id: u32, scope: &Scope) -> Result<String, String> {
    read(plan, id, scope, false)
}

pub(crate) fn read(plan: &Plan, mut id: u32, scope: &Scope, field: bool) -> Result<String, String> {
    // A settled root already answers for its own refusal. Stop at an
    // ownership boundary or an operation with a check of its own.
    if !plan.facts.development && !plan.facts.test_hooks && plan.router.is_none() {
        for _ in 0..plan.derives.len() {
            // Folded records can keep different fields for each derive.
            if plan.facts.tx_constant_derives.contains_key(&id) || !settled_root(plan, id as usize)
            {
                break;
            }
            let d = &plan.derives[id as usize];
            let Some((op, source)) = crate::bindings::stops::direct_read(plan, d.body) else {
                break;
            };
            let i = source as usize;
            match op {
                Opcode::LoadDerive if settled_root(plan, i) && plan.derives[i].ty == d.ty => {
                    id = source
                }
                Opcode::LoadSlot
                    if plan.slots[i].owner.is_none()
                        && plan.slots[i].ty == d.ty
                        && !candidate(plan, id) =>
                {
                    // An initializer can divide by a restored zero before any checked write.
                    if finite_writes::derive_checked(plan, d)
                        && !crate::resource::sources::constant(plan, &plan.slots[i])
                    {
                        break;
                    }
                    let index = slots(plan)
                        .binary_search(&source)
                        .map_err(|_| "derive slot")?;
                    return Ok(scope.slot(plan, source, index));
                }
                _ => break,
            }
        }
    }
    let d = &plan.derives[id as usize];
    if let Some(flat) = page_derive(plan, id as usize) {
        return Ok(format!("{}.value", field_view(flat)));
    }
    let owner = scope.owner(plan, d.owner)?;
    let functions = &plan.facts.derive_functions;
    if d.owner.is_none() {
        if let Some(lit) = plan.facts.tx_constant_derives.get(&id) {
            functions.borrow_mut().entry(id).or_insert_with(|| {
                DeriveEntry::Raw(
                    format!("const d{id}_v={lit};function d{id}(){{return d{id}_v;}}").into(),
                )
            });
            return Ok(format!("d{id}()"));
        }
    }
    let frames = d.owner.is_some() && needs_frames(plan, d.body);
    let local = d.owner.is_some() && (frames || effects(plan, d.body).instance);
    let mut key = if local { "k" } else { "''" };
    if frames && owner.shift() != 0 && plan.facts.flat_view.get() {
        owner.record_inherited_rows(plan, d.body);
    }
    let args = if !frames {
        String::new()
    } else if crate::routes::joined(plan) {
        // A label or a flag is one array read away. Reading it here also avoids
        // copying the outer rows into a separate argument.
        if !plan.facts.development
            && !plan.facts.test_hooks
            && !scope.fixed_fields
            && scope.uses_route_frames(plan)
            && (matches!(plan.type_(d.ty).kind, TypeKind::Bool | TypeKind::String)
                || field
                    && scope.flat
                    && plan.type_(d.ty).kind == TypeKind::Record
                    && !finite_writes::needs_derive_check(plan, id))
        {
            if let Some((depth, field)) = row_field_text(plan, d.body) {
                owner.record_inherited_rows(plan, d.body);
                let row = owner.item(plan, depth).ok_or("derive item")?;
                return Ok(format!("String({row}[{field}])"));
            }
            if let Some([load, field]) = crate::plan::pair(plan, d.body) {
                if load.op == Opcode::LoadItem && field.op == Opcode::Field {
                    owner.record_inherited_rows(plan, d.body);
                    let row = owner.item(plan, load.args[0]).ok_or("derive item")?;
                    return Ok(format!("{row}[{}]", field.args[0]));
                }
            }
        }
        let offset = owner.frame_offset(plan, 0);
        // After dropping one row, all its siblings read the same inputs.
        // Use the enclosing key so removal retires the right cache entry.
        if scope.shift() == 0
            && offset != 0
            && scope.qualified_keys
            && scope.uses_route_frames(plan)
            && !plan.facts.development
            && !plan.facts.test_hooks
            && (matches!(plan.type_(d.ty).kind, TypeKind::List | TypeKind::Record)
                || instructions(plan.code(d.body))
                    .any(|op| matches!(op.unwrap().op, Opcode::Map | Opcode::Filter)))
            && !effects(plan, d.body).instance
        {
            if let Some(row) = owner
                .shifted_item()
                .filter(|&r| plan.region(r).kind == exact_plan::RegionKind::Each)
            {
                plan.facts.parent_keys.borrow_mut().insert(row);
                key = "items.parent??k";
            }
        }
        if takes_item(plan, d) {
            owner.item(plan, 0).ok_or("derive item")?
        } else {
            let slice = optional(offset != 0, || format!(".slice({offset})"));
            format!("items{slice}")
        }
    } else {
        owner.values(plan).join(",")
    };
    let kind = plan.type_(d.ty).kind;
    let label = matches!(kind, TypeKind::Bool | TypeKind::String);
    let reader = if d.owner.is_some()
        && !local
        && (label || d.unsettled && matches!(kind, TypeKind::List | TypeKind::Record))
    {
        Some(Reader::Body(d.body, d.ty, d.unsettled))
    } else if frames
        && label
        && !plan.facts.development
        && !plan.facts.test_hooks
        && crate::routes::joined(plan)
    {
        // A branch adds depth but may leave the caller's item array unchanged.
        match crate::plan::pair(plan, d.body) {
            Some([item, field]) if item.op == Opcode::LoadItem && field.op == Opcode::Field => {
                let at = owner.frame_offset(plan, item.args[0]) - owner.frame_offset(plan, 0);
                owner.record_outer_item_read(plan, item.args[0], Some(field.args[0]));
                Some(Reader::Field(at, field.args[0]))
            }
            _ => None,
        }
    } else {
        None
    };
    if let Some(reader) = reader {
        id = *plan
            .facts
            .shared_derives
            .borrow_mut()
            .entry(reader)
            .or_insert(id);
    }
    if !functions.borrow().contains_key(&id) {
        if let Some(pending) = &scope.pending_derives {
            pending.borrow_mut().push_back(id);
        } else {
            define(plan, id)?;
        }
    }
    let callee = if let Some(capture) = &scope.derive_callees {
        let mut cap = capture.borrow_mut();
        if cap.self_id == id {
            cap.ambiguous = true;
            format!("d{id}")
        } else if let Some(pos) = cap.callees.iter().position(|&c| c == id) {
            format!("{CALLEE_MARK}{pos}{CALLEE_MARK}")
        } else {
            let pos = cap.callees.len();
            cap.callees.push(id);
            format!("{CALLEE_MARK}{pos}{CALLEE_MARK}")
        }
    } else {
        format!("d{id}")
    };
    Ok(format!(
        "{callee}({}{}{args})",
        key,
        if args.is_empty() { "" } else { "," }
    ))
}

/// Define and return the pending derives whose `d<id>` reference survived in `js`.
/// Derives queued during `expr::finite()` probing that were unfolded into static CSS or
/// discarded on probe fallback are dropped without lowering or entering `derive_functions`.
pub(crate) fn flush_pending_in_js(
    plan: &Plan,
    pending: &Pending,
    js: &str,
) -> Result<Vec<u32>, String> {
    let mut queued = pending.borrow_mut();
    if queued.is_empty() {
        return Ok(Vec::new());
    }
    let mut retained = BTreeSet::new();
    emit::collect_derive_ident_refs(js, &mut retained, None);
    let to_define: Vec<u32> = queued
        .drain(..)
        .filter(|id| retained.contains(id))
        .collect();
    drop(queued);
    for &id in &to_define {
        if !plan.facts.derive_functions.borrow().contains_key(&id) {
            define(plan, id)?;
        }
    }
    Ok(to_define)
}

pub(crate) fn row_predicate(plan: &Plan, id: usize, remaining: &mut usize) -> bool {
    let child = &plan.derives[id];
    child.owner.is_some()
        && plan.type_(child.ty).kind == TypeKind::Bool
        && !effects(plan, child.body).instance
        && row_scalar(plan, child.body, remaining)
}

// A body needs only the names of its callees. Queue them in read order so
// lowering a dependency never nests another cached derive on the Rust stack.
fn define(plan: &Plan, root: u32) -> Result<(), String> {
    let pending = Pending::default();
    pending.borrow_mut().push_back(root);
    let mut definitions = BTreeMap::new();
    for id in std::iter::from_fn(|| pending.borrow_mut().pop_front()) {
        let std::collections::btree_map::Entry::Vacant(entry) = definitions.entry(id) else {
            continue;
        };
        let d = &plan.derives[id as usize];
        let joined = d.owner.is_some() && crate::routes::joined(plan);
        let thunk = crate::expr::capture_thunk(plan, d);
        let release = !plan.facts.development && !plan.facts.test_hooks;
        let release_scalar = release
            && !thunk
            && matches!(
                plan.type_(d.ty).kind,
                TypeKind::Bool | TypeKind::String | TypeKind::Number
            );
        let field =
            joined && release_scalar && (row_field(plan, d.body) || optional_field(plan, d.body));
        let mut declared = Scope::at_arm(plan, d.owner);
        let item = joined && takes_item(plan, d);
        declared.named_frames = item;
        declared.turns = true;
        declared.shares_fns = true;
        declared.pending_derives = Some(pending.clone());
        // A cached root can be reached first by either a view or a request.
        declared.page = d.owner.is_none() && !plan.resource_pages.is_empty();
        // There is no other read to order against the field.
        declared.ordered = !field
            && (string_checks(plan, d.body)
                || instructions(plan.code(d.body)).any(|i| {
                    i.is_ok_and(|i| {
                        i.op == Opcode::LoadDerive && lazy_input(plan, i.args[0] as u32)
                    })
                }));
        let callee_cap = std::rc::Rc::new(std::cell::RefCell::new(CalleeCapture {
            self_id: id,
            ambiguous: false,
            callees: Vec::new(),
            route_slots: Vec::new(),
        }));
        declared.derive_callees = Some(callee_cap.clone());
        let body_template = crate::expr::lower(plan, d.body, &declared)?;
        let list_steps = list_steps(plan, d.body);
        // A literal has no input that could change it. Development still counts its evaluation.
        let uncached = !plan.facts.development
            && (!d.unsettled
                && instructions(plan.code(d.body))
                    .map(Result::unwrap)
                    .all(|i| literal_op(i.op) && !matches!(i.op, Opcode::List | Opcode::Record))
                || !thunk
                    && !plan.facts.test_hooks
                    && (plan.facts.tx_split
                        || plan.facts.release_single_session
                        || crate::routes::joined(plan))
                    && status_test(plan, d.body, false));
        let frames = d.owner.is_some() && needs_frames(plan, d.body);
        let params = optional(frames, || {
            if item {
                return "v".into();
            }
            crate::shapes::environment(plan, &declared).join(",")
        });
        let comma = if params.is_empty() { "" } else { "," };
        // A projection and its negation each depend on just one value.
        let mut ops = instructions(plan.code(d.body)).map(Result::unwrap);
        let direct = !thunk
            && ops.next().is_some_and(|op| match op.op {
                Opcode::LoadResource | Opcode::PendingResource | Opcode::FailedResource => {
                    d.owner.is_none() && release_scalar
                }
                Opcode::LoadItem | Opcode::LoadIndex => joined,
                Opcode::LoadDerive => joined && eager_input(plan, op.args[0] as u32),
                _ => false,
            })
            && ops.all(|op| matches!(op.op, Opcode::Field | Opcode::Not | Opcode::Return));
        // A scalar field already reads the cached record to check for a change.
        let root_field = release_scalar
            && d.owner.is_none()
            && !d.unsettled
            && !declared.ordered
            && matches!(crate::plan::pair(plan, d.body), Some([load, field])
                if load.op == Opcode::LoadDerive && field.op == Opcode::Field
                    && settled_root(plan, load.args[0] as usize));
        let direct_row = release_scalar
            && (field || direct || joined && row_scalar(plan, d.body, &mut 64))
            || !thunk && frames && !list_steps && item_or_fallback(plan, d.body, joined)
            || joined
                && release_scalar
                && frames
                && plan.type_(d.ty).kind == TypeKind::String
                && !declared.ordered
                && plan.facts.derive_cache.get()
                && crate::plan::decode(plan, d.body)
                    .is_ok_and(|ops| crate::binding_elide::literal_choice(&ops));
        // Testing a root slot costs less than caching the same Boolean.
        let presence = settled_root(plan, id as usize) && {
            let mut ops = instructions(plan.code(d.body))
                .map(Result::unwrap)
                .peekable();
            ops.next().is_some_and(|i| {
                i.op == Opcode::LoadSlot && plan.slots[i.args[0] as usize].owner.is_none()
            }) && none_test(&mut ops)
                && ops.map(|i| i.op).eq([Opcode::Return])
        };
        // A plain reply already holds the value a second cache would compare.
        let reply = d.owner.is_none()
            && !declared.page
            && !thunk
            && crate::routes::joined(plan)
            && crate::plan::direct(plan, d.body).is_some_and(|op| {
                op.op == Opcode::LoadResource
                    && plan
                        .resource(exact_plan::ResourcesId(op.args[0] as u32))
                        .each
                        .is_empty()
            });
        let predicate = settled_root(plan, id as usize)
            && plan.type_(d.ty).kind == TypeKind::Bool
            && crate::routes::joined(plan)
            && state_test(plan, d.body);
        let checked =
            !uncached && release && (root_field || direct_row || presence || reply || predicate);
        // A scalar still owns its slots even when it needs no cache entry.
        // A direct projection reads them through its source.
        // Record `routeLocal` declarations in exact emission order (reusing `callee_cap.route_slots`).
        let mut route_slot_decls = Vec::new();
        if !direct && !field && effects(plan, d.body).instance {
            for slot in crate::active::access(plan, d.body, Opcode::LoadSlot) {
                if plan.instance_value(slot) {
                    if let Ok(i) = slots(plan).binary_search(&slot) {
                        let mut cap = callee_cap.borrow_mut();
                        let pos =
                            cap.route_slots
                                .iter()
                                .position(|&s| s == i)
                                .unwrap_or_else(|| {
                                    let p = cap.route_slots.len();
                                    cap.route_slots.push(i);
                                    p
                                });
                        route_slot_decls.push(pos);
                    }
                }
            }
        }
        if uncached || checked || pending_group(plan, id) {
            let cap = callee_cap.borrow();
            let mut body = instantiate_callees(&body_template, &cap.callees, &cap.route_slots);
            if checked {
                finite_writes::finish_derive(plan, id, &mut body);
            }
            let mut definition = format!("function d{id}(k{comma}{params}){{");
            for pos in route_slot_decls {
                let i = cap.route_slots[pos];
                definition.push_str(&format!("const s{i}=routeLocal({i},k).value;"));
            }
            definition.push_str(&format!("return {body};}}"));
            entry.insert(DeriveEntry::Raw(definition.into()));
            continue;
        }
        let deps_template = if direct {
            "$input".to_owned()
        } else {
            // Each declaration has a fixed input count. Only two or more need a tuple.
            let mut deps = inputs(plan, d.body, &declared)?;
            if frames {
                scalar::group_slots(plan, id, &mut deps);
            }
            match deps.len() {
                0 => "0".into(),
                1 => deps.into_iter().next().unwrap(),
                _ => crate::shapes::inputs(plan, &declared, deps),
            }
        };
        let guard = (joined && release_scalar && !list_steps)
            .then(|| direct::row_guard(plan, &declared, d))
            .flatten()
            .unwrap_or_default();
        let nested = mapped_groups(plan, d);
        let cap = callee_cap.borrow();
        // A lone derive shares neither a template nor its development counter.
        let single_counter = plan.facts.development && plan.derives.len() == 1;
        if !cap.ambiguous && !single_counter {
            if plan.facts.development {
                crate::expr::Helper::DeriveWork.require(plan);
            }
            let check_fn = finite_writes::derive_check_fn(plan, id);
            entry.insert(DeriveEntry::Structured(std::sync::Arc::new(
                StructuredDerive {
                    params: params.into_boxed_str(),
                    guard: guard.into_boxed_str(),
                    owned: d.owner.is_some(),
                    direct,
                    unsettled: d.unsettled,
                    list_steps,
                    nested,
                    development: plan.facts.development,
                    check_fn,
                    label: crate::resource::quote(plan.str(d.name)).into_boxed_str(),
                    deps_template: deps_template.into_boxed_str(),
                    body_template: body_template.into_boxed_str(),
                    callees: cap.callees.as_slice().into(),
                    route_slots: cap.route_slots.as_slice().into(),
                    route_slot_decls: route_slot_decls.into_boxed_slice(),
                },
            )));
        } else {
            let mut body = instantiate_callees(&body_template, &cap.callees, &cap.route_slots);
            let deps = instantiate_callees(&deps_template, &cap.callees, &cap.route_slots);
            let mut definition = format!("function d{id}(k{comma}{params}){{");
            if direct {
                definition.push_str(&format!("const $input={body};"));
                body = "$input".into();
            } else {
                for pos in route_slot_decls {
                    let i = cap.route_slots[pos];
                    definition.push_str(&format!("const s{i}=routeLocal({i},k).value;"));
                }
            }
            finite_writes::finish_derive(plan, id, &mut body);
            definition.push_str(&guard);
            definition.push_str(emit::return_prefix(list_steps, d.unsettled));
            let end = emit::key_end(d.owner.is_some());
            definition.push_str(&format!("derived('d|{id}{end}{deps},()=>{body}"));
            definition.push_str(emit::call_end(nested, list_steps));
            entry.insert(DeriveEntry::Raw(definition.into()));
        }
    }
    // A failed probe must not leave a cached caller with a missing dependency.
    plan.facts.derive_functions.borrow_mut().extend(definitions);
    Ok(())
}

// A trusted browser source runs after commit. Its prior reply may feed a
// different read on the next turn. Only cut those edges if the full graph
// cycles. Pending flags, joins, pages and derive edges still impose order.
pub(crate) fn reply_order(plan: &Plan, resources: bool) -> Result<Vec<usize>, &'static str> {
    let order = if resources {
        exact_core_engine::resource_evaluation_order(plan)
    } else {
        exact_core_engine::derive_evaluation_order(plan)
    };
    if !matches!(order, Err("derives.cycle")) || !plan.facts.app_module.has_owned_sources() {
        return order;
    }
    let n = plan.derives.len();
    let ready = exact_core_engine::deferred_evaluation_order(plan, |i| {
        crate::app_data::esm::resource(plan, &plan.resources[i])
    })?;
    Ok(ready
        .into_iter()
        .filter_map(|i| {
            if resources {
                i.checked_sub(n)
            } else {
                (i < n).then_some(i)
            }
        })
        .collect())
}

// A root that can refuse must settle before the view, even if no binding reads it.
pub(crate) fn validation(plan: &Plan) -> Result<(String, String, String), String> {
    let mut eager = Vec::new();
    let mut boot = String::new();
    let mut boot_ranges = false;
    let mut ranges = BTreeMap::<usize, Vec<usize>>::new();
    // Validation keys are settlement ranks; dN and work counters still use authored IDs.
    let ids = reply_order(plan, false)?;
    for (rank, &id) in ids.iter().enumerate() {
        let derive = &plan.derives[id];
        // An assertion can still read the derive after its last view unmounts.
        let observed = plan.facts.test_hooks && settled_root(plan, id);
        if !observed && !candidate(plan, id as u32) {
            continue;
        }
        if !observed && indexed_range(plan, derive) {
            let initial = range_may_refuse(plan, derive.body, std::iter::empty());
            let deps = dependencies(plan, derive.body);
            let mut edits = deps.intersection(crate::active::writable(plan)).peekable();
            if initial || edits.peek().is_some() {
                crate::expr::Helper::RangeLimit.require(plan);
                let invoke = call(plan, id as u32, &Scope::default())?;
                if initial {
                    boot_ranges = true;
                    boot.push_str(&format!("{invoke};"));
                }
                for slot in edits {
                    let index = slots(plan).binary_search(slot).map_err(|_| "derive slot")?;
                    ranges.entry(index).or_default().push(rank);
                }
            }
        } else if observed || active_on_route(plan, id as u32) {
            if standalone(plan) && range_may_refuse(plan, derive.body, action_bodies(plan)) {
                crate::expr::Helper::RangeLimit.require(plan);
            }
            let invoke = call(plan, id as u32, &Scope::default())?;
            boot.push_str(&format!("{invoke};"));
            eager.push(rank);
        }
    }
    if !boot_ranges {
        boot.clear();
    }
    if ranges.is_empty() {
        let checks = eager
            .iter()
            .map(|&rank| format!("d{}('');", ids[rank]))
            .collect();
        return Ok((String::new(), checks, boot));
    }
    let row = ranges
        .iter()
        .map(|(i, ranks)| format!("{i}:{}", serde_json::to_string(ranks).unwrap()))
        .collect::<Vec<_>>()
        .join(",");
    let functions = ranges
        .values()
        .flatten()
        .chain(&eager)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|&rank| format!("{rank}:d{}", ids[rank]))
        .collect::<Vec<_>>()
        .join(",");
    let (edge, visit, order) = if plan.facts.development {
        (
            "$work.rangeEdges=($work.rangeEdges||0)+1;",
            "$work.rangeChecks=($work.rangeChecks||0)+1;",
            "(a,b)=>{$work.rangeOrder=($work.rangeOrder||0)+1;return a-b}",
        )
    } else {
        ("", "", "(a,b)=>a-b")
    };
    let eager = serde_json::to_string(&eager).unwrap();
    let lookup = format!(
        "const ranges={{{row}}},validators={{{functions}}};function validateRanges(){{const checks=new Set({eager});for(const i of new Set(edits.map(e=>e[0])))for(const d of ranges[i]??[]){{{edge}checks.add(d);}}for(const d of [...checks].sort({order})){{{visit}validators[d]('');}}}}"
    );
    Ok((lookup, "validateRanges();".into(), boot))
}

pub(crate) fn dependencies(plan: &Plan, body: Code) -> BTreeSet<u32> {
    crate::active::access(plan, body, Opcode::LoadSlot)
}

fn standalone(plan: &Plan) -> bool {
    plan.router.is_none()
        && plan.facts.route_arms.is_none()
        && plan.facts.cold_region.is_none()
        && plan.resources.is_empty()
        && plan.mutations.is_empty()
        && plan.timers.is_empty()
}

pub(crate) fn needs_transaction(plan: &Plan) -> bool {
    standalone(plan)
        && *plan.facts.derive_transaction.get_or_init(|| {
            plan.derives.iter().any(|d| {
                d.owner.is_none()
                    && !d.unsettled
                    && (crate::active::depends(plan, d.body)
                        || range_may_refuse(plan, d.body, std::iter::empty()))
                    && (crate::active::numeric(plan, d.ty)
                        && crate::resource::guarded(plan, Some(d.body))
                        || string_checks(plan, d.body)
                        || range_may_refuse(plan, d.body, action_bodies(plan)))
                    && crate::lowering::lower(plan, d.body).is_err()
            })
        })
}

fn action_bodies<'a>(plan: &'a Plan) -> impl Iterator<Item = Code> + 'a {
    plan.view_handlers().map(|h| plan.action(h.action).body)
}

fn indexed_range(plan: &Plan, d: &exact_plan::DerivesRow) -> bool {
    standalone(plan)
        && !crate::resource::guarded(plan, Some(d.body))
        && range_may_refuse(plan, d.body, action_bodies(plan))
}

/// True when validation root `id` is provably invariant on the currently selected route.
pub(crate) fn validator_disjoint_on_route(plan: &Plan, id: u32) -> bool {
    use crate::active;
    !plan.any_instruction(vec![plan.derives[id as usize].body], |i| match i.op {
        Opcode::LoadSlot => {
            let slot = i.args[0] as u32;
            let writes = plan.facts.validation_writes.get_or_init(|| {
                active::stores(plan, crate::regions::codes_with_timer_actions(plan), true)
            });
            plan.router.is_some_and(|r| r.0 == slot) || writes.contains(&slot)
        }
        Opcode::Call => Stdlib::from_wire(i.args[0] as u8).is_some_and(active::reads_host_or_url),
        op => active::reads_request_state(op),
    })
}

/// Validation roots active on the currently selected route (`plan.facts.route_arms`).
pub(crate) fn route_validators(plan: &Plan) -> Vec<u32> {
    (0..plan.derives.len() as u32)
        .filter(|&id| candidate(plan, id) && !validator_disjoint_on_route(plan, id))
        .collect()
}

// Root refusal checks have run before view preparation, so their equal values
// can cut off an enclosing subtree without entering its retained instances.
pub(crate) fn validates(plan: &Plan, id: u32) -> bool {
    let d = &plan.derives[id as usize];
    if !candidate(plan, id) {
        return false;
    }
    if indexed_range(plan, d) {
        return crate::active::depends(plan, d.body);
    }
    active_on_route(plan, id)
}

// A row may check a selection before entering its branch. A projection of
// settled roots inherits their checks. Leave calls and list work at the read.
pub(crate) fn selection_input(plan: &Plan, id: u32) -> bool {
    let i = id as usize;
    validates(plan, id)
        || settled_root(plan, i)
            && !may_need_root_guard(plan, i)
            && !instructions(plan.code(plan.derives[i].body))
                .any(|op| matches!(op.unwrap().op, Opcode::Call | Opcode::Map | Opcode::Filter))
}

fn active_on_route(plan: &Plan, id: u32) -> bool {
    if plan.facts.route_arms.is_none() {
        return true;
    }
    if plan.facts.tx_split {
        return !validator_disjoint_on_route(plan, id);
    }
    crate::active::depends_on_route(plan, plan.derives[id as usize].body)
}

// The page transaction validates a projected list before exposing its new version.
fn settled_root(plan: &Plan, id: usize) -> bool {
    let d = &plan.derives[id];
    d.owner.is_none() && !d.unsettled && page_derive(plan, id).is_none()
}

pub(crate) fn share_checked_read(plan: &Plan, id: u32) -> bool {
    plan.facts.derive_cache.get()
        && !plan.facts.development
        && !plan.facts.test_hooks
        && settled_root(plan, id as usize)
}

// Skip a reader only when its checks belong to settled inputs. An input
// evaluated at the read can still refuse here.
pub(crate) fn may_need_root_guard(plan: &Plan, id: usize) -> bool {
    use Opcode::{Call, Field, LoadDerive};
    if !settled_root(plan, id) {
        return false;
    }
    let d = &plan.derives[id];
    let numeric = crate::active::numeric(plan, d.ty);
    let reads_item = |id| matches!(Stdlib::from_wire(id), Some(Stdlib::First | Stdlib::At));
    let mut inherited = false;
    for i in instructions(plan.code(d.body)).map(Result::unwrap) {
        match i.op {
            LoadDerive if settled_root(plan, i.args[0] as usize) => inherited = true,
            LoadDerive => return true,
            // A container's finite check does not inspect the numbers inside it.
            Field if numeric => return true,
            Call if numeric && reads_item(i.args[0] as u8) => return true,
            _ if arithmetic(&i) || crate::expr::can_refuse(plan, &i) => return true,
            _ => {}
        }
    }
    !inherited
}

pub(crate) fn may_be_nonfinite(f: Stdlib) -> bool {
    use Stdlib::*;
    matches!(f, Sqrt | Exp | Log | Pow | Sum)
}

pub(crate) fn arithmetic(i: &Instruction) -> bool {
    use Opcode::*;
    matches!(i.op, Add | Sub | Mul | Div | Rem | CallFn)
        || i.op == Call && Stdlib::from_wire(i.args[0] as u8).is_some_and(may_be_nonfinite)
}

fn candidate(plan: &Plan, id: u32) -> bool {
    let index = id as usize;
    *checks(plan, id).candidate.get_or_init(|| {
        may_need_root_guard(plan, index) && validation_candidate(plan, plan.derives[index].body)
    })
}

pub(crate) fn string_checks(plan: &Plan, body: Code) -> bool {
    let e = effects(plan, body);
    e.lengthens
        || e.concat
            && crate::lowering::lower(plan, body).map_or(true, |body| !body.checks.is_empty())
}

pub(crate) fn validation_candidate(plan: &Plan, body: Code) -> bool {
    let e = effects(plan, body);
    string_checks(plan, body) || e.arithmetic || e.range || e.to_fixed
}

pub(crate) fn scalar_may_refuse(
    plan: &Plan,
    body: Code,
    actions: impl Iterator<Item = Code>,
) -> bool {
    string_checks(plan, body)
        || crate::resource::guarded(plan, Some(body))
        || range_may_refuse(plan, body, actions)
}

#[cfg(test)]
#[path = "derive_tests.rs"]
mod tests;
