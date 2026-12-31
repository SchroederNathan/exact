//! `-exact-view-that-fits`: a box shows the first of its children, its versions, whose natural
//! width fits the box, or else the last one (LLP 1186.009).
//!
//! The width of the box comes from its first version, so no choice can change it. A version is
//! measured again only when something in it has changed.
use super::*;

/// How a version stands in the solvers' tree.
#[derive(Clone, Copy, PartialEq)]
enum Stand {
    /// By its own style.
    Shown,
    /// Without a box.
    Hidden,
    /// At its natural width.
    Measured,
}

#[derive(Clone, Copy)]
struct Version {
    stand: Stand,
    /// The natural width with the margins, in which a percentage is zero.
    width: LayoutUnit,
    /// The epoch of its contents when `width` was read, or `None` where it has to be read again.
    read: Option<Epoch>,
}

#[derive(Clone, Default)]
pub(super) struct Versions {
    /// Each box that chooses, and the natural width of its first version once that is known.
    boxes: BTreeMap<SlotId, Option<LayoutUnit>>,
    of: BTreeMap<SlotId, Version>,
}

impl Versions {
    pub(super) fn affects(&self, id: SlotId) -> bool {
        self.boxes.contains_key(&id) || self.of.contains_key(&id)
    }

    pub(super) fn forget(&mut self, id: SlotId) {
        self.boxes.remove(&id);
        self.of.remove(&id);
    }
}

impl CoreLayoutDriver {
    fn versions(&self) -> Option<&Versions> {
        self.observations.as_deref().map(|state| &state.versions)
    }

    fn versions_mut(&mut self) -> &mut Versions {
        &mut Rc::make_mut(self.observations.get_or_insert_with(Default::default)).versions
    }

    /// Whether the solvers' style of a box differs from the authored one because it chooses or is
    /// chosen among. `None` for a version that has no box.
    pub(super) fn stands_apart(&mut self, id: SlotId, style: &ComputedStyle) -> Option<bool> {
        let state = self.versions();
        let known = state.is_some_and(|state| state.boxes.contains_key(&id));
        let stand = state.and_then(|state| state.of.get(&id)).map(|v| v.stand);
        if known != style.view_that_fits() {
            let boxes = &mut self.versions_mut().boxes;
            if known {
                boxes.remove(&id);
            } else {
                boxes.insert(id, None);
            }
        }
        match stand {
            Some(Stand::Hidden) => None,
            stand => Some(style.view_that_fits() || stand == Some(Stand::Measured)),
        }
    }

    pub(super) fn stand_as_version(&self, id: SlotId, out: &mut BoxStyle) {
        let Some(state) = self.versions() else {
            return;
        };
        if let Some(Some(width)) = state.boxes.get(&id) {
            out.contain_width(*width);
            if out.min_size[0] == LengthValue::Auto {
                out.min_size[0] = LengthValue::Px(0.);
            }
        }
        if matches!(state.of.get(&id), Some(v) if v.stand == Stand::Measured) {
            let size = out.size[0];
            let content = [SizeKeyword::MinContent, SizeKeyword::MaxContent];
            let given = !size.is_auto()
                && !size.reads_basis(self.job.tree().calc_table())
                && (!matches!(size, LengthValue::Keyword(_))
                    || content.map(LengthValue::Keyword).contains(&size));
            if !given {
                out.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
            }
            // A percentage would be of the box, whose own width comes from this one. It counts as in
            // an intrinsic contribution (CSS Sizing 3 §5.2.1).
            let table = self.job.tree().calc_table();
            let none = |value: &mut LengthValue| {
                if value.reads_basis(table) {
                    *value = LengthValue::Auto;
                }
            };
            none(&mut out.min_size[0]);
            none(&mut out.max_size[0]);
            for value in &mut out.padding {
                if value.reads_basis(table) {
                    let zero = resolve_lengths([*value], [Some(LayoutUnit::ZERO)], table);
                    let px = zero.ok().and_then(|[px]| px).unwrap_or_default();
                    *value = LengthValue::Px(px.to_f64() as f32);
                }
            }
        }
    }

    /// The boxes that choose, a box before those inside it.
    fn choosing(&self) -> Vec<(SlotId, NodeKey)> {
        let Some(state) = self.versions() else {
            return Vec::new();
        };
        let boxes = state.boxes.keys();
        let mut boxes: Vec<_> = boxes
            .filter_map(|&id| {
                let depth = core::iter::successors(Some(id), |&id| self.parent_of(id)).count();
                Some((depth, id, self.key_of(id)?))
            })
            .collect();
        boxes.sort_unstable_by_key(|b| b.0);
        boxes.into_iter().map(|(_, id, key)| (id, key)).collect()
    }

    /// How many boxes that choose are inside one another at most.
    pub(super) fn choosing_depth(&self) -> usize {
        let Some(state) = self.versions() else {
            return 0;
        };
        let around = |&id: &SlotId| {
            core::iter::successors(Some(id), |&id| self.parent_of(id))
                .filter(|id| state.boxes.contains_key(id))
                .count()
        };
        state.boxes.keys().map(around).max().unwrap_or_default()
    }

    fn parent_of(&self, id: SlotId) -> Option<SlotId> {
        self.nodes.find(&slot_key(id))?.parent
    }

    /// The children of a box that it chooses among: those that neither the author nor the host has
    /// hidden and that are not laid out in the viewport.
    fn versions_of(&self, key: NodeKey) -> Vec<(SlotId, NodeKey)> {
        let children = self.job.tree().children(key).iter();
        children
            .filter_map(|&key| {
                let id = *self.key_to_slot.find(&key)?;
                let meta = self.nodes.find(&slot_key(id))?;
                let hidden = meta.style.display == exact_core::style_ir::Display::None
                    || self.covered.contains(&id);
                (!hidden && !meta.kind.is_top_layer()).then_some((id, key))
            })
            .collect()
    }

    fn stand(&mut self, id: SlotId, version: Version) -> Result<bool, CoreFault> {
        let old = self.versions_mut().of.insert(id, version);
        if old.map_or(Stand::Shown, |v| v.stand) == version.stand {
            return Ok(false);
        }
        self.restyle_slot(id)
    }

    /// Lets a child that is no longer a version stand by its own style.
    fn release_versions(&mut self) -> Result<(), CoreFault> {
        let Some(state) = self.versions().filter(|state| !state.of.is_empty()) else {
            return Ok(());
        };
        let boxes = self.choosing().into_iter();
        let current: BTreeSet<_> = boxes
            .flat_map(|(_, key)| self.versions_of(key))
            .map(|(id, _)| id)
            .collect();
        let gone = state.of.keys().copied().filter(|id| !current.contains(id));
        for id in gone.collect::<Vec<_>>() {
            self.versions_mut().of.remove(&id);
            self.restyle_slot(id)?;
        }
        Ok(())
    }

    /// Before a layout: let each version whose width is not known stand at its natural width.
    /// `edited` when there can be edits since the last one.
    pub(super) fn measure_versions(&mut self, edited: bool) -> Result<(), CoreFault> {
        if edited {
            self.release_versions()?;
        }
        for (_, key) in self.choosing() {
            let tree = self.job.tree();
            let mut around = core::iter::successors(Some(key), |&key| tree.parent(key));
            let laid_out = around.all(|key| tree.style(key).display != Display::None);
            let versions = self.versions_of(key);
            let last = versions.len().saturating_sub(1);
            for (i, (id, key)) in versions.into_iter().enumerate() {
                let held = self.versions().and_then(|state| state.of.get(&id)).copied();
                let mut version = held.unwrap_or(Version {
                    stand: if i == 0 { Stand::Shown } else { Stand::Hidden },
                    width: LayoutUnit::ZERO,
                    read: None,
                });
                if edited && version.read != Some(self.job.tree().epoch(key)) {
                    version.read = None;
                }
                if version.read.is_none() && laid_out && (i == 0 || i < last) {
                    version.stand = Stand::Measured;
                }
                if held.is_none_or(|v| (v.stand, v.read) != (version.stand, version.read)) {
                    self.stand(id, version)?;
                }
            }
        }
        Ok(())
    }

    /// After a layout: read the widths that it measured and choose. Whether the boxes have to be
    /// laid out again. `chosen` holds the choices of this flush. A later one only goes on to a
    /// further version, so that a box whose width follows its own height cannot alternate. With
    /// `settle` this is the last choice of the flush: a box that has not come to rest shows its last
    /// version.
    pub(super) fn choose_versions(
        &mut self,
        chosen: &mut BTreeMap<SlotId, usize>,
        settle: bool,
    ) -> Result<bool, CoreFault> {
        let mut changed = false;
        // Versions that stand at their natural widths are below one another, and their heights can
        // take room from a box. A choice made here does not bind the next one.
        let measuring = self.versions().is_some_and(|state| {
            let mut stands = state.of.values().map(|version| version.stand);
            stands.any(|stand| stand == Stand::Measured)
        });
        let mut outdated = BTreeSet::new();
        for (owner, key) in self.choosing().into_iter().rev() {
            if !matches!(self.nodes.find(&slot_key(owner)), Some(meta) if meta.participates) {
                continue;
            }
            let versions = self.versions_of(key);
            let last = versions.len().saturating_sub(1);
            let room = self.content_width(key);
            let mut waits = false;
            // The width of the box needs the first version, also where that is the last one.
            for &(id, key) in &versions[..last.max(1).min(versions.len())] {
                let state = self.versions();
                let Some(mut version) = state.and_then(|state| state.of.get(&id)).copied() else {
                    continue;
                };
                // A box inside has another width since this layout.
                if outdated.contains(&id) {
                    waits = true;
                    continue;
                }
                // Once for each measurement, so a width that follows the box's own ends here.
                if version.stand == Stand::Measured && version.read.is_none() {
                    version.width = self.natural_width(id, key)?;
                    version.read = Some(self.job.tree().epoch(key));
                    self.versions_mut().of.insert(id, version);
                }
            }
            if waits && !settle {
                continue;
            }
            let natural = versions.first().and_then(|v| self.width_of(v.0));
            if self.versions().and_then(|s| s.boxes.get(&owner)) != Some(&natural) {
                self.versions_mut().boxes.insert(owner, natural);
                self.restyle_slot(owner)?;
                self.measure_around(owner, &mut outdated);
                changed = true;
                waits = true;
            }
            // The versions of a box around this one can be at their natural width.
            waits |= self.in_measured(owner);
            if waits && !settle {
                continue;
            }
            let fits = |&(id, _): &(SlotId, NodeKey)| self.width_of(id).is_some_and(|w| w <= room);
            let first = versions[..last].iter().position(fits).unwrap_or(last);
            let held = chosen.get(&owner).copied().unwrap_or_default();
            let at = if settle && (waits || first > held) {
                last
            } else {
                first.max(held).min(last)
            };
            if !measuring {
                chosen.insert(owner, at);
            }
            for (i, &(id, _)) in versions.iter().enumerate() {
                let state = self.versions().and_then(|s| s.of.get(&id)).copied();
                let Some(mut version) = state else { continue };
                version.stand = if i == at { Stand::Shown } else { Stand::Hidden };
                changed |= self.stand(id, version)?;
            }
        }
        Ok(changed)
    }

    /// At the end of a flush: the layout has changed styles in the versions since it read them.
    pub(super) fn settle_versions(&mut self) {
        let Some(state) = self.versions() else {
            return;
        };
        let tree = self.job.tree();
        let read = |(&id, v): (&SlotId, &Version)| {
            let now = tree.epoch(self.key_of(id)?);
            (v.read.is_some() && v.read != Some(now)).then_some((id, now))
        };
        let read: Vec<_> = state.of.iter().filter_map(read).collect();
        for (id, now) in read {
            self.versions_mut().of.get_mut(&id).unwrap().read = Some(now);
        }
    }

    /// The versions around `owner`, from the inside.
    fn around(&self, owner: SlotId) -> impl Iterator<Item = (SlotId, Version)> + '_ {
        core::iter::successors(Some(owner), |&id| self.parent_of(id))
            .filter_map(|id| Some((id, *self.versions()?.of.get(&id)?)))
    }

    /// The versions around a box whose own width has changed have to be measured again.
    fn measure_around(&mut self, owner: SlotId, outdated: &mut BTreeSet<SlotId>) {
        let around: Vec<_> = self.around(owner).map(|(id, _)| id).collect();
        for id in around {
            self.versions_mut().of.get_mut(&id).unwrap().read = None;
            outdated.insert(id);
        }
    }

    fn width_of(&self, id: SlotId) -> Option<LayoutUnit> {
        Some(self.versions()?.of.get(&id)?.width)
    }

    fn in_measured(&self, owner: SlotId) -> bool {
        self.around(owner)
            .any(|(_, version)| version.stand == Stand::Measured)
    }

    fn content_width(&self, key: NodeKey) -> LayoutUnit {
        let border = self.job.tree().style(key).border;
        let fragment = self.job.accepted_fragment(key);
        fragment.map_or(LayoutUnit::ZERO, |id| {
            self.job.arena().with(id, |f| {
                f.size.width - f.padding.left - f.padding.right - border.left - border.right
            })
        })
    }

    fn natural_width(&self, id: SlotId, key: NodeKey) -> Result<LayoutUnit, CoreFault> {
        let tree = self.job.tree();
        let zero = [Some(LayoutUnit::ZERO); 4];
        let margins = resolve_lengths(tree.style(key).margin, zero, tree.calc_table())
            .map_err(|_| CoreFault::OutOfBounds)?;
        let size = self
            .nodes
            .find(&slot_key(id))
            .map_or(LayoutUnit::ZERO, |m| m.size.width);
        Ok(size + margins[1].unwrap_or_default() + margins[3].unwrap_or_default())
    }
}
