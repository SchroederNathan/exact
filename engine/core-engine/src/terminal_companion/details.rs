//! The lists that `aria-details` names and the buttons that `aria-actions` names, for a presenter
//! without native side tables (LLP 1114.008).
use super::*;
use exact_core_plan::native_tables::invocation_scope;

impl TerminalCompanion {
    /// Those of the mounted `nodes` that have details, with their mounted lists in the authored
    /// order. A row whose own list is not mounted offers no other row's.
    pub fn details(
        &self,
        engine: &CoreEngine,
        nodes: impl Iterator<Item = u32>,
    ) -> Vec<(u32, Vec<u32>)> {
        self.named_by(engine, nodes, PropId::AccessibilityDetails)
    }

    /// As [`Self::details`], with the mounted buttons that each element offers.
    pub fn access_actions<
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    >(
        &self,
        engine: &CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        nodes: impl Iterator<Item = u32>,
    ) -> Vec<(u32, Vec<u32>)> {
        self.named_by(engine, nodes, PropId::AccessibilityActions)
    }

    fn named_by<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
        &self,
        engine: &CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        nodes: impl Iterator<Item = u32>,
        prop: PropId,
    ) -> Vec<(u32, Vec<u32>)> {
        let Some(session) = engine.session.as_ref() else {
            return Vec::new();
        };
        let reader = session.reader();
        let slot = |node| engine.view.numbers.resolve(&reader, node);
        let scope = |slot| invocation_scope(session.core(), slot);
        let owners: Vec<_> = nodes
            .filter_map(|node| {
                let slot = slot(node)?;
                let ids = carried_str(&reader.get(slot)?, prop)?;
                Some((node, scope(slot), ids))
            })
            .collect();
        let mut named = std::collections::HashMap::<_, Vec<_>>::new();
        for (&node, meta) in self.nodes.iter().filter(|_| !owners.is_empty()) {
            if let Some((id, slot)) = meta.id.as_deref().zip(slot(node)) {
                named.entry(id).or_default().push((scope(slot), node));
            }
        }
        let targets = |row: &[&str], ids: &str| -> Vec<u32> {
            ids.split_ascii_whitespace()
                .filter_map(|id| {
                    let around = named.get(id)?.iter().filter(|(at, _)| row.starts_with(at));
                    Some(around.max_by_key(|(at, _)| at.len())?.1)
                })
                .collect()
        };
        (owners.iter())
            .map(|(node, row, ids)| (*node, targets(row, ids)))
            .filter(|(_, targets)| !targets.is_empty())
            .collect()
    }
}
