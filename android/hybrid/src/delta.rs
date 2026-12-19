//! Scene delta wire encoding for [`Session`].

use exact_scene::{
    flag, state, Authored, ClipRect, Font, Heading, Kind, Label, Paint, Revision, Role, Snapshot,
    Table, Text, TextColour, TextStyle,
};
#[cfg(exact_native)]
use exact_scene::{Effect, FieldHints, Gesture, Material, ScrollPosition, SnapArea, SnapPort};
#[cfg(exact_canvas_images)]
use exact_scene::{ImageSource, ImageStyle};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[cfg(exact_dynamic_colours)]
use crate::dynamic_colours;
#[cfg(exact_native)]
use crate::material;
use crate::{
    Session, AX_VALUE_MAX, AX_VALUE_TAIL_MAGIC, FLAG_AX_CHECKED, FLAG_AX_COLLAPSED,
    FLAG_AX_EXPANDED, FLAG_AX_HIDDEN, FLAG_AX_INVALID, FLAG_AX_LIVE_ASSERTIVE, FLAG_AX_LIVE_OFF,
    FLAG_AX_LIVE_POLITE, FLAG_AX_PRESSED, FLAG_AX_SELECTED, FLAG_AX_VALUED, FLAG_COVERED,
    FLAG_DIALOG_ROOT, FLAG_FIELD_BARE, MAX_SCENE_DEPTH, NODE_WIRE_FLAGS_MASK,
};

#[cfg(exact_native)]
mod motion;
mod stacking;

/// Physical sides are ordered top, right, bottom, left on the wire.
#[derive(Default)]
pub(crate) struct PaintChannels {
    pub bg: u32,
    pub widths: [f32; 4],
    pub borders: [u32; 4],
}

pub(crate) const MASK_GEOM: u8 = 1 << 0;
const KIND_VIDEO: u8 = 7;
#[cfg(exact_vectors)]
const KIND_SVG: u8 = 8;
#[cfg(all(exact_native, exact_native_views))]
const KIND_NATIVE_VIEW: u8 = 9;
pub(crate) const MASK_PAINT: u8 = 1 << 1;
pub(crate) const MASK_TEXT_STYLE: u8 = 1 << 2;
pub(crate) const MASK_CLIP: u8 = 1 << 3;
pub(crate) const MASK_SCROLL: u8 = 1 << 4;
pub(crate) const MASK_CHILDREN: u8 = 1 << 5;
pub(crate) const MASK_TEXT_STR: u8 = 1 << 6;
pub(crate) const MASK_META_STR: u8 = 1 << 7;
pub(crate) const MASK_ALL: u8 = 0xFF;

#[inline]
fn child_authored_inert(
    snapshot: &Snapshot,
    entry_nodes: &BTreeSet<u32>,
    id: u32,
    parent_inert: bool,
) -> bool {
    snapshot.item(id).is_some_and(|item| {
        item.node.flags & flag::AUTHOREDINERT != 0
            || (parent_inert && (!entry_nodes.contains(&id) || snapshot.authored_inert(id)))
    })
}

fn row_text<'a, T: exact_scene::Side + 'a>(snapshot: &'a Snapshot, id: u32) -> &'a str {
    snapshot.row::<T>(id).map_or("", |(_, text)| text.as_str())
}

fn set_membership(set: &mut BTreeSet<u32>, id: u32, present: bool) -> bool {
    if present {
        set.insert(id)
    } else {
        set.remove(&id)
    }
}

impl Session {
    fn rebuild_sent_inert(&mut self) {
        self.sent_inert.clear();
        self.sent_entry_nodes.clear();
        if !self.snapshot.has_authored_inert() {
            return;
        }
        for (e, _) in self.snapshot.entries() {
            self.sent_entry_nodes.insert(e.node);
        }
        let mut stack: Vec<(u32, bool)> = self
            .snapshot
            .roots()
            .iter()
            .rev()
            .map(|&id| (id, false))
            .collect();
        while let Some((id, parent_inert)) = stack.pop() {
            let Some(item) = self.snapshot.item(id) else {
                continue;
            };
            let eff =
                child_authored_inert(&self.snapshot, &self.sent_entry_nodes, id, parent_inert);
            if eff {
                self.sent_inert.insert(id);
            }
            for &cid in item.children.iter().rev() {
                stack.push((cid, eff));
            }
        }
    }

    #[inline]
    pub(crate) fn default_on_surface_argb(&self, dark: bool) -> u32 {
        #[cfg(exact_dynamic_colours)]
        if let Some(p) = self.dynamic_colours.palette {
            return p.role(dynamic_colours::MaterialRole::OnSurface, dark);
        }
        if dark {
            0xFFF8FAFC
        } else {
            0xFF0F172A
        }
    }

    #[inline]
    fn placeholder_role_argb(&self, dark: bool) -> Option<u32> {
        #[cfg(exact_dynamic_colours)]
        {
            self.dynamic_colours
                .palette
                .map(|p| p.role(dynamic_colours::MaterialRole::OnSurfaceVariant, dark))
        }
        #[cfg(not(exact_dynamic_colours))]
        {
            let _ = dark;
            None
        }
    }

    // Snapshot order already includes covered roots and their descendants exactly once.
    fn whole_nodes(&mut self) -> Vec<(u32, u8)> {
        self.sent_nodes.clear();
        self.sent_children.clear();
        #[cfg(all(exact_native, exact_scene_admission))]
        self.sent_scopes.clear();
        #[cfg(exact_dynamic_colours)]
        self.dynamic_colours.clear_accent_text();
        self.rebuild_sent_inert();
        let mut node_ids = Vec::new();
        for id in self.snapshot.all_reading_order() {
            node_ids.push((id, MASK_ALL));
            #[cfg(all(exact_native, exact_scene_admission))]
            material::record_whole_scope(&self.snapshot, id, &mut self.sent_scopes);
            #[cfg(exact_dynamic_colours)]
            dynamic_colours::record_whole_accent_text(
                &self.snapshot,
                id,
                &mut self.dynamic_colours,
            );
        }
        node_ids
    }

    pub(crate) fn encode_whole_from_snapshot(&mut self, revision: u64, generation: u32) {
        self.cover_roots = self.snapshot.cover_roots().collect();
        let node_ids = self.whole_nodes();
        #[cfg(all(exact_native, exact_dialogs))]
        let _ = self.dialogs.update_hidden_roots(&self.snapshot, None, true);
        self.encode_nodes(revision, generation, true, None, &[], &[], &node_ids);
    }

    pub(crate) fn encode_tail_only(&mut self, revision: u64, generation: u32) {
        self.encode_nodes(revision, generation, false, None, &[], &[], &[]);
    }

    fn scroll_feedback(&self, id: u32) -> (f32, f32, bool) {
        if let Some((lo, hi)) = self.quiet_interval(id) {
            return (lo, hi, false);
        }
        let across = self.engine().reports_scroll_x(id);
        (f32::INFINITY, f32::NEG_INFINITY, across)
    }

    pub(crate) fn encode_delta(&mut self, rev: &Revision, renewed: &[u32], force_whole: bool) {
        let whole = rev.header.whole != 0 || force_whole;
        let removed: Vec<u32> = rev
            .removals
            .iter()
            .filter(|r| r.table == Table::Node as u32)
            .map(|r| r.key as u32)
            .collect();
        let mut inert_toggled: BTreeMap<u32, bool> = BTreeMap::new();
        #[cfg(all(exact_native, exact_scene_admission))]
        let had_sent_scopes = !whole && !self.sent_scopes.is_empty();
        let mut node_entries = if whole {
            self.whole_nodes()
        } else {
            Vec::new()
        };
        if !whole {
            let was_inert = !self.sent_inert.is_empty();
            for &id in &removed {
                self.sent_nodes.remove(&id);
                self.sent_children.remove(&id);
                // Preserve prior inert/entry/scope state when a node ID is replaced in place
                // (`rev.removals` + `rev.nodes`) so the replacement diffs against its previous
                // state and retains tracking for untouched descendants.
                if self.snapshot.item(id).is_none() {
                    self.sent_inert.remove(&id);
                    self.sent_entry_nodes.remove(&id);
                    #[cfg(all(exact_native, exact_scene_admission))]
                    self.sent_scopes.remove(&id);
                }
                self.prev_quiet.remove(&id);
            }
            for n in &rev.nodes {
                if n.flags & flag::SCROLLS != 0 {
                    self.prev_quiet.entry(n.node).or_default();
                } else {
                    self.prev_quiet.remove(&n.node);
                }
            }
            let inert_active = self.snapshot.has_authored_inert() || was_inert;
            if inert_active {
                let mut track_inert = |id| {
                    let inert = self.snapshot.authored_inert(id);
                    if set_membership(&mut self.sent_inert, id, inert) {
                        inert_toggled.insert(id, inert);
                    }
                };
                let entries_touched = !rev.entries.is_empty()
                    || rev.removals.iter().any(|r| r.table == Table::Entry as u32);
                if entries_touched || !was_inert {
                    let cur_entries: BTreeSet<u32> = self
                        .snapshot
                        .entries()
                        .into_iter()
                        .map(|(e, _)| e.node)
                        .collect();
                    if was_inert {
                        for &id in self.sent_entry_nodes.union(&cur_entries) {
                            if self.snapshot.item(id).is_some() {
                                track_inert(id);
                            }
                        }
                    }
                    self.sent_entry_nodes = cur_entries;
                }
                // `Snapshot::apply` requires every reparented node to carry a record in `rev.nodes`
                // (`E17`), so checking `rev.nodes` catches both flag toggles and moved subtrees.
                for n in &rev.nodes {
                    track_inert(n.node);
                }
            }
        }

        let covered = self.snapshot.cover_roots().collect();
        #[cfg(all(exact_native, exact_dialogs))]
        let flipped_dialogs = self
            .dialogs
            .update_hidden_roots(&self.snapshot, Some(rev), whole);
        let snapshot = &self.snapshot;
        let mut masks: HashMap<u32, u8> = HashMap::with_capacity(rev.nodes.len() + 16);
        let mut order: Vec<u32> = Vec::with_capacity(rev.nodes.len() + 16);
        let mut add_mask = |id: u32, bit: u8| {
            let Some(_item) = snapshot.item(id) else {
                return;
            };
            let entry = masks.entry(id).or_insert_with(|| {
                order.push(id);
                0
            });
            *entry |= bit;
            // Each calendar button caption combines the ISO value and current bounds.
            #[cfg(all(exact_native, exact_date_input))]
            if _item.node.kind == Kind::Date as u32 && bit & (MASK_TEXT_STR | MASK_META_STR) != 0 {
                *entry |= MASK_META_STR | MASK_TEXT_STR;
            }
        };

        let mut restacked = BTreeSet::new();
        if !whole {
            stacking::changed_parents(snapshot, rev, &mut restacked);
            for &id in &restacked {
                add_mask(id, MASK_CHILDREN);
            }
            for &id in self.cover_roots.symmetric_difference(&covered) {
                add_mask(id, MASK_GEOM);
            }
            #[cfg(all(exact_native, exact_native_views))]
            if (!self.live_native_views.is_empty()
                || !rev.native_views.is_empty()
                || rev.nodes.iter().any(|n| n.kind == Kind::NativeView as u32))
                && (self.cover_roots != covered
                    || !inert_toggled.is_empty()
                    || crate::native_views::rev_touches_native_view_paths(
                        snapshot,
                        &self.live_native_views,
                        &self.live_native_view_flags,
                        rev,
                    ))
            {
                for id in crate::native_views::collect_native_view_flag_updates(
                    snapshot,
                    &covered,
                    Some(rev),
                    &self.live_native_views,
                    &self.live_native_view_flags,
                ) {
                    add_mask(id, MASK_GEOM);
                }
            }
            #[cfg(all(exact_native, exact_dialogs))]
            for id in flipped_dialogs {
                add_mask(id, MASK_GEOM);
            }
            for &id in renewed {
                add_mask(id, MASK_ALL);
            }
            // Only re-encode scrollables whose descendants changed, after removals, or when quiet
            // intervals shifted; avoids walking unchanged subtrees on unrelated single-node edits.
            let mut touched_scrolls: BTreeSet<u32> = BTreeSet::new();
            if removed.is_empty() {
                for n in &rev.nodes {
                    let chain = std::iter::successors(Some(n.node), |&id| snapshot.parent(id));
                    for id in chain.take(MAX_SCENE_DEPTH) {
                        if self.prev_quiet.contains_key(&id) {
                            touched_scrolls.insert(id);
                        }
                    }
                }
            }
            for row in &rev.scroll_extents {
                add_mask(row.node, MASK_SCROLL);
            }
            let mut feedback = std::mem::take(&mut self.prev_quiet);
            for (&id, previous) in &mut feedback {
                let current = self.scroll_feedback(id);
                if previous.2 != current.2 {
                    add_mask(id, MASK_GEOM);
                }
                if !removed.is_empty() || *previous != current || touched_scrolls.contains(&id) {
                    add_mask(id, MASK_SCROLL);
                }
                *previous = current;
            }
            self.prev_quiet = feedback;
            for n in &rev.nodes {
                add_mask(n.node, MASK_GEOM | MASK_CHILDREN);
            }
            if !inert_toggled.is_empty() {
                let mut visited: BTreeSet<u32> = inert_toggled.keys().copied().collect();
                for (&root, &root_inert) in &inert_toggled {
                    add_mask(root, MASK_GEOM);
                    let mut stack = vec![(root, root_inert)];
                    while let Some((cur, cur_inert)) = stack.pop() {
                        if let Some(item) = snapshot.item(cur) {
                            for &cid in &item.children {
                                if !visited.insert(cid) {
                                    continue;
                                }
                                let cid_inert = child_authored_inert(
                                    snapshot,
                                    &self.sent_entry_nodes,
                                    cid,
                                    cur_inert,
                                );
                                if set_membership(&mut self.sent_inert, cid, cid_inert) {
                                    add_mask(cid, MASK_GEOM);
                                    stack.push((cid, cid_inert));
                                }
                            }
                        }
                    }
                }
            }
            if self.sent_inert.is_empty() && !snapshot.has_authored_inert() {
                self.sent_entry_nodes.clear();
            }
            #[cfg(exact_native)]
            for row in &rev.scroll_positions {
                add_mask(row.node, MASK_GEOM);
            }
            #[cfg(exact_native)]
            if crate::core_engine::SNAP {
                for row in &rev.snapports {
                    add_mask(row.node, MASK_GEOM);
                }
                for row in &rev.snapareas {
                    add_mask(row.node, MASK_GEOM);
                }
            }
            for row in &rev.roles {
                add_mask(row.node, MASK_GEOM);
            }
            #[cfg(all(exact_native, exact_android_press))]
            for id in rev
                .press_feedback
                .iter()
                .map(|row| row.node)
                .chain(renewed.iter().copied())
            {
                add_mask(id, MASK_PAINT);
            }
            for row in &rev.paints {
                add_mask(row.node, MASK_PAINT);
            }
            #[cfg(exact_android_border_patterns)]
            for row in &rev.border_patterns {
                add_mask(row.node, MASK_PAINT);
            }
            for id in rev
                .colours
                .iter()
                .map(|row| row.node)
                .chain(rev.fonts.iter().map(|row| row.node))
                .chain(rev.headings.iter().map(|row| row.node))
                .chain(rev.typography.iter().map(|row| row.node))
            {
                add_mask(id, MASK_TEXT_STYLE);
            }
            #[cfg(all(exact_native, exact_android_selection))]
            for row in &rev.text_selections {
                add_mask(row.node, MASK_TEXT_STYLE);
            }
            #[cfg(exact_native)]
            for row in &rev.effects {
                add_mask(row.node, MASK_TEXT_STYLE);
            }
            #[cfg(exact_native)]
            for row in &rev.materials {
                add_mask(row.node, MASK_PAINT);
            }
            #[cfg(all(exact_native, exact_scene_admission))]
            let need_scope_reparent =
                had_sent_scopes || !self.sent_scopes.is_empty() || !rev.scopes.is_empty();
            #[cfg(any(exact_dynamic_colours, all(exact_native, exact_scene_admission)))]
            let reparented_roots = {
                let mut moved: Vec<u32> = Vec::new();
                #[cfg(exact_dynamic_colours)]
                let has_accent_text = !self.dynamic_colours.accent_text_nodes.is_empty();
                #[cfg(not(exact_dynamic_colours))]
                let has_accent_text = false;
                #[cfg(all(exact_native, exact_scene_admission))]
                let track_scopes = need_scope_reparent;
                #[cfg(not(all(exact_native, exact_scene_admission)))]
                let track_scopes = false;
                if !self.sent_nodes.is_empty() && (track_scopes || has_accent_text) {
                    let root_count = (rev.header.roots as usize).min(rev.children.len());
                    // A root promotion and a change of parent both invalidate inherited colour.
                    let mut track_moves = |previous: &[u32], current: &[u32]| {
                        if previous == current || current.is_empty() {
                            return;
                        }
                        let index = (previous.len() > 8).then(|| {
                            previous
                                .iter()
                                .copied()
                                .collect::<std::collections::HashSet<_>>()
                        });
                        for &id in current {
                            let retained = match &index {
                                Some(ids) => ids.contains(&id),
                                None => previous.contains(&id),
                            };
                            if !retained
                                && snapshot.item(id).is_some_and(|item| {
                                    self.sent_nodes.get(&id) == Some(&item.node.generation)
                                })
                            {
                                moved.push(id);
                            }
                        }
                    };
                    track_moves(&self.roots, &rev.children[..root_count]);
                    for n in &rev.nodes {
                        if let Some(item) = snapshot.item(n.node) {
                            let previous = self
                                .sent_children
                                .get(&n.node)
                                .map_or(&[][..], Vec::as_slice);
                            track_moves(previous, &item.children);
                        }
                    }
                }
                moved
            };
            #[cfg(all(exact_dynamic_colours, exact_native, exact_scene_admission))]
            let mut scope_changed: Vec<u32> = Vec::new();
            #[cfg(all(exact_dynamic_colours, not(all(exact_native, exact_scene_admission))))]
            let scope_changed: [u32; 0] = [];
            #[cfg(all(exact_native, exact_scene_admission))]
            {
                let scope_reparent = if need_scope_reparent {
                    reparented_roots.as_slice()
                } else {
                    &[]
                };
                let inv = material::collect_scope_invalidations(
                    snapshot,
                    rev,
                    scope_reparent,
                    &mut self.sent_scopes,
                );
                #[cfg(exact_dynamic_colours)]
                let track_scope = !self.dynamic_colours.accent_text_nodes.is_empty();
                for id in inv.scheme {
                    add_mask(id, MASK_PAINT | MASK_TEXT_STYLE | MASK_META_STR);
                    #[cfg(exact_dynamic_colours)]
                    if track_scope {
                        scope_changed.push(id);
                    }
                }
                #[cfg(exact_dynamic_colours)]
                for id in inv.accent {
                    add_mask(id, MASK_PAINT | MASK_TEXT_STYLE);
                    if track_scope {
                        scope_changed.push(id);
                    }
                }
            }
            #[cfg(exact_dynamic_colours)]
            for id in dynamic_colours::collect_role_invalidations(
                snapshot,
                rev,
                &scope_changed,
                &reparented_roots,
                &mut self.dynamic_colours,
            ) {
                add_mask(id, MASK_PAINT | MASK_TEXT_STYLE);
            }
            #[cfg(exact_canvas_images)]
            for row in &rev.images {
                add_mask(row.node, MASK_META_STR | MASK_TEXT_STYLE);
            }
            #[cfg(all(exact_native, exact_date_input))]
            for row in &rev.form_controls {
                if crate::fields::is_date(snapshot, row.node) {
                    add_mask(row.node, MASK_META_STR);
                }
            }
            for row in &rev.clips {
                add_mask(row.node, MASK_CLIP);
            }
            for row in &rev.texts {
                add_mask(row.node, MASK_TEXT_STR);
            }
            for row in &rev.labels {
                add_mask(row.node, MASK_META_STR);
            }
            #[cfg(exact_native)]
            for row in &rev.fields {
                add_mask(row.node, MASK_META_STR);
            }
            #[cfg(exact_native)]
            for row in &rev.field_insets {
                add_mask(row.node, MASK_META_STR);
            }
            #[cfg(exact_canvas_images)]
            for row in &rev.imagery {
                add_mask(row.node, MASK_TEXT_STYLE);
            }
            for r in &rev.removals {
                let Some(table) = Table::of(r.table) else {
                    continue;
                };
                let mask = match table {
                    Table::Authored => MASK_GEOM,
                    #[cfg(exact_native)]
                    Table::ScrollPosition => MASK_GEOM,
                    #[cfg(exact_native)]
                    Table::SnapPort | Table::SnapArea if crate::core_engine::SNAP => MASK_GEOM,
                    Table::Paint => MASK_PAINT,
                    #[cfg(exact_android_border_patterns)]
                    Table::BorderPattern => MASK_PAINT,
                    #[cfg(all(exact_native, exact_android_press))]
                    Table::PressFeedback => MASK_PAINT,
                    Table::TextColour | Table::Font | Table::Heading | Table::TextStyle => {
                        MASK_TEXT_STYLE
                    }
                    #[cfg(exact_native)]
                    Table::Effect => MASK_TEXT_STYLE,
                    #[cfg(all(exact_native, exact_android_selection))]
                    Table::TextSelection => MASK_TEXT_STYLE,
                    #[cfg(exact_native)]
                    Table::Material => MASK_PAINT,
                    #[cfg(exact_dynamic_colours)]
                    Table::ColourRoles => MASK_PAINT | MASK_TEXT_STYLE,
                    #[cfg(exact_canvas_images)]
                    Table::ImageStyle => MASK_TEXT_STYLE,
                    Table::ClipRect => MASK_CLIP,
                    Table::ScrollExtent => MASK_SCROLL,
                    Table::Text => MASK_TEXT_STR,
                    Table::Label => MASK_META_STR,
                    #[cfg(exact_native)]
                    Table::FieldHints => MASK_META_STR,
                    #[cfg(all(exact_native, exact_date_input))]
                    Table::FormControl => MASK_META_STR,
                    #[cfg(exact_native)]
                    Table::FieldInsets => MASK_META_STR,
                    #[cfg(exact_canvas_images)]
                    Table::ImageSource => MASK_META_STR | MASK_TEXT_STYLE,
                    _ => continue,
                };
                add_mask(r.key as u32, mask);
            }
        }
        self.cover_roots = covered;

        self.roots.clear();
        let root_count = (rev.header.roots as usize).min(rev.children.len());
        self.roots.extend_from_slice(&rev.children[..root_count]);

        if !whole {
            node_entries.reserve(order.len());
            #[cfg(test)]
            let force_full = self.seed_force_full_delta;
            #[cfg(not(test))]
            let force_full = false;
            for id in order {
                let Some(item) = self.snapshot.item(id) else {
                    continue;
                };
                let mut mask = masks.get(&id).copied().unwrap_or(0);
                let is_new = self.sent_nodes.get(&id) != Some(&item.node.generation);
                if force_full || is_new {
                    mask = MASK_ALL;
                } else {
                    if mask & MASK_CHILDREN != 0
                        && !restacked.contains(&id)
                        && self.sent_children.get(&id).map(Vec::as_slice)
                            == Some(item.children.as_slice())
                    {
                        mask &= !MASK_CHILDREN;
                    }
                    if item.node.flags & flag::SCROLLS != 0 {
                        mask |= MASK_SCROLL;
                    }
                }
                if mask != 0 {
                    node_entries.push((id, mask));
                }
            }
        }

        self.encode_nodes(
            rev.header.revision,
            rev.header.generation,
            whole,
            Some(rev),
            &removed,
            renewed,
            &node_entries,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_nodes(
        &mut self,
        revision: u64,
        generation: u32,
        whole: bool,
        _rev: Option<&Revision>,
        removed: &[u32],
        renewed: &[u32],
        node_entries: &[(u32, u8)],
    ) {
        // The engine reads every identifier in the scene, so ask only for a delta that writes one.
        let writes_ids = (node_entries.iter()).any(|&(_, mask)| mask & MASK_META_STR != 0);
        #[cfg(all(exact_native, exact_dialogs))]
        let writes_ids = writes_ids || !self.dialogs.hidden_roots.is_empty();
        if writes_ids {
            let mut fresh = HashMap::new();
            let next = (self.engine).test_identifiers(self.test_id_cursor, |_, id, name| {
                fresh.insert(id, name.to_owned());
            });
            if let Some(cursor) = next {
                (self.test_id_cursor, self.test_ids) = (Some(cursor), fresh);
            }
        }
        let host_dark = self.dark;
        #[cfg(test)]
        let ignore_colour_scope = self.seed_ignore_colour_scope;
        #[cfg(not(test))]
        let ignore_colour_scope = false;
        let mut buf = std::mem::take(&mut self.delta_buf);
        buf.clear();
        buf.extend_from_slice(&revision.to_le_bytes());
        push_u32(&mut buf, generation);
        buf.push(u8::from(whole));

        push_ids(&mut buf, &self.roots);
        push_ids(&mut buf, removed);
        push_ids(&mut buf, renewed);

        if whole {
            self.prev_quiet.clear();
        }
        push_u32(&mut buf, node_entries.len() as u32);
        let mut valued_entries: Vec<(u32, u32)> = Vec::new();
        #[cfg(all(exact_native, exact_android_press))]
        let mut presses = Vec::new();
        #[cfg(exact_android_border_patterns)]
        let mut patterns = Vec::new();
        for &(id, mask) in node_entries {
            let Some(item) = self.snapshot.item(id) else {
                continue;
            };
            let n = &item.node;
            self.sent_nodes.insert(id, n.generation);
            if mask & MASK_CHILDREN != 0 {
                self.sent_children.insert(id, item.children.clone());
            }

            if whole && n.flags & flag::SCROLLS != 0 {
                self.prev_quiet.insert(id, self.scroll_feedback(id));
            }
            let feedback = (n.flags & flag::SCROLLS != 0).then(|| {
                let prior = self.prev_quiet.get(&id).copied();
                prior.unwrap_or_else(|| self.scroll_feedback(id))
            });
            push_u32(&mut buf, id);
            buf.push(mask);
            let dark = if mask & (MASK_PAINT | MASK_TEXT_STYLE | MASK_META_STR) != 0 {
                #[cfg(exact_native)]
                {
                    material::effective_dark(&self.snapshot, id, host_dark, ignore_colour_scope)
                }
                #[cfg(not(exact_native))]
                {
                    let _ = ignore_colour_scope;
                    host_dark
                }
            } else {
                host_dark
            };

            let bare = n.flags & flag::FIELDBARE != 0;
            if mask & MASK_GEOM != 0 {
                let role = wire_role(self.snapshot.role(id).unwrap_or(Role::None));
                let parent = self.snapshot.parent(id).unwrap_or(0);
                let (ax, ax_value) = self
                    .snapshot
                    .row::<Authored>(id)
                    .map_or((0, 0), |(a, _)| (a.state, a.value));
                #[cfg(all(exact_native, exact_dialogs))]
                let is_dialog_root = self.dialogs.hidden_roots.contains(&id);
                #[cfg(not(all(exact_native, exact_dialogs)))]
                let is_dialog_root = false;
                let covered = self.cover_roots.contains(&id) || ax & state::DISPLAYNONE != 0;
                let valued = ax & state::VALUED != 0;
                let mut wire_flags = (n.flags & (NODE_WIRE_FLAGS_MASK & !FLAG_FIELD_BARE))
                    | if bare { FLAG_FIELD_BARE } else { 0 }
                    | if covered { FLAG_COVERED } else { 0 }
                    | if is_dialog_root { FLAG_DIALOG_ROOT } else { 0 };
                for &(src_bit, dst_bit) in &[
                    (state::SELECTED, FLAG_AX_SELECTED),
                    (state::CHECKED, FLAG_AX_CHECKED),
                    (state::PRESSED, FLAG_AX_PRESSED),
                    (state::EXPANDED, FLAG_AX_EXPANDED),
                    (state::HIDDEN, FLAG_AX_HIDDEN),
                    (state::INVALID, FLAG_AX_INVALID),
                    (state::VALUED, FLAG_AX_VALUED),
                ] {
                    if ax & src_bit != 0 {
                        wire_flags |= dst_bit;
                    }
                }
                if ax & state::LIVEOFF != 0 {
                    wire_flags |= FLAG_AX_LIVE_OFF;
                } else if ax & state::LIVEASSERTIVE != 0 {
                    wire_flags |= FLAG_AX_LIVE_ASSERTIVE;
                } else if ax & state::LIVEPOLITE != 0 {
                    wire_flags |= FLAG_AX_LIVE_POLITE;
                }
                if ax & state::EXPANDED == 0 && ax & state::COLLAPSED != 0 {
                    wire_flags |= FLAG_AX_COLLAPSED;
                }
                let wire_kind = match n.kind {
                    k if k == Kind::Video as u32 => KIND_VIDEO,
                    k if k == Kind::Text as u32 => 1,
                    k if k == Kind::Pressable as u32 => 2,
                    k if k == Kind::Button as u32 => 3,
                    #[cfg(all(exact_native, exact_date_input))]
                    k if k == Kind::Date as u32 => 3,
                    k if k == Kind::Field as u32 => 4,
                    k if k == Kind::Scroll as u32 => 5,
                    #[cfg(exact_canvas_images)]
                    k if k == Kind::Image as u32 => 6,
                    #[cfg(exact_vectors)]
                    k if k == Kind::Svg as u32 => KIND_SVG,
                    #[cfg(all(exact_native, exact_native_views))]
                    k if k == Kind::NativeView as u32
                        && crate::native_views::live_native_view_payload(&self.snapshot, id)
                            .is_some() =>
                    {
                        KIND_NATIVE_VIEW
                    }
                    _ => 0,
                };
                push_u32(&mut buf, n.generation);
                buf.push(wire_kind);
                buf.push(role);
                push_u32(&mut buf, wire_flags);
                push_u32(&mut buf, parent);
                push_floats(&mut buf, [n.x, n.y, n.width, n.height]);
                let authored_inert = self.sent_inert.contains(&id);
                debug_assert_eq!(authored_inert, self.snapshot.authored_inert(id));
                let across = feedback.is_some_and(|(_, _, across)| across);
                // Scene bit 21 means checked in Android's accessibility flags.
                let geometry = u8::from(covered || authored_inert)
                    | (u8::from(across) << 1)
                    | (u8::from(n.flags & flag::AUTOFOCUS != 0) << 4);
                #[cfg(exact_native)]
                let flags_at = buf.len();
                buf.push(geometry);
                #[cfg(exact_native)]
                if let Some((request, _)) =
                    feedback.and_then(|_| self.snapshot.row::<ScrollPosition>(id))
                {
                    buf[flags_at] |= (request.axes as u8) << 2;
                    if request.axes & 1 != 0 {
                        push_f32(&mut buf, request.left);
                    }
                    if request.axes & 2 != 0 {
                        push_f32(&mut buf, request.top);
                    }
                }
                #[cfg(exact_native)]
                if crate::core_engine::SNAP {
                    if let Some((p, _)) = self.snapshot.row::<SnapPort>(id) {
                        buf[flags_at] |= 1 << 5;
                        buf.extend([p.axes as u8, p.mandatory as u8]);
                        push_floats(
                            &mut buf,
                            [
                                p.padding_top,
                                p.padding_right,
                                p.padding_bottom,
                                p.padding_left,
                            ],
                        );
                    }
                    if let Some((a, _)) = self.snapshot.row::<SnapArea>(id) {
                        buf[flags_at] |= 1 << 6;
                        push_u32(&mut buf, a.owner);
                        buf.extend([a.x_align as u8, a.y_align as u8]);
                        push_floats(&mut buf, [a.x, a.y, a.width, a.height]);
                    }
                }
                if valued {
                    valued_entries.push((id, ax_value.min(AX_VALUE_MAX)));
                }
            }

            if mask & MASK_PAINT != 0 {
                // Paint replaces the complete press style, including its absence.
                #[cfg(all(exact_native, exact_android_press))]
                if let Some((p, _)) = self.snapshot.row::<exact_scene::PressFeedback>(id) {
                    let bg = rgba_to_argb(if dark { p.bg_dark } else { p.bg_light });
                    presses.push([
                        id,
                        n.generation,
                        p.flags,
                        p.opacity.to_bits(),
                        p.scale.to_bits(),
                        bg,
                    ]);
                }
                let empty = Paint::default();
                let p = self.snapshot.row::<Paint>(id).map_or(&empty, |(p, _)| p);
                #[cfg(exact_android_border_patterns)]
                if let Some((row, _)) = self.snapshot.row::<exact_scene::BorderPattern>(id) {
                    // The fixed paint only carries horizontal corner radii.
                    patterns.push([
                        id,
                        n.generation,
                        row.styles,
                        p.top_left_y.to_bits(),
                        p.top_right_y.to_bits(),
                        p.bottom_right_y.to_bits(),
                        p.bottom_left_y.to_bits(),
                    ]);
                }
                let (bg, borders) = if dark {
                    (
                        p.background_dark,
                        [p.top_dark, p.right_dark, p.bottom_dark, p.left_dark],
                    )
                } else {
                    (
                        p.background_light,
                        [p.top_light, p.right_light, p.bottom_light, p.left_light],
                    )
                };
                let mut paint = PaintChannels {
                    bg,
                    widths: [p.top, p.right, p.bottom, p.left],
                    borders,
                };
                #[cfg(exact_dynamic_colours)]
                dynamic_colours::apply_paint_roles(
                    &self.snapshot,
                    id,
                    dark,
                    host_dark,
                    self.dynamic_colours.palette.as_ref(),
                    &mut paint,
                );
                #[cfg(exact_native)]
                if let Some((mat, _)) = self.snapshot.row::<Material>(id) {
                    material::apply_material_fallback(mat, dark, &mut paint);
                }
                if paint.bg & 0xFF == 0 && !bare && crate::fields::field_surface(n.kind) {
                    #[cfg(exact_dynamic_colours)]
                    let fallback = self.dynamic_colours.palette.map(|p| {
                        dynamic_colours::argb_to_rgba(
                            p.role(dynamic_colours::MaterialRole::SurfaceContainerHighest, dark),
                        )
                    });
                    #[cfg(not(exact_dynamic_colours))]
                    let fallback: Option<u32> = None;
                    paint.bg = fallback.unwrap_or(if dark { 0x1E29_3BFF } else { 0xF1F5_F9FF });
                }
                push_u32(&mut buf, rgba_to_argb(paint.bg));
                push_floats(&mut buf, paint.widths);
                for color in paint.borders {
                    push_u32(&mut buf, rgba_to_argb(color));
                }
                push_floats(
                    &mut buf,
                    [
                        p.top_left_x,
                        p.top_right_x,
                        p.bottom_right_x,
                        p.bottom_left_x,
                    ],
                );
            }

            if mask & MASK_TEXT_STYLE != 0 {
                #[cfg(exact_canvas_images)]
                let is_image = n.kind == Kind::Image as u32;
                #[cfg(exact_canvas_images)]
                let is_symbol = is_image
                    && self
                        .snapshot
                        .row::<ImageSource>(id)
                        .is_some_and(|(src, _)| src.kind == 2);
                #[cfg(not(exact_canvas_images))]
                let (is_image, is_symbol) = (false, false);
                let is_raster_image = is_image && !is_symbol;
                let mut text_color_opt = if !is_raster_image {
                    self.snapshot
                        .row::<TextColour>(id)
                        .map(|(c, _)| rgba_to_argb(if dark { c.dark } else { c.light }))
                } else {
                    None
                };
                let heading = self.snapshot.row::<Heading>(id).map(|(h, _)| h);
                let font_size = self
                    .snapshot
                    .row::<Font>(id)
                    .map_or_else(|| heading.map_or(0.0, |h| h.size), |(f, _)| f.size);
                let mut font_weight = heading.map_or(400, |h| h.weight as u16);
                let style = self.snapshot.row::<TextStyle>(id).map(|(ts, _)| ts);
                let (line_height, spacing) = crate::measure::line_metrics(style);
                let mut text_align = 0u8;
                #[allow(unused_mut)]
                let mut text_flags = 0u8;
                #[cfg(exact_typography)]
                let mut max_lines = 0;
                #[allow(unused_mut)]
                let mut font_family = 0u16;
                #[allow(unused_mut)]
                let mut opacity = 1.0f32;
                #[cfg(exact_canvas_images)]
                let object_fit = self.snapshot.row::<ImageStyle>(id).map_or(0u8, |(s, _)| {
                    if s.tint != 0 {
                        text_color_opt = Some(rgba_to_argb(if dark { s.dark } else { s.light }));
                    }
                    s.fit.saturating_sub(1) as u8
                });
                #[cfg(exact_dynamic_colours)]
                dynamic_colours::apply_text_roles(
                    &self.snapshot,
                    id,
                    dark,
                    host_dark,
                    self.dynamic_colours.palette.as_ref(),
                    is_symbol,
                    &mut text_color_opt,
                );
                #[cfg(exact_canvas_images)]
                if text_color_opt.is_none() && is_symbol {
                    text_color_opt = Some(self.default_on_surface_argb(dark));
                }
                #[cfg(not(exact_canvas_images))]
                let object_fit = 0u8;

                if let Some(ts) = style {
                    if ts.weight != 0 {
                        font_weight = ts.weight as u16;
                    }
                    text_align = match ts.alignment {
                        2 => 1,
                        3 | 6 => 2,
                        _ => 0,
                    };
                    #[cfg(exact_typography)]
                    {
                        text_flags = (ts.numeric & 1) as u8 | (u8::from(ts.slant != 0) << 1);
                        if cfg!(feature = "inline-text") {
                            text_flags |= ((ts.decoration & 3) as u8) << 2;
                        }
                        max_lines = crate::measure::line_limit(ts.whitespace, ts.clamp);
                        // Bit 7 without bit 6 announces a multiline limit after font_family.
                        text_flags |= match max_lines {
                            0 => 0,
                            1 if ts.clamp != 1 && ts.overflow == 0 => 0x40,
                            1 => 0xc0,
                            _ => 0x80,
                        };
                        font_family = ts.family.min(u32::from(u16::MAX)) as u16;
                    }
                }
                #[cfg(exact_native)]
                if let Some((ef, _)) = self.snapshot.row::<Effect>(id) {
                    opacity = ef.opacity;
                    if ef.interactive == 0 {
                        text_flags |= 1 << 5;
                    }
                }
                // Local boundaries only. Inheritance follows the live parent chain in the canvas.
                #[cfg(all(exact_native, exact_android_selection))]
                if let Some((selection, _)) = self.snapshot.row::<exact_scene::TextSelection>(id) {
                    // Alignment occupies bits 0..1, spacing bit 4, and local selection bits 5..6.
                    text_align |= if selection.enabled != 0 {
                        1 << 5
                    } else {
                        1 << 6
                    };
                }
                if text_color_opt.is_none()
                    && (n.kind == Kind::Text as u32 || crate::fields::field_surface(n.kind))
                {
                    text_color_opt = Some(self.default_on_surface_argb(dark));
                }
                let has_text_color = u8::from(text_color_opt.is_some());
                let text_color = text_color_opt.unwrap_or(0);

                push_u32(&mut buf, text_color);
                push_f32(&mut buf, font_size);
                push_u16(&mut buf, font_weight);
                push_f32(&mut buf, line_height);
                buf.push(text_align | (u8::from(spacing != 0.) << 4));
                // Bits 2 and 3 already encode inline text decoration.
                buf.push(text_flags | (has_text_color << 4));
                push_f32(&mut buf, opacity);
                buf.push(object_fit);
                push_u16(&mut buf, font_family);
                #[cfg(exact_typography)]
                if max_lines > 1 {
                    push_u32(&mut buf, max_lines);
                }
                if spacing != 0. {
                    push_f32(&mut buf, spacing);
                }
            }

            if mask & MASK_CLIP != 0 {
                let clip = self.snapshot.row::<ClipRect>(id);
                buf.push(u8::from(clip.is_some()));
                push_floats(
                    &mut buf,
                    clip.map_or([0.; 4], |(c, _)| [c.x, c.y, c.width, c.height]),
                );
            }

            if mask & MASK_SCROLL != 0 {
                let scroll = if let Some((lo, hi, _)) = feedback {
                    // Layout includes trailing padding and clips. Infer only an unreported axis.
                    let extent = self.snapshot.row::<exact_scene::ScrollExtent>(id);
                    let (w, h) = extent.map_or((0., 0.), |(e, _)| (e.width, e.height));
                    let (ew, eh) = if w > 0. && h > 0. {
                        (w, h)
                    } else {
                        let (x, y) = scroll_extent(&self.snapshot, &item.children, 0., 0.);
                        (if w > 0. { w } else { x }, if h > 0. { h } else { y })
                    };
                    [ew.max(n.width), eh.max(n.height), lo, hi]
                } else {
                    [0.0, 0.0, f32::INFINITY, f32::NEG_INFINITY]
                };
                push_floats(&mut buf, scroll);
            }

            if mask & MASK_CHILDREN != 0 {
                push_ids(&mut buf, &item.children);
            }

            if mask & MASK_TEXT_STR != 0 {
                push_str(&mut buf, row_text::<Text>(&self.snapshot, id));
            }

            if mask & MASK_META_STR != 0 {
                push_str(&mut buf, row_text::<Label>(&self.snapshot, id));
                let test_id = self.test_ids.get(&id).map_or("", String::as_str);
                push_str(&mut buf, test_id);
                #[cfg(exact_canvas_images)]
                let image_url = match self.snapshot.row::<ImageSource>(id) {
                    Some((src, s)) if src.kind == 2 => crate::symbols::encode_symbol(s)
                        .unwrap_or_else(|| format!("symbol:{s}"))
                        .into(),
                    // Only resolved symbols use the vector prefix. Escape a leading
                    // colon too so distinct invalid sources stay distinct.
                    Some((_, s))
                        if s.starts_with(crate::symbols::VECTOR_PREFIX) || s.starts_with(':') =>
                    {
                        format!(":{s}").into()
                    }
                    Some((_, s)) => std::borrow::Cow::Borrowed(s.as_str()),
                    None => "".into(),
                };
                #[cfg(not(exact_canvas_images))]
                let image_url = "";
                push_str(&mut buf, &image_url);
                #[cfg(exact_native)]
                push_str(&mut buf, row_text::<FieldHints>(&self.snapshot, id));
                #[cfg(not(exact_native))]
                push_str(&mut buf, "");
                crate::fields::encode_field_hints(
                    &mut buf,
                    &self.snapshot,
                    id,
                    dark,
                    false,
                    self.placeholder_role_argb(dark),
                );
            }
        }

        stacking::encode(&mut buf, &self.snapshot, node_entries);
        #[cfg(exact_native)]
        let patch = if whole { None } else { _rev };
        #[cfg(exact_native)]
        motion::encode_motion(&mut buf, &self.snapshot, patch, node_entries);
        #[cfg(exact_native)]
        let (gesture_updates, removed_gestures) =
            text_rows::<Gesture>(&self.snapshot, patch, node_entries);
        #[cfg(not(exact_native))]
        let (gesture_updates, removed_gestures) = ([], []);
        crate::gestures::encode_gesture_tail(
            &mut buf,
            whole,
            removed,
            &gesture_updates,
            &removed_gestures,
            &mut self.gesture_nodes,
            &mut self.prev_gesture_styles,
            &self.snapshot,
        );
        #[cfg(any(exact_back_fence, not(target_os = "android")))]
        if !self.snapshot.entries().is_empty() {
            #[cfg(not(exact_native))]
            let selected_orders = self.snapshot_selected_orders.clone();
            #[cfg(exact_native)]
            let selected_orders = None;
            let mut entry_rows = crate::entries_delta::extract_entries_with(
                &self.snapshot,
                &self.snapshot_col_rects,
                selected_orders,
                self.snapshot_back_top,
            );
            #[cfg(all(exact_native, exact_dialogs))]
            for r in &mut entry_rows {
                if r.node_id != 0 && self.dialogs.hidden_roots.contains(&r.node_id) {
                    r.is_back_top = false;
                }
            }
            #[cfg(exact_native)]
            if let Some(top) = entry_rows.iter_mut().find(|r| r.is_back_top) {
                top.back_guarded = self.snapshot_back_guarded;
            }
            #[cfg(exact_native)]
            let tabbed = self
                .snapshot
                .entries()
                .iter()
                .any(|(e, _)| e.stack().is_some());
            #[cfg(not(exact_native))]
            let tabbed = self.snapshot_selected_orders.is_some();
            crate::entries_delta::mark_back_incoming(
                &mut entry_rows,
                &self.snapshot_back_popped,
                &self.snapshot_col_rects,
                tabbed,
            );
            #[cfg(all(exact_native, exact_dialogs))]
            for r in &mut entry_rows {
                if r.node_id != 0 && self.dialogs.hidden_roots.contains(&r.node_id) {
                    r.is_back_incoming = false;
                }
            }
            crate::entries_delta::encode_entries_tail(&mut buf, &entry_rows);
        }
        if !valued_entries.is_empty() {
            push_u32(&mut buf, AX_VALUE_TAIL_MAGIC);
            push_u32(&mut buf, valued_entries.len() as u32);
            for (id, val) in valued_entries {
                push_u32(&mut buf, id);
                push_u32(&mut buf, val);
            }
        }
        #[cfg(all(feature = "tier2-text", exact_tier2_text))]
        crate::tier2_text::encode_glyph_lines_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            &self.engine,
            &node_entries,
            &mut self.tier2_delta,
        );
        #[cfg(all(exact_native, exact_video))]
        crate::video::encode_video_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            &node_entries,
            &mut self.live_videos,
        );
        #[cfg(exact_vectors)]
        crate::vectors::encode_vector_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            node_entries,
            host_dark,
            ignore_colour_scope,
            &mut self.live_vectors,
        );
        #[cfg(all(exact_native, exact_transforms))]
        crate::transforms::encode_transform_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            node_entries,
            &mut self.live_transforms,
        );
        #[cfg(all(exact_native, exact_dialogs))]
        crate::dialogs::encode_dialog_tail(
            &mut buf,
            whole,
            &self.snapshot,
            &self.test_ids,
            &mut self.dialogs,
        );
        #[cfg(exact_list_reveals)]
        if !self.reveals.is_empty() {
            use exact_core_engine::{HostCommand as Command, RevealPosition::*};
            push_u32(&mut buf, 0x4558_5256); // EXRV
            push_u32(&mut buf, self.reveals.len() as u32);
            for command in self.reveals.drain(..) {
                let words = match command {
                    Command::RevealInsets(id, edges) => {
                        let [t, r, b, l] = edges.map(|v| v as u32);
                        [id, 0, t, r, b, l]
                    }
                    Command::Reveal(
                        id,
                        Align {
                            block,
                            inline,
                            smooth,
                        },
                    ) => [id, 1, block.into(), inline.into(), smooth.into(), 0],
                    Command::Reveal(id, Offset(bits)) => [id, 2, bits, 0, 0, 0],
                    _ => unreachable!("only list reveals enter this tail"),
                };
                buf.extend(words.into_iter().flat_map(u32::to_le_bytes));
            }
        }
        #[cfg(all(exact_native, exact_native_views))]
        {
            let live_set_changed = crate::native_views::encode_native_views_tail(
                &mut buf,
                whole,
                _rev,
                &self.snapshot,
                node_entries,
                &mut self.live_native_views,
            );
            if self.live_native_views.is_empty() {
                self.live_native_view_flags.clear();
            } else {
                let nv_flags_need_refresh = whole
                    || live_set_changed
                    || self.live_native_view_flags.is_empty()
                    || _rev.is_some_and(|r| {
                        crate::native_views::rev_touches_native_view_paths(
                            &self.snapshot,
                            &self.live_native_views,
                            &self.live_native_view_flags,
                            r,
                        )
                    });
                if nv_flags_need_refresh {
                    crate::native_views::record_native_view_path_flags(
                        &self.snapshot,
                        &self.cover_roots,
                        &self.live_native_views,
                        &mut self.live_native_view_flags,
                    );
                }
            }
        }

        #[cfg(all(exact_native, exact_android_keyframes))]
        {
            // The scene owns the EXKA payload. No animation list is parsed on a frame.
            let (updates, clears) =
                text_rows::<exact_scene::KeyframeAnim>(&self.snapshot, patch, node_entries);
            if !updates.is_empty() || !clears.is_empty() {
                buf.extend_from_slice(&exact_scene::motion::WIRE_MAGIC);
                push_u32(&mut buf, (updates.len() + clears.len()) as u32);
                for (id, list) in updates
                    .into_iter()
                    .chain(clears.into_iter().map(|id| (id, "")))
                {
                    push_u32(&mut buf, id);
                    push_str(&mut buf, list);
                }
            }
        }
        #[cfg(exact_android_border_patterns)]
        if !patterns.is_empty() {
            buf.extend_from_slice(b"EXBP");
            push_u32(&mut buf, patterns.len() as u32);
            for word in patterns.into_iter().flatten() {
                push_u32(&mut buf, word);
            }
        }
        #[cfg(all(exact_native, exact_android_press))]
        if !presses.is_empty() {
            buf.extend_from_slice(b"EXPF");
            push_u32(&mut buf, presses.len() as u32);
            for word in presses.into_iter().flatten() {
                push_u32(&mut buf, word);
            }
        }
        #[cfg(all(exact_native, exact_android_refresh))]
        {
            use exact_scene::Refresh;

            // Renewal can keep the same id, generation and side row. Replay it after
            // Kotlin retires the old owner. A removed node needs no explicit clear.
            let snapshot = &self.snapshot;
            let ids = &mut self.changed_refresh;
            ids.clear();
            if whole {
                ids.extend(snapshot.rows::<Refresh>().values().map(|(row, _)| row.node));
            } else if let Some(rev) = _rev {
                ids.extend(rev.refreshes.iter().map(|r| r.node));
                ids.extend(node_entries.iter().filter_map(|&(id, mask)| {
                    (mask == MASK_ALL && snapshot.row::<Refresh>(id).is_some()).then_some(id)
                }));
                for r in &rev.removals {
                    let id = r.key as u32;
                    if r.table == Table::Refresh as u32 && self.prev_quiet.contains_key(&id) {
                        ids.insert(id);
                    }
                }
            }
            if !ids.is_empty() {
                buf.extend_from_slice(b"EXRF");
                push_u32(&mut buf, ids.len() as u32);
                for &id in ids.iter() {
                    let node = &snapshot.item(id).expect("live refresh owner").node;
                    let flags = snapshot.row::<Refresh>(id).map_or(0, |(r, _)| r.flags);
                    for word in [id, node.generation, flags] {
                        push_u32(&mut buf, word);
                    }
                }
            }
        }
        #[cfg(all(exact_android_reveals, not(exact_list_reveals)))]
        self.encode_element_reveals(&mut buf);
        self.delta_buf = buf;
    }
}

/// On a patch, changed side rows precede full nodes (including renewed owners).
/// A whole carries just the live nonempty rows, in the order of the node stream.
#[cfg(exact_native)]
fn text_rows<'a, R: exact_scene::Side + 'a>(
    snapshot: &'a Snapshot,
    patch: Option<&Revision>,
    nodes: &[(u32, u8)],
) -> (Vec<(u32, &'a str)>, Vec<u32>) {
    let (mut updates, mut clears) = (Vec::new(), Vec::new());
    let mut changed = BTreeSet::new();
    if let Some(rev) = patch {
        for row in R::rows(rev) {
            let id = row.key() as u32;
            if changed.insert(id) {
                if let Some((_, text)) = snapshot.row::<R>(id) {
                    updates.push((id, text.as_str()));
                }
            }
        }
        for r in &rev.removals {
            let id = r.key as u32;
            if r.table == R::TABLE as u32 && snapshot.row::<R>(id).is_none() {
                clears.push(id);
            }
        }
    }
    for &(id, mask) in nodes {
        if mask == MASK_ALL && !changed.contains(&id) {
            if let Some((_, spec)) = snapshot.row::<R>(id) {
                if !spec.is_empty() {
                    updates.push((id, spec.as_str()));
                }
            }
        }
    }
    (updates, clears)
}

fn scroll_extent(snap: &Snapshot, ids: &[u32], ox: f32, oy: f32) -> (f32, f32) {
    let mut mw = 0.0f32;
    let mut mh = 0.0f32;
    for &id in ids {
        let Some(item) = snap.item(id) else {
            continue;
        };
        let x = ox + item.node.x;
        let y = oy + item.node.y;
        mw = mw.max(x + item.node.width);
        mh = mh.max(y + item.node.height);
        if item.node.flags & flag::SCROLLS == 0 && !item.children.is_empty() {
            let (iw, ih) = scroll_extent(snap, &item.children, x, y);
            mw = mw.max(iw);
            mh = mh.max(ih);
        }
    }
    (mw, mh)
}

#[inline]
pub fn wire_role(role: Role) -> u8 {
    role as u8
}

#[inline]
pub(crate) fn rgba_to_argb(rgba: u32) -> u32 {
    rgba.rotate_right(8)
}

#[inline]
fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_ids(buf: &mut Vec<u8>, ids: &[u32]) {
    push_u32(buf, ids.len() as u32);
    for &id in ids {
        push_u32(buf, id);
    }
}

#[inline]
fn push_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_floats<const N: usize>(buf: &mut Vec<u8>, values: [f32; N]) {
    for value in values {
        push_f32(buf, value);
    }
}

#[inline]
fn push_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    push_u32(buf, bytes.len() as u32);
    buf.extend_from_slice(bytes);
}
