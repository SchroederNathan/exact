//! Retained subtrees compare only the record fields they observe.
use super::{Plan, Scope, Version};
use exact_plan::{bytecode::Instruction, Opcode, StrId, TypesId};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

// Rows that look up an item by its value can compare the whole reply
// repeatedly. An ordinary loop over the reply already has each item.
pub(super) fn indexed_reply(plan: &Plan) -> bool {
    plan.bindings.iter().any(|binding| {
        let mut ops =
            exact_plan::bytecode::instructions(plan.code(binding.expr)).map(Result::unwrap);
        ops.next().is_some_and(|i| i.op == Opcode::LoadResource)
            && ops.next().is_some_and(|i| i.op == Opcode::LoadItem)
            && crate::derive::row_offset(&mut ops).is_some()
    })
}

// The second result says whether a scalar field needs a row read in this
// subtree. A standalone scalar label can share the parent's record check.
pub(super) fn resource_field(
    plan: &Plan,
    scope: &Scope,
    id: u32,
    key: usize,
    callback: bool,
) -> Option<(usize, bool)> {
    use exact_plan::TypeKind::{Bool, List, Number, String};
    let reply = &plan.resources[id as usize];
    let ty = plan.type_(plan.field_type(reply.ty, key)?).kind;
    if ty == List {
        return Some((key, false));
    }
    if plan.facts.development
        || callback
        || !matches!(ty, String | Bool | Number)
        || plan.type_(reply.ty).fields.len < 2
        || !reply.each.is_empty()
        || crate::resource::sources::platform(plan, reply)
    {
        return None;
    }
    let repeated = scope
        .frame_region(0)
        .is_some_and(|row| plan.region(row).kind == exact_plan::RegionKind::Each);
    let surface = plan.str(reply.source) == exact_plan_analysis::surface_record::SOURCE;
    (repeated || surface).then_some((key, !repeated))
}

// Equality and inequality against the same text change together.
pub(super) fn compared_text(
    ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>,
) -> Option<StrId> {
    let text = ops.next_if(|i| i.op == Opcode::Str)?;
    matches!(ops.peek()?.op, Opcode::Eq | Opcode::Ne).then_some(StrId(text.args[0] as u32))
}

pub(super) struct Derived {
    pub call: String,
    pub fields: Fields,
    pub test: Option<StrId>,
    pub resource: bool,
}

impl Derived {
    pub(super) fn project(
        self,
        plan: &Plan,
        scope: &Scope,
        kind: Version,
        values: &mut BTreeSet<String>,
    ) {
        if let (Some(paths), Some(literal)) = (&self.fields.0, self.test) {
            if paths.len() == 1 {
                let key = paths.first_key_value().unwrap().0;
                let text = crate::resource::quote(plan.str(literal));
                values.insert(format!("{}?.[{key}]==={text}", self.call));
                return;
            }
        }
        self.fields.project(self.call, scope, kind, true, values);
    }
}

pub(super) struct Fields(Option<BTreeMap<u64, Vec<u64>>>);

fn fields(
    ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>,
) -> impl Iterator<Item = u64> + '_ {
    std::iter::from_fn(|| {
        ops.next_if(|op| op.op == Opcode::Field)
            .map(|op| op.args[0])
    })
}

// A read of the parent itself leaves an empty path.
fn retain_prefix(path: &mut Vec<u64>, fields: impl Iterator<Item = u64>) {
    let shared = path
        .iter()
        .copied()
        .zip(fields)
        .take_while(|(a, b)| a == b)
        .count();
    path.truncate(shared);
}

impl Fields {
    pub(super) fn new(
        field: Option<u64>,
        ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>,
    ) -> Self {
        Self(field.map(|key| BTreeMap::from([(key, fields(ops).collect())])))
    }

    // A whole read overrides any projection. A wide or complete projection
    // costs more to print than the record itself.
    pub(super) fn read(
        &mut self,
        plan: &Plan,
        ty: TypesId,
        field: Option<u64>,
        multiple: bool,
        ops: &mut std::iter::Peekable<impl Iterator<Item = Instruction>>,
    ) {
        if let (Some(paths), Some(key)) = (&mut self.0, field) {
            if let Some(path) = paths.get_mut(&key) {
                retain_prefix(path, fields(ops));
                return;
            }
            if multiple && paths.len() < 3 && paths.len() + 1 < plan.type_(ty).fields.len as usize {
                paths.insert(key, fields(ops).collect());
                return;
            }
        }
        self.0 = None;
    }

    pub(super) fn project(
        self,
        slot: String,
        scope: &Scope,
        kind: Version,
        derived: bool,
        values: &mut BTreeSet<String>,
    ) {
        if let Some(fields) = self.0 {
            let tuple = derived && fields.len() > 1;
            let mut narrow = Vec::with_capacity(fields.len());
            for (key, path) in fields {
                let mut input = if tuple { "v".to_owned() } else { slot.clone() };
                let mut covered = None;
                for key in std::iter::once(key).chain(path) {
                    match kind {
                        // Covered membership reuses the visible view's comparison.
                        Version::Membership(view) if view.contains(&input) => break,
                        // Two visit arms can read different parts of the same record.
                        Version::Resource => {
                            values.insert(input.clone());
                        }
                        _ => {}
                    }
                    write!(input, "?.[{key}]").unwrap();
                    // A row with several nested readers may keep their common path.
                    if matches!(kind, Version::Text | Version::Visit { text: true })
                        && scope
                            .enclosing_kept
                            .as_deref()
                            .is_some_and(|row| row.contains(&input))
                    {
                        covered = Some(input.len());
                    }
                }
                if let Some(len) = covered {
                    input.truncate(len);
                }
                narrow.push(input);
            }
            if tuple {
                // Call the checked derive once for the entire tuple.
                let reads = crate::resource::comma(narrow);
                values.insert(format!("(v=>[{reads}])({slot})"));
                return;
            }
            let project = !matches!(kind, Version::Text | Version::Visit { text: true })
                || scope
                    .enclosing_kept
                    .as_deref()
                    .is_some_and(|parent| narrow.iter().all(|field| parent.contains(field)));
            if project {
                values.extend(narrow);
                return;
            }
        }
        values.insert(slot);
    }
}
