//! Which pages share the comparison of two lists between their rows.
use crate::plan::Plan;
use exact_plan::{Opcode, RegionKind, RegionsId, TypeKind, TypesId};
use std::collections::{BTreeMap, BTreeSet};

/// Only retained rows can repeat the comparison of a fresh surface record or reply. A row
/// that reads two fields of one keeps the whole value with its lists among its inputs. The
/// few visits of a router repeat too little to pay for the table, and a row that draws the
/// list walks it anyway. A reply shares only where it can come again. It keeps the lists that
/// did not change, so a hint where two lists differ makes its comparisons short enough. A
/// surface record decodes every list afresh, and a hint does not shorten an equal one.
pub(crate) fn compares_lists(plan: &Plan) -> bool {
    let drawn: BTreeSet<_> = plan
        .regions
        .iter()
        .filter(|row| row.kind == RegionKind::Each)
        .map(|row| (row.subject.offset, row.subject.len))
        .collect();
    let hinted = super::hints_differences(plan);
    let shares = |id: usize| {
        if plan.str(plan.resources[id].source) == exact_plan_analysis::surface_record::SOURCE {
            return true;
        }
        !hinted && crate::number_rows::repeats(plan, |reply, _| reply.0 as usize == id)
    };
    plan.regions.iter().enumerate().any(|(id, row)| {
        let id = RegionsId(id as u32);
        if row.kind != RegionKind::Each
            || crate::route_scroll::visits(plan, id).is_some()
            || crate::route_scroll::router_tabs(plan, id)
            || plan.presenting_stack(id).is_some()
            || !crate::regions::included(plan, row.parent, row.arm)
        {
            return false;
        }
        let arms = row.arms.iter();
        let reads = arms
            .flat_map(|arm| super::codes(plan, None, Some(arm)).0)
            .filter(|code| !drawn.contains(&(code.offset, code.len)))
            .collect();
        // One field read everywhere is compared alone.
        let mut fields = BTreeMap::new();
        crate::active::visit(plan, reads, |ops, _| {
            for (at, load) in ops.iter().enumerate() {
                if load.op != Opcode::LoadResource {
                    continue;
                }
                let next = ops.get(at + 1).filter(|next| next.op == Opcode::Field);
                let field = next.map(|next| next.args[0] as usize);
                fields
                    .entry(load.args[0] as usize)
                    .and_modify(|old| {
                        if *old != field {
                            *old = None;
                        }
                    })
                    .or_insert(field);
            }
        });
        fields.into_iter().any(|(id, field)| {
            let reply = plan.resources[id].ty;
            let field = field.and_then(|field| plan.field_type(reply, field));
            holds_list(plan, field.unwrap_or(reply)) && shares(id)
        })
    })
}

fn holds_list(plan: &Plan, ty: TypesId) -> bool {
    let mut pending = vec![ty];
    let mut seen = BTreeSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty.0) {
            continue;
        }
        let row = plan.type_(ty);
        if row.kind == TypeKind::List {
            return true;
        }
        pending.extend(row.elem);
        pending.extend(row.fields.iter().map(|id| plan.field(id).ty));
    }
    false
}
