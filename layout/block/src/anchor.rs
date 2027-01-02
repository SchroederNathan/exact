//! Named anchor queries in unfragmented layouts (CSS Anchor Positioning 1 §§2.3, 3.2, 5.1).
use super::PositionedBox;
use alloc::{collections::BTreeMap, vec};
use exact_layout::*;

/// Physical, containing-block logical or querying-box logical dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorAxis {
    Width,
    Height,
    Inline,
    Block,
    SelfInline,
    SelfBlock,
}

/// Physical sides in the order of `BoxStyle::inset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsetEdge {
    Top,
    Right,
    Bottom,
    Left,
}

impl InsetEdge {
    fn axis(self) -> usize {
        usize::from(matches!(self, Self::Top | Self::Bottom))
    }

    fn high(self) -> bool {
        matches!(self, Self::Right | Self::Bottom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorSide {
    Edge(InsetEdge),
    Center,
    /// From logical start to end in the containing block.
    Percentage(AuthoredPercentage),
}

struct Geometry {
    origin: [LayoutSum; 2],
    size: LayoutSize,
}

struct Block {
    order: usize,
    /// The parent for a box in flow, or the absolute containing block.
    container: Option<NodeKey>,
    absolute: bool,
    unmapped_effect: bool,
    geometry: Option<Geometry>,
}

impl Block {
    fn geometry(&self) -> Result<&Geometry, &'static str> {
        self.geometry.as_ref().ok_or("missing anchor fragment")
    }
}

/// Whether the static position is the right or bottom margin edge.
/// With two automatic insets that edge can lie outside the containing
/// block (CSS Position 3 §4). A line's bidi level, centering or a safe
/// shift can hide the edge in the final placement.
fn static_high_edge(
    child: &BoxStyle,
    parent: &BoxStyle,
    axis: usize,
) -> Result<bool, &'static str> {
    let writing = parent.writing;
    let reversed = writing.reversed_physical_axes()[axis];
    if child.hypothetical_inline {
        // An inline takes its block position from the line, even with align-self: end.
        if axis == usize::from(writing.mode.is_vertical()) {
            return Err("position try static alignment");
        }
        return Ok(reversed);
    }
    match super::flow::static_alignment(child, parent).map(|align| align[axis]) {
        None => Ok(reversed),
        Some(StaticAlignment::Near) => Ok(false),
        Some(StaticAlignment::Far) => Ok(true),
        Some(StaticAlignment::SpaceEnd) => Ok(!reversed),
        _ => Err("position try static alignment"),
    }
}

/// The scope of one layout. Resolve independent queries together, then lay out
/// the changed absolute boxes. Rebuild the scope after a change to an anchor.
///
/// Supply all boxes with the queried name. Chromium 156 takes the last
/// eligible box in tree order even when the draft prefers an ancestor
/// (LLP 1186.000 S8.2). A missing anchor leaves the declaration to its
/// fallback or the invalid-at-computed-value rule.
pub struct AnchorSizes<'a> {
    tree: &'a dyn LayoutTree,
    blocks: BTreeMap<NodeKey, Block>,
    grid_areas: BTreeMap<NodeKey, OutOfFlow>,
}

impl<'a> AnchorSizes<'a> {
    pub fn from_layout<T: LayoutTree>(job: &'a LayoutJob<T>) -> Result<Self, &'static str> {
        Self::from_layout_with_grids(job, |_, _| None)
    }

    /// A grid solver can supply positioned areas keyed by absolute child.
    /// Each static rectangle spans the area relative to the grid's border
    /// box, with the alignment used for two automatic insets. Return `None`
    /// for a grid whose areas cannot be recovered from this layout.
    pub fn from_layout_with_grids<T: LayoutTree>(
        job: &'a LayoutJob<T>,
        areas: impl Fn(&dyn LayoutTree, &Fragment) -> Option<BTreeMap<NodeKey, OutOfFlow>>,
    ) -> Result<Self, &'static str> {
        let root = job.accepted_root().ok_or("anchor layout root")?;
        let tree = job.tree();
        let mut blocks = BTreeMap::new();
        // Hoisted absolute children can be placed in a different order from
        // the source. Only the source tree determines which name wins.
        let root_node = job.arena().borrow(root).node;
        if !tree.contains(root_node) || tree.parent(root_node).is_some() {
            return Err("anchor layout root");
        }
        let mut pending = vec![(root_node, None)];
        while let Some((node, absolute_container)) = pending.pop() {
            let style = tree.style(node);
            if style.display == Display::None {
                continue;
            }
            let atomic_leaf = style.display == Display::InlineBlock
                && style.position == Position::Static
                && tree.children(node).is_empty();
            if !(matches!(
                style.display,
                Display::Block | Display::FlowRoot | Display::Grid
            ) || atomic_leaf)
                || !matches!(
                    style.position,
                    Position::Static | Position::Relative | Position::Absolute
                )
                || style.establishes_columns()
                || style.size_containment().is_some()
            {
                return Err("anchor block flow");
            }
            let absolute = style.position == Position::Absolute;
            let container = if absolute {
                absolute_container
            } else {
                tree.parent(node)
            };
            blocks.insert(
                node,
                Block {
                    order: blocks.len(),
                    container,
                    absolute,
                    unmapped_effect: style.contains_fixed,
                    geometry: None,
                },
            );
            let next = if style.contains_positioned(Position::Absolute) {
                Some(node)
            } else {
                absolute_container
            };
            pending.extend(tree.children(node).iter().rev().map(|&child| (child, next)));
        }

        // Follow relative shifts and hoisted boxes. Keep page origins in
        // LayoutSum and convert only the final inset to LayoutUnit.
        let mut grid_areas = BTreeMap::new();
        let mut fragments = vec![(root, [LayoutSum::ZERO; 2])];
        while let Some((id, origin)) = fragments.pop() {
            let fragment = job.arena().borrow(id);
            let block = blocks
                .get_mut(&fragment.node)
                .ok_or("anchor block fragment")?;
            if fragment.key.1 != tree.epoch(fragment.node) {
                return Err("stale anchor fragment");
            }
            if fragment.index != 0 || fragment.break_token.is_some() || block.geometry.is_some() {
                return Err("fragmented anchor box");
            }
            if tree.style(fragment.node).display == Display::Grid {
                grid_areas.extend(areas(tree, &fragment).ok_or("anchor grid area")?);
            }
            block.geometry = Some(Geometry {
                origin,
                size: fragment.size,
            });
            fragments.extend(fragment.children.iter().map(|c| {
                let x = origin[0].add_unit(c.offset.x);
                let y = origin[1].add_unit(c.offset.y);
                (job.published_child(c.fragment), [x, y])
            }));
        }
        if blocks.values().any(|block| block.geometry.is_none()) {
            return Err("missing anchor fragment");
        }
        Ok(Self {
            tree,
            blocks,
            grid_areas,
        })
    }

    /// Supply only boxes whose complete effect is known to be an identity
    /// transform. They still contain fixed descendants. Every other fixed
    /// containing block on the path requires a coordinate mapping.
    pub fn with_identity_transforms(
        mut self,
        nodes: impl IntoIterator<Item = NodeKey>,
    ) -> Result<Self, &'static str> {
        for node in nodes {
            let block = self.blocks.get_mut(&node).ok_or("anchor transform")?;
            if !self.tree.style(node).contains_fixed {
                return Err("anchor transform");
            }
            block.unmapped_effect = false;
        }
        Ok(self)
    }

    fn absolute(&self, target: NodeKey) -> Result<(&Block, NodeKey), &'static str> {
        let query = self.blocks.get(&target).ok_or("anchor target")?;
        let container = query
            .container
            .filter(|_| query.absolute)
            .ok_or("anchor containing block")?;
        Ok((query, container))
    }

    fn containing_area(
        &self,
        target: NodeKey,
        container: NodeKey,
    ) -> Result<(LayoutRect, Option<&OutOfFlow>), &'static str> {
        let parent = self.tree.style(container);
        if parent.display == Display::Grid {
            let entry = self.grid_areas.get(&target).ok_or("anchor grid area")?;
            let size = entry.static_rect.ok_or("anchor grid area")?.size;
            let area = LayoutRect {
                x: entry.static_position.x,
                y: entry.static_position.y,
                width: size.width,
                height: size.height,
            };
            return Ok((area, Some(entry)));
        }
        let area = PositionedBox::padding_box(
            parent.padding_edge_inset(),
            parent.absolute_clearance,
            self.blocks[&container].geometry()?.size,
        );
        Ok((area, None))
    }

    /// CSS Anchor Positioning 1 §6.5. Test a laid-out option's own margin
    /// box before correcting crossed insets to zero available space.
    /// With two automatic insets, use the static margin edge in block flow
    /// or the space left by grid alignment. The caller supplies independent
    /// options in order, with no scroll shift.
    pub fn fits_position_try(&self, target: NodeKey) -> Result<bool, &'static str> {
        let (query, container) = self.absolute(target)?;
        let cb = self.blocks[&container].geometry()?;
        let child = query.geometry()?;
        let parent = self.tree.style(container);
        if parent.is_scroll_container() {
            return Err("position try scroll container");
        }
        let cl = parent.absolute_clearance;
        let (rect, grid) = self.containing_area(target, container)?;
        let bounds = [rect.width, rect.height];
        let style = self.tree.style(target);
        let calc = self.tree.calc_table();
        let insets = style
            .positioned_insets(rect, [cl.top, cl.right, cl.bottom, cl.left], calc)
            .map_err(|_| "position try inset")?;
        let inline = |writing: Writing| bounds[usize::from(writing.mode.is_vertical())];
        let margins = style
            .positioned_margins(inline(parent.writing), inline(style.writing), calc)
            .map_err(|_| "position try margin")?
            .placement;
        let [Some(top), Some(right), Some(bottom), Some(left)] = margins else {
            return Err("position try margin");
        };
        let margins = [top, right, bottom, left];
        if margins.iter().any(|&m| m < LayoutUnit::ZERO) {
            return Err("position try margin");
        }
        for (axis, [lo, hi]) in [[3, 1], [0, 2]].into_iter().enumerate() {
            let offset = [rect.x, rect.y][axis];
            let origin = cb.origin[axis].add_unit(offset);
            let extent = [child.size.width, child.size.height][axis];
            let low = child.origin[axis].sub_unit(margins[lo]);
            let high = child.origin[axis].add_unit(extent).add_unit(margins[hi]);
            let far = origin.add_unit(bounds[axis]);
            let fits = match (insets[lo], insets[hi], grid) {
                (None, None, Some(entry)) => {
                    let (start, space) = entry.static_space(axis, offset, bounds[axis]);
                    let edge = cb.origin[axis].add_unit(start);
                    low >= edge && high <= edge.add_unit(space)
                }
                (None, None, None) => {
                    let exporter = self.tree.parent(target).ok_or("anchor containing block")?;
                    if static_high_edge(style, self.tree.style(exporter), axis)? {
                        low >= origin
                    } else {
                        high <= far
                    }
                }
                (start, end, _) => {
                    low >= origin.add_unit(start.unwrap_or_default())
                        && high <= far.sub_unit(end.unwrap_or_default())
                }
            };
            if !fits {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn lookup(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
    ) -> Result<Option<(NodeKey, &Geometry)>, &'static str> {
        let (query, container) = self.absolute(target)?;
        // At the shared containing block, an in-flow subtree is already
        // laid out. An absolute subtree must precede the query.
        let available = |node: &NodeKey| {
            let candidate = self.blocks.get(node)?;
            let mut block = candidate;
            let mut crosses_space = false;
            loop {
                crosses_space |= block.unmapped_effect;
                let parent = block.container?;
                if parent == container {
                    return (!block.absolute || block.order < query.order)
                        .then_some((candidate, crosses_space));
                }
                block = self.blocks.get(&parent)?;
            }
        };
        let Some((anchor, crosses_space)) = candidates
            .iter()
            .filter_map(available)
            .max_by_key(|(block, _)| block.order)
        else {
            return Ok(None);
        };
        // A fixed containing block can transform the anchor's border box.
        // Only the winner needs a mapping into the query's containing block.
        if crosses_space {
            return Err("anchor coordinate space");
        }
        Ok(Some((container, anchor.geometry()?)))
    }

    /// Resolve `anchor-size()` from all boxes with the queried name.
    pub fn resolve(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
        axis: AnchorAxis,
    ) -> Result<Option<LayoutUnit>, &'static str> {
        let Some((container, anchor)) = self.lookup(target, candidates)? else {
            return Ok(None);
        };
        let vertical = |node| self.tree.style(node).writing.mode.is_vertical();
        let height = match axis {
            AnchorAxis::Width => false,
            AnchorAxis::Height => true,
            AnchorAxis::Inline => vertical(container),
            AnchorAxis::Block => !vertical(container),
            AnchorAxis::SelfInline => vertical(target),
            AnchorAxis::SelfBlock => !vertical(target),
        };
        Ok(Some(if height {
            anchor.size.height
        } else {
            anchor.size.width
        }))
    }

    /// Resolve `anchor()` from the containing block edge to a point on
    /// the named border box. A missing anchor or a perpendicular side
    /// selects the declaration's fallback. The inset is already inside
    /// any host clearance, so the target must not credit it again.
    pub fn resolve_inset(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
        inset: InsetEdge,
        side: AnchorSide,
    ) -> Result<Option<LayoutUnit>, &'static str> {
        let Some((container, anchor)) = self.lookup(target, candidates)? else {
            return Ok(None);
        };
        let cb = self.blocks[&container].geometry()?;
        let axis = inset.axis();
        let style = self.tree.style(container);
        let length = [anchor.size.width, anchor.size.height][axis];
        let point_offset = |percentage| {
            let reversed = style.writing.reversed_physical_axes()[axis];
            anchor_offset(length, percentage, reversed).ok_or("anchor percentage")
        };
        let delta = match side {
            AnchorSide::Edge(edge) if edge.axis() != axis => return Ok(None),
            AnchorSide::Edge(edge) if edge.high() => LayoutSum::ZERO.add_unit(length),
            AnchorSide::Edge(_) => LayoutSum::ZERO,
            AnchorSide::Center => point_offset(None)?,
            AnchorSide::Percentage(percent) => point_offset(Some(percent))?,
        };
        let cl = style.absolute_clearance;
        if self.tree.style(target).positioned_flags & (1 << inset as usize) != 0
            && [cl.top, cl.right, cl.bottom, cl.left][inset as usize] > LayoutUnit::ZERO
        {
            return Err("anchor clearance");
        }
        let (rect, _) = self.containing_area(target, container)?;
        let low = cb.origin[axis].add_unit([rect.x, rect.y][axis]);
        let point = i128::from(anchor.origin[axis].raw()) + i128::from(delta.raw());
        let distance = if inset.high() {
            let high = low.add_unit([rect.width, rect.height][axis]);
            i128::from(high.raw()) - point
        } else {
            point - i128::from(low.raw())
        };
        let raw = i32::try_from(distance).map_err(|_| "anchor distance")?;
        Ok(Some(LayoutUnit::from_raw(raw)))
    }
}
