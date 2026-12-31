//! The resources a page answers from host observations, and their placeholders.
use super::*;
use crate::active::uses_resource;
use exact_plan::bytecode::{instructions, instructions_of, DecodeError, Instruction};

/// Host observations answered by the standalone document.
pub(crate) fn platform(plan: &exact_plan::Plan, row: &exact_plan::ResourcesRow) -> bool {
    matches!(
        plan.str(row.source),
        exact_plan_analysis::viewport::SOURCE
            | crate::wall_time::SOURCE
            | exact_plan::FRAMES
            | exact_plan_analysis::page::SOURCE
            | "exactGeometry"
            | "exactNativeChain"
    )
}
/// Whether a geometry resource asks for something that no document or view answers.
fn unanswered_geometry(plan: &exact_plan::Plan, row: &exact_plan::ResourcesRow) -> bool {
    matches!(plan.str(row.source), "exactGeometry" | "exactNativeChain")
        && exact_core_plan::unmounted_geometry(plan, row).is_none()
}
/// Whether a route guard reads the page, the viewport or the time.
pub(crate) fn guards_read(plan: &Plan) -> bool {
    (plan.route_guards.iter())
        .flat_map(|guard| plan.route_guard_resource_ids(guard))
        .any(|id| platform(plan, &plan.resources[id as usize]))
}
pub(crate) fn subscription_only(plan: &Plan) -> bool {
    !plan.facts.development
        && plan.router.is_none()
        && plan.fetches.is_empty()
        && plan.mutations.is_empty()
        && plan.timers.is_empty()
        && !plan.resources.is_empty()
        && plan.resources.iter().all(|r| platform(plan, r))
}

pub(crate) fn platforms(plan: &Plan) -> bool {
    plan.resources.iter().any(|r| platform(plan, r))
}

/// The instructions of the bodies in use, placed by their offset in the pool. Lowering leaves unused
/// bodies there, and their resource ids go stale when [`omit_unread_viewport`] drops a resource.
pub(crate) fn steps_in_use(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = Result<Instruction, DecodeError>> + '_ {
    let mut bodies = std::collections::BTreeSet::new();
    plan.each_code(&mut |body| {
        bodies.insert((body.offset, body.len));
    });
    bodies.into_iter().flat_map(move |(offset, len)| {
        instructions_of(plan.code_at(Code { offset, len })).map(move |step| {
            let mut step = step?;
            step.pc += offset as usize;
            Ok(step)
        })
    })
}

pub(crate) fn resource_steps(plan: &exact_plan::Plan) -> Result<Vec<Instruction>, String> {
    collect_resources(steps_in_use(plan))
}

// Keep only resource references, but report malformed code even after the last read.
fn collect_resources(
    steps: impl Iterator<Item = Result<Instruction, DecodeError>>,
) -> Result<Vec<Instruction>, String> {
    steps
        .filter(|step| step.as_ref().map_or(true, |i| uses_resource(i.op)))
        .collect::<Result<_, _>>()
        .map_err(|error| format!("cannot read plan code ({error:?})"))
}

/// Native and browser names share the runner's field inventory. An unavailable
/// browser fact is refused before publication rather than guessed.
pub(crate) fn omit_unread_viewport(
    plan: &mut exact_plan::Plan,
    expansions: &mut std::borrow::Cow<'_, contract_lower::Expansions>,
) {
    // Lowered comparisons remain in the bytecode pool after their bindings
    // become literals. Only a reachable read needs a viewport subscription.
    let viewport = exact_plan_analysis::viewport::SOURCE;
    let steps = if plan
        .resources
        .iter()
        .any(|r| plan.str(r.source) == viewport)
    {
        resource_steps(plan)
    } else {
        collect_resources(instructions(&plan.code_bytes()))
    };
    let Ok(steps) = steps else {
        return;
    };
    let mut read: std::collections::BTreeSet<_> =
        steps.iter().map(|i| i.args[0] as usize).collect();
    read.extend(
        plan.resources
            .iter()
            .filter_map(|r| r.placeholder.map(|id| id.0 as usize)),
    );
    read.extend(
        plan.mutation_refreshes
            .iter()
            .map(|r| r.resource.0 as usize),
    );
    let mut next = 0_u32;
    let map = plan
        .resources
        .iter()
        .enumerate()
        .map(|(id, row)| {
            // Admission refuses a bad shape, so it must see the row even when nothing reads it.
            if read.contains(&id) || !platform(plan, row) || unanswered_geometry(plan, row) {
                let index = next;
                next += 1;
                Some(index)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let mut changed = steps;
    changed.retain(|i| map[i.args[0] as usize] != Some(i.args[0] as u32));
    // The lowerer keys call sites by the caller's bytes. Take all the old keys
    // before a renumbered caller can take the place of another.
    let mut moved = Vec::new();
    if !changed.is_empty() && !expansions.is_empty() {
        let notes = expansions.to_mut();
        changed.sort_unstable_by_key(|i| i.pc);
        plan.each_code(&mut |code| {
            let start = code.offset as usize;
            let next = changed.partition_point(|i| i.pc < start);
            if changed
                .get(next)
                .is_some_and(|i| i.pc < start + code.len as usize)
            {
                moved.push((code, notes.remove(plan.code(code))));
            }
        });
    }
    for i in changed {
        let mapped = map[i.args[0] as usize].unwrap();
        plan.code_mut()[i.pc + 1..i.pc + 5].copy_from_slice(&mapped.to_le_bytes());
    }
    // Even a caller without notes can inherit a stale key from an unused body.
    for &(code, _) in &moved {
        expansions.to_mut().remove(plan.code(code));
    }
    for (code, calls) in moved {
        if let Some(calls) = calls {
            expansions.to_mut().insert(plan.code(code).to_vec(), calls);
        }
    }
    for row in &mut plan.resources {
        if let Some(id) = &mut row.placeholder {
            id.0 = map[id.0 as usize].unwrap();
        }
    }
    for row in &mut plan.mutation_refreshes {
        row.resource.0 = map[row.resource.0 as usize].unwrap();
    }
    for row in &mut plan.resource_pages {
        row.resource.0 = map[row.resource.0 as usize].unwrap();
    }
    renumber_routes(plan, |id| map[id as usize]);
    let mut id = 0;
    plan.resources.retain(|_| {
        let keep = map[id].is_some();
        id += 1;
        keep
    });
    plan.unbind_unread_page_target();
}

/// The sources of the guards that a request answers.
pub(crate) fn guard_sources(plan: &Plan) -> std::collections::BTreeSet<u32> {
    (plan.route_guards.iter())
        .flat_map(|guard| plan.route_guard_resource_ids(guard))
        .filter(|&id| !platform(plan, &plan.resources[id as usize]))
        .collect()
}

/// Whether a guard waits for an answer. The plan keeps the slot of the wait after the publisher has
/// written the only answer into the app.
pub(crate) fn guards_wait(plan: &Plan) -> bool {
    let mut guards = plan.route_guards.iter();
    guards.any(|guard| !plan.route_guard_resources(&guard).is_empty())
}

/// Gives the guards and the inputs of route requests the new places of their sources. A source
/// without a place has a fixed answer, so no guard waits for it and it reads no input.
pub(crate) fn renumber_routes(plan: &mut exact_plan::Plan, place: impl Fn(u32) -> Option<u32>) {
    plan.visit_inputs.retain_mut(|input| {
        let id = place(input.resource.0);
        input.resource.0 = id.unwrap_or_default();
        id.is_some()
    });
    for guard in 0..plan.route_guards.len() {
        let ids = plan.route_guard_resources(&plan.route_guards[guard]);
        let ids = ids.into_iter().filter_map(&place).map(|id| id.to_string());
        let ids = ids.collect::<Vec<_>>().join(",");
        plan.route_guards[guard].resources = crate::admission::auth::intern(plan, &ids);
    }
}

pub(super) const VIEWPORT_PLACEHOLDER_REFUSAL: &str =
    "exactViewport cannot use a placeholder. Remove the else clause";

pub(crate) fn viewport_placeholder(row: &exact_plan::ResourcesRow) -> bool {
    row.placeholder.is_some() || row.placeholder_value.len != 0
}

pub(super) fn viewport_size(name: &str) -> Option<&'static str> {
    match name {
        "width" => Some("Math.round(innerWidth)"),
        "height" => Some("Math.round(innerHeight)"),
        _ => None,
    }
}

#[test]
fn resource_scan_keeps_offsets_and_reports_truncated_operands() {
    use exact_plan::{Opcode, Operand};

    for &op in Opcode::ALL.iter() {
        assert_eq!(
            op.operands().contains(&Operand::Idx("resources")),
            uses_resource(op),
            "{op:?}"
        );
    }
    let mut code = vec![Opcode::Return as u8, Opcode::LoadResource as u8, 7, 0, 0, 0];
    let steps = collect_resources(instructions(&code)).unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!((steps[0].pc, steps[0].args[0]), (1, 7));
    code.push(Opcode::LoadResource as u8);
    assert!(collect_resources(instructions(&code)).is_err());
}
