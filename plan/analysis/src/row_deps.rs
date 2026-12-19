//! Pure static row-body dependency scanner (`Input` and `RowDependencies`)
//! shared by the JavaScript list emitter and native row invalidation.

use exact_plan::{
    bytecode::transitive_instructions, Code, NodesId, Opcode, Plan, RegionKind, RegionsId, Stdlib,
};
use std::collections::BTreeSet;

/// One input a settlement body reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Input {
    /// A root or row-owned state slot.
    Slot(usize),
    /// A settled derive value.
    Derive(usize),
    /// A resource's settled value.
    Resource(usize),
    /// A resource's pending flag.
    PendingResource(usize),
    /// A mutation's pending flag and failure state.
    PendingMutation(usize),
    /// A resource's failure state.
    FailedResource(usize),
    /// The evaluation clock.
    Clock,
}

/// A region body's dependencies outside its own row item and position.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RowDependencies {
    /// Plan inputs read anywhere in the row's subtree.
    pub inputs: Vec<Input>,
    /// Enclosing frames, excluding the row itself (bit 63 includes every greater depth).
    pub outer_frames: u64,
    /// Reads whose inputs cannot be represented by the dependency table.
    pub opaque: bool,
}

fn out_of(mask: u64, shift: u32) -> u64 {
    // The high bit represents every greater depth, so extend it on a shift.
    ((mask as i64) >> shift.min(63)) as u64
}

/// Scan every expression inside `region`'s first arm (its row subtree) and
/// return all external inputs and enclosing frame depths read.
pub fn row_dependencies(plan: &Plan, region: RegionsId) -> RowDependencies {
    let mut inputs = BTreeSet::new();
    let mut frames: u64 = 0;
    let mut opaque = false;

    let mut scan_code = |code: Code, depth: u32| {
        for inst in transitive_instructions(plan, plan.code(code)) {
            let Ok(inst) = inst else {
                opaque = true;
                continue;
            };
            let idx = inst.args[0] as usize;
            let input = match inst.op {
                Opcode::LoadSlot => Input::Slot(idx),
                Opcode::LoadDerive if plan.unsettled_body(idx as u32).is_none() => {
                    Input::Derive(idx)
                }
                Opcode::LoadResource | Opcode::CurrentResource => Input::Resource(idx),
                Opcode::PendingResource => Input::PendingResource(idx),
                Opcode::FailedResource | Opcode::FailureResource => Input::FailedResource(idx),
                Opcode::PendingMutation | Opcode::FailedMutation | Opcode::FailureMutation => {
                    Input::PendingMutation(idx)
                }
                // A tail can change without changing the head or the page list.
                Opcode::HasMoreResource
                | Opcode::CappedResource
                | Opcode::PendingMoreResource
                | Opcode::FailedMoreResource
                | Opcode::FailureMoreResource => {
                    opaque = true;
                    continue;
                }
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    frames |= out_of(1u64 << idx.min(63), depth);
                    continue;
                }
                Opcode::Call if Stdlib::from_wire(idx as u8) == Some(Stdlib::PerformanceNow) => {
                    Input::Clock
                }
                _ => continue,
            };
            inputs.insert(input);
        }
    };

    let roots = plan.region(region).arms.iter();
    let mut pending: Vec<_> = roots.map(|arm| (None, Some(arm), 0)).collect();
    while let Some((parent, arm, depth)) = pending.pop() {
        // Only a root must match the arm. A direct child belongs to its parent.
        let inside = |node, owner| node == parent && (parent.is_some() || owner == arm);
        let nodes = plan.nodes.iter().enumerate();
        for (i, node) in nodes.filter(|(_, n)| inside(n.parent, n.arm)) {
            for b in node.bindings.iter() {
                scan_code(plan.binding(b).expr, depth);
            }
            if let Some(surface) = node.surface {
                for arg in plan.surface(surface).args.iter() {
                    scan_code(plan.surface_arg(arg).expr, depth);
                }
            }
            pending.push((Some(NodesId(i as u32)), None, depth));
        }
        for row in plan.regions.iter().filter(|r| inside(r.parent, r.arm)) {
            scan_code(row.subject, depth);
            if row.key.len > 0 {
                scan_code(row.key, depth);
            }
            let nested =
                depth + u32::from(matches!(row.kind, RegionKind::Each | RegionKind::Match));
            pending.extend(row.arms.iter().map(|id| (None, Some(id), nested)));
        }
    }

    RowDependencies {
        inputs: inputs.into_iter().collect(),
        outer_frames: out_of(frames, 1),
        opaque,
    }
}

#[cfg(test)]
mod tests;
