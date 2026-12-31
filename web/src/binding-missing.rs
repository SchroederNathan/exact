//! Name the expression that reads a state which the page does not publish.
use crate::plan::Plan;
use exact_diag::Range;
use exact_plan::{Code, ComponentUsesId, Opcode};
use std::path::Path;

type Place<'a> = (&'a str, Range);

/// Keep the first reader in view order, even if it has no source location.
/// Resolving a span can scan the source up to that line.
fn find_reader<'a, T>(
    plan: &Plan,
    (map, app): (&'a contract::SourceMap, &Path),
    check: impl Fn(Code, &dyn Fn() -> Option<Place<'a>>) -> Option<T>,
) -> Option<T> {
    for (site, node) in plan.nodes.iter().enumerate() {
        for row in crate::plan::bindings(plan, &node) {
            let place = || {
                crate::provenance::binding(map, site, &row, app)
                    .or_else(|| crate::provenance::first_line(map, map.node(site)?, app))
            };
            if let Some(result) = check(row.expr, &place) {
                return Some(result);
            }
        }
    }
    for (id, row) in plan.regions.iter().enumerate() {
        let place = || crate::provenance::first_line(map, map.region(id)?, app);
        if let Some(result) = check(row.subject, &place).or_else(|| check(row.key, &place)) {
            return Some(result);
        }
    }
    for (id, row) in plan.component_uses.iter().enumerate() {
        let place = || {
            let call = map.component_use(ComponentUsesId(id as u32))?;
            crate::provenance::first_line(map, call, app)
        };
        if let Some(result) = row
            .args
            .iter()
            .find_map(|id| check(plan.arg(id).expr, &place))
        {
            return Some(result);
        }
    }
    None
}

const MISSING: &str = ", which is missing from the page's dependencies";

fn dependency(plan: &Plan, slot: u32) -> String {
    let name = plan.str(plan.slots[slot as usize].name);
    format!(" reads the state `{name}`{MISSING}")
}

fn reader((text, at): &Place<'_>) -> String {
    format!("`{text}` at {}:{}:{}", at.file, at.line, at.column)
}

/// Why the page cannot print or follow a read of this slot in `code`.
pub(crate) fn why(plan: &Plan, slot: u32, code: Code) -> String {
    // A read in a derive belongs to the expression that takes the derive.
    let place = plan.places.and_then(|places| {
        find_reader(plan, places, |root, locate| {
            (root == code || crate::active::walks_through(plan, root, code)).then(locate)
        })?
    });
    let name = place.as_ref().map_or_else(|| "The view".into(), reader);
    name + &dependency(plan, slot)
}

/// The range that a message of [`why`] names.
pub(crate) fn range(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    why: &str,
) -> Option<Range> {
    if !why.ends_with(MISSING) {
        return None;
    }
    find_reader(plan, (map, app), |code, locate| {
        crate::active::access(plan, code, Opcode::LoadSlot)
            .into_iter()
            .find_map(|slot| {
                let name = why.strip_suffix(&dependency(plan, slot))?;
                let place = locate()?;
                (reader(&place) == name).then_some(place.1)
            })
    })
}

#[cfg(test)]
#[path = "binding_missing_tests.rs"]
mod tests;
