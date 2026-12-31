//! Visibility of the applied scene. A newer router value can be waiting on the frame clock.
use crate::paint::Palette;
use exact_core_engine::TerminalCompanion;
use exact_scene::{fixed::Fixed, PaintOrder, Snapshot};
use std::collections::BTreeSet;

/// Whether `path` is a page of the app.
#[cfg(any(feature = "desktop", feature = "reminders"))]
pub(crate) fn check_path(plan: &exact_plan::Plan, path: &str) -> Result<(), String> {
    if plan.router.is_none() {
        return if path == "/" {
            Ok(())
        } else {
            Err("Use / for an application without routes.".into())
        };
    }
    let (routes, _) = (exact_core_plan::ROUTES.launch)(plan, path)?;
    // The launch table records some refusals alongside a fallback root.
    if routes.launch_refusal().is_some() || routes.canonical_url(path).is_err() {
        return Err("Use a path and query declared by this application.".into());
    }
    Ok(())
}

#[cfg(not(feature = "motion"))]
type Hidden = BTreeSet<u32>;

/// A sampled hide lasts one frame. A route or pane can keep the same node
/// hidden after the sample changes.
#[cfg(feature = "motion")]
#[derive(Clone, Default)]
pub(crate) struct Hidden(std::collections::BTreeMap<u32, bool>);

#[cfg(feature = "motion")]
impl Hidden {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, node: &u32) -> bool {
        self.0.contains_key(node)
    }

    pub fn insert(&mut self, node: u32) {
        self.0.insert(node, false);
    }

    pub fn extend(&mut self, nodes: impl IntoIterator<Item = u32>) {
        self.0.extend(nodes.into_iter().map(|id| (id, false)));
    }

    #[cfg(test)]
    pub fn remove(&mut self, node: &u32) {
        self.0.remove(node);
    }

    /// A raised box can stop covering its siblings between layout revisions.
    pub fn sample(&mut self, scene: &Snapshot, nodes: &BTreeSet<u32>) -> Option<Self> {
        let mut recheck = false;
        self.0.retain(|id, sampled| {
            let keep = !*sampled || nodes.contains(id);
            recheck |= !keep && scene.row::<PaintOrder>(*id).is_some();
            keep
        });
        for &node in nodes {
            if let std::collections::btree_map::Entry::Vacant(entry) = self.0.entry(node) {
                entry.insert(true);
                recheck |= scene.row::<PaintOrder>(node).is_some();
            }
        }
        recheck.then(|| Self(nodes.iter().map(|&id| (id, true)).collect()))
    }
}

#[derive(Clone, Default)]
pub(crate) struct Navigation {
    pub hidden: Hidden,
    transparent: BTreeSet<u32>,
    pub expand: Vec<(u32, i32)>,
    pub visit: u64,
    pub back: bool,
    modal: bool,
    pub panels: Vec<(u32, u32)>,
    pub fixed: Vec<Fixed>,
}

impl Navigation {
    pub fn read(scene: &Snapshot, companion: &TerminalCompanion, palette: Palette) -> Self {
        Self::read_with_hidden(scene, companion, palette, Hidden::default())
    }

    pub(crate) fn read_with_hidden(
        scene: &Snapshot,
        companion: &TerminalCompanion,
        palette: Palette,
        hidden: Hidden,
    ) -> Self {
        let mut result = Self {
            hidden,
            fixed: scene.fixed(),
            ..Self::default()
        };
        let entries = scene.entries();
        let active = entries.iter().rfind(|(entry, _)| entry.stack().is_some());
        if let Some((entry, _)) = active.or_else(|| entries.last()) {
            result.visit = entry.visit;
        }
        let stack = entries.iter().map(|(entry, _)| entry);
        let mut stack = stack.filter(|e| e.stack().is_some() == active.is_some());
        // A modal route can wait for its node. It blocks once there is a page below it.
        result.modal = stack
            .clone()
            .any(|e| e.modal_group != 0 && !e.presenter_live())
            && stack.any(|e| e.node != 0);
        result.hidden.extend(scene.cover_roots());

        // An inactive panel can still cover the editor before any of its
        // routes mount. Multiple tabs can also share one visible panel.
        if active.is_some() {
            use exact_scene::{state, Authored, Role};
            let mut tabs = std::collections::BTreeMap::<&str, bool>::new();
            let mut panels = Vec::new();
            for (row, _) in scene.rows::<Authored>().values() {
                if row.role == Role::Tab as u32 {
                    if let Some(id) = companion.node(row.node).and_then(|m| m.controls.as_deref()) {
                        *tabs.entry(id).or_default() |= row.state & state::SELECTED != 0;
                    }
                } else if row.role == Role::Tabpanel as u32 {
                    panels.push(row.node);
                }
            }
            for node in panels {
                let id = companion.node(node).and_then(|m| m.id.as_deref());
                if id.and_then(|id| tabs.get(id)) == Some(&false) {
                    result.hidden.insert(node);
                }
            }
        }

        // A route may name a scroll view for its own header. Look up both
        // in that route, as another visit can have the same authored id.
        for (&node, meta) in &companion.nodes {
            let Some(nav) = &meta.navigation else {
                continue;
            };
            let Some(route) = scene.item(node) else {
                continue;
            };
            let children = route
                .children
                .iter()
                .filter_map(|&id| Some((id, companion.nodes.get(&id)?)));
            let header = children
                .clone()
                .find(|(_, m)| m.semantic_tag.as_deref() == Some("header"));
            let Some((header, _)) = header else { continue };
            match nav.bar.as_str() {
                "none" => {
                    let Some(name) = &nav.scroll else { continue };
                    let scroll = children
                        .into_iter()
                        .find(|(_, m)| m.id.as_ref() == Some(name));
                    if let (Some((scroll, _)), Some(h)) = (scroll, scene.item(header)) {
                        result.hidden.insert(header);
                        result.expand.push((scroll, h.node.height.round() as i32));
                    }
                }
                "transparent" | "clear" => {
                    result.transparent.insert(header);
                }
                _ => {}
            }
        }

        // A full, opaque panel raised by its `z-index` replaces the lower
        // siblings for picking and accessibility as well as drawing. Its rank is
        // even; an odd one comes from the position or `order` of an item.
        for (order, _) in scene.rows::<PaintOrder>().values() {
            let node = order.node;
            if order.rank <= 0 || order.rank % 2 != 0 || order.pinned() {
                continue;
            }
            #[cfg(feature = "motion")]
            if result.hidden.0.get(&node) == Some(&true) {
                continue;
            }
            let Some(parent) = scene.parent(node).and_then(|id| scene.item(id)) else {
                continue;
            };
            let Some(n) = scene.item(node).map(|item| &item.node) else {
                continue;
            };
            if companion
                .nodes
                .get(&node)
                .is_some_and(|meta| meta.pointer_ignored || meta.opacity < 1.)
                || n.x > 0.
                || n.y > 0.
                || n.x + n.width < parent.node.width
                || n.y + n.height < parent.node.height
            {
                continue;
            }
            let Some((paint, _)) = scene.row::<exact_scene::Paint>(node) else {
                continue;
            };
            let local = palette.at(scene, companion, Some(node));
            let p = local.resolve(scene, node, *paint);
            if p.background_light & 255 != 255
                || p.top_left_x > 0.
                || p.top_right_x > 0.
                || p.bottom_left_x > 0.
                || p.bottom_right_x > 0.
                || active.is_some() && result.covered(scene, node)
            {
                continue;
            }
            result.panels.push((node, n.generation));
            for &child in &parent.children {
                // A fixed box in a lower sibling can still be above the panel.
                let holds_fixed = |f: &Fixed| f.node == child || f.path.contains(&child);
                if scene.row::<PaintOrder>(child).map_or(0, |(p, _)| p.rank) < order.rank
                    && !result.fixed.iter().any(holds_fixed)
                {
                    result.hidden.insert(child);
                }
            }
        }
        result
    }

    pub fn inert(&self, scene: &Snapshot, companion: &TerminalCompanion, node: u32) -> bool {
        if companion.authored_inert(scene, node) {
            return true;
        }
        if !self.modal {
            return false;
        }
        // A dialog or menu lifted above the sheet has its own input scope.
        !std::iter::successors(Some(node), |&n| scene.parent(n)).any(|n| {
            scene.modal_root(n)
                || companion.node(n).is_some_and(|m| {
                    m.semantic_tag.as_deref() == Some("dialog")
                        || m.popover.is_some() && companion.menu_root(n)
                })
        })
    }

    /// Whether an open modal route sits inside `node`. A native container there stays
    /// enabled, because a disabled one also disables what is inside it.
    #[cfg(any(test, feature = "desktop"))]
    pub fn holds_modal(&self, scene: &Snapshot, companion: &TerminalCompanion, node: u32) -> bool {
        self.modal
            && !companion.authored_inert(scene, node)
            && scene.rows::<exact_scene::Entry>().values().any(|(e, _)| {
                scene.modal_root(e.node)
                    && std::iter::successors(Some(e.node), |&n| scene.parent(n)).any(|n| n == node)
            })
    }

    #[cfg(feature = "uniform")]
    pub fn has_transparent(&self) -> bool {
        !self.transparent.is_empty()
    }

    pub fn transparent(&self, node: u32) -> bool {
        self.transparent.contains(&node)
    }

    pub fn covered(&self, scene: &Snapshot, node: u32) -> bool {
        !self.hidden.is_empty()
            && std::iter::successors(Some(node), |&id| scene.parent(id))
                .any(|id| self.hidden.contains(&id))
    }

    /// As `covered`, but not by a `visibility`.
    #[cfg(any(feature = "commands", feature = "toggles"))]
    pub fn buried(&self, scene: &Snapshot, node: u32) -> bool {
        #[cfg(feature = "motion")]
        return !self.hidden.is_empty()
            && std::iter::successors(Some(node), |&id| scene.parent(id))
                .any(|id| self.hidden.0.get(&id) == Some(&false));
        #[cfg(not(feature = "motion"))]
        self.covered(scene, node)
    }
}
