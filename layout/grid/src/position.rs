use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

type U = LayoutUnit;
const ZERO: U = U::ZERO;

/// Recover the positioned grid areas and static alignments for a later
/// anchor query (CSS Grid 2 §10). Keep every item on explicit tracks.
/// An implicit row can take its height from a label and change the size
/// of an anchor stretched across that row.
/// A grid with only in-flow items can still supply an anchor outside it.
pub fn fixed_positioned_areas(
    tree: &dyn LayoutTree,
    grid: &Fragment,
) -> Option<BTreeMap<NodeKey, OutOfFlow>> {
    let style = tree.style(grid.node);
    if style.display != Display::Grid
        || style.position != Position::Relative
        || style.writing != Writing::default()
        || style.grid_container.auto_repeat != [None, None]
        || style.grid_container.projected_subgrid
        || style.overflow != [Overflow::Visible; 2]
        || style.absolute_clearance != LayoutSides::default()
    {
        return None;
    }
    let tracks = [&style.grid.columns, &style.grid.rows];
    let align = [style.justify_content.into(), style.align_content.into()];
    let axis = |i: usize| AxisSizing::fixed(tracks[i], style.gap[i], align[i], tree.calc_table());
    let axes = [axis(0)?, axis(1)?];
    let origin = [
        grid.border.left + grid.padding.left,
        grid.border.top + grid.padding.top,
    ];
    let mut areas = BTreeMap::new();
    let mut cells = tracks[0].len() * tracks[1].len();
    let mut children = BoxChildren::new(grid.node);
    for child in core::iter::from_fn(|| children.step(tree)).flatten() {
        let item = tree.style(child);
        if item.position == Position::Fixed {
            continue;
        }
        let lines = item.grid_item.placement;
        if item.position != Position::Absolute {
            if lines != [[GridLine::Auto; 2]; 2] {
                return None;
            }
            cells = cells.checked_sub(1)?;
            continue;
        }
        let span = |i: usize| {
            if lines[i].contains(&GridLine::Auto) {
                return None;
            }
            let (first, count) = placement::placement(lines[i], tracks[i].len() as i64);
            let first = first?;
            let low = axes[i].positioned_edge(first, true)? + origin[i];
            let high = axes[i].positioned_edge(first + count, false)? + origin[i];
            Some((low, high - low))
        };
        let (x, width) = span(0)?;
        let (y, height) = span(1)?;
        areas.insert(
            child,
            grid_static_entry(
                child,
                style.writing,
                LayoutPoint { x, y },
                LayoutSize { width, height },
                [0, 1].map(|axis| static_alignment(style, item, axis)),
            ),
        );
    }
    Some(areas)
}

fn static_alignment(parent: &BoxStyle, child: &BoxStyle, axis: usize) -> (AlignSelf, bool) {
    let (align, safe) = item_alignment(parent, child, axis);
    // As in Chromium, only the box's own alignment is safe here.
    let own = abspos_self_alignment(child, axis) != GridAlignment::default();
    (align, safe && own)
}

fn grid_static_entry(
    node: NodeKey,
    writing: Writing,
    static_position: LayoutPoint,
    size: LayoutSize,
    alignment: [(AlignSelf, bool); 2],
) -> OutOfFlow {
    let inline = usize::from(writing.mode.is_vertical());
    let reversed = writing.reversed_physical_axes();
    let align = [0, 1].map(|physical| match alignment[physical ^ inline] {
        (AlignSelf::End | AlignSelf::FlexEnd | AlignSelf::LastBaseline, false) => {
            StaticAlignment::SpaceEnd
        }
        (AlignSelf::End | AlignSelf::FlexEnd | AlignSelf::LastBaseline, true) => {
            StaticAlignment::SafeSpaceEnd
        }
        (AlignSelf::Center, false) => StaticAlignment::SpaceCenter,
        (AlignSelf::Center, true) => StaticAlignment::SafeSpaceCenter,
        (AlignSelf::Start | AlignSelf::FlexStart, true) => StaticAlignment::SafeSpaceStart,
        _ if reversed[physical] => StaticAlignment::Far,
        _ => StaticAlignment::Near,
    });
    OutOfFlow {
        node,
        static_position,
        static_writing: writing,
        static_rect: Some(StaticPositionRect { size, align }),
        containing_block: None,
    }
}

#[derive(Clone, Copy)]
struct Axis {
    bounds: U,
    origin: U,
    /// The space between the positioned grid area and the grid's padding edges.
    beyond: [U; 2],
    inset: [Option<U>; 2],
    margin: [Option<U>; 2],
    static_start: U,
    static_size: U,
    align: AlignSelf,
    safe: bool,
    /// The alignment as the style gives it.
    authored: GridAlignment,
    start_is_child_end: bool,
    /// Whether a scroll container's content is scrolled to past its start edge.
    scrolls: Option<bool>,
}

impl Axis {
    fn available(self) -> U {
        let [start, end] = self.inset.map(Option::unwrap_or_default);
        inset_modified_axis(self.bounds, start, end, false).1
    }

    fn offset(self, axis: usize, extent: U) -> U {
        let before = self.margin[0].unwrap_or_default();
        let after = self.margin[1].unwrap_or_default();
        match self.inset {
            [Some(lo), Some(_)] => {
                let free = self.available() - before - after - extent;
                let shift = match self.margin {
                    [None, None] if axis == 1 || free >= ZERO => {
                        abspos_margin_share(free, self.start_is_child_end)
                    }
                    [None, None] | [Some(_), None] => ZERO,
                    [None, Some(_)] => free,
                    [Some(_), Some(_)] => {
                        let shift = match self.align {
                            _ if self.safe && free < ZERO => return self.origin + lo + before,
                            AlignSelf::End | AlignSelf::FlexEnd | AlignSelf::LastBaseline => free,
                            AlignSelf::Center => U::from_raw(free.raw() / 2),
                            _ => ZERO,
                        };
                        let hi = self.bounds - lo - self.available();
                        let outside = [lo + self.beyond[0], hi + self.beyond[1]];
                        abspos_overflow_shift(
                            self.authored,
                            shift,
                            free,
                            outside,
                            false,
                            self.scrolls,
                        )
                    }
                };
                self.origin + lo + before + shift
            }
            [Some(lo), None] => self.origin + lo + before,
            [None, Some(hi)] => self.origin + self.bounds - hi - extent - after,
            // The containing block resolves a static position
            // (`Positioned::offset`).
            [None, None] => self.static_start,
        }
    }
}

pub(crate) struct Positioned {
    pub node: NodeKey,
    pub fit: PositionedFit,
    axes: [Axis; 2],
    writing: Writing,
    parent_size: [U; 2],
    parent_offset: LayoutPoint,
    physical_margins: LayoutSides,
    inherited: Option<OutOfFlow>,
    /// The containing block a static position is resolved in: a forwarded
    /// entry's, or the padding box or positioned grid area of this grid.
    containing: PositioningContainer,
}

impl Positioned {
    pub fn new(
        ctx: &StepContext<'_>,
        parent: &BoxGeometry,
        size: [U; 2],
        node: NodeKey,
        inherited: Option<OutOfFlow>,
        establishes: bool,
        track_edges: [[Option<U>; 2]; 2],
    ) -> Result<Self, UnitDiagnostic> {
        let container = ctx.tree.style(ctx.node);
        let style = ctx.tree.style(node);
        let calc = ctx.tree.calc_table();
        let cb = inherited.and_then(|entry| entry.containing_block);
        let (writing, size, parent_offset, borders) = if let Some(cb) = cb {
            let r = cb.padding_box;
            (
                cb.writing,
                logical_size(
                    cb.writing,
                    LayoutSize {
                        width: r.width,
                        height: r.height,
                    },
                ),
                LayoutPoint { x: r.x, y: r.y },
                [[ZERO; 2]; 2],
            )
        } else {
            (
                parent.writing,
                size,
                LayoutPoint::default(),
                logical_sides(parent.writing, parent.border),
            )
        };
        let cl_sides = if cb.is_some() {
            LayoutSides::default()
        } else {
            container.absolute_clearance
        };
        let cl_logical = logical_sides(writing, cl_sides);
        let outer = [0, 1].map(|a| {
            let start = borders[a][0] + cl_logical[a][0];
            [start, size[a] - borders[a][1] - cl_logical[a][1]]
        });
        let origins = [0, 1].map(|a| track_edges[a][0].unwrap_or(outer[a][0]));
        let ends = [0, 1].map(|a| track_edges[a][1].unwrap_or(outer[a][1]));
        let bounds = [0, 1].map(|a| (ends[a] - origins[a]).max(ZERO));
        let physical = physical_size(writing, bounds);
        let area = physical_offset(writing, size, bounds, origins.map(|o| i64::from(o.raw())));
        let containing = PositioningContainer {
            padding_box: LayoutRect {
                x: area.x + parent_offset.x,
                y: area.y + parent_offset.y,
                width: physical.width,
                height: physical.height,
            },
            writing,
            scrolls: cb.map_or_else(|| container.scrolls_to_low_edge(), |cb| cb.scrolls),
        };
        // An explicit grid line replaces the padding edge on that side.
        let mut clearance = [ZERO; 4];
        if style.positioned_flags != 0 && writing.mode == WritingMode::HorizontalTb {
            for axis in 0..2 {
                for (edge, side) in writing.logical_sides(axis).into_iter().enumerate() {
                    if track_edges[axis][edge].is_none() {
                        clearance[side] = cl_logical[axis][edge];
                    }
                }
            }
        }
        let phys_insets = style.positioned_insets(containing.padding_box, clearance, calc)?;
        let inset = logical_edges(writing, phys_insets);
        let orthogonal = writing.mode.is_vertical() != style.writing.mode.is_vertical();
        let inline_basis = bounds[usize::from(orthogonal)];
        let margins = style.positioned_margins(bounds[0], inline_basis, calc)?;
        let physical_margins = physical_sides(margins.placement.map(Option::unwrap_or_default));
        let margin = logical_edges(writing, margins.placement);
        let sizing = logical_edges(writing, margins.sizing);
        let axes = core::array::from_fn(|axis| {
            let (align, safe) = if inset[axis] == [None; 2] && inherited.is_none() {
                static_alignment(container, style, axis)
            } else {
                resolve_alignment(
                    abspos_self_alignment(style, axis),
                    axis,
                    writing,
                    style.writing,
                )
            };
            // CSS Position 3 §3.5.2: a grid that establishes the containing
            // block also supplies the positioned grid area's static rectangle.
            let static_grid_area = establishes && inherited.is_none();
            let physical = axis ^ usize::from(writing.mode.is_vertical());
            Axis {
                scrolls: containing
                    .scrolls
                    .map(|low| low[physical] != writing.reversed_physical_axes()[physical]),
                start_is_child_end: writing.reversed_physical_axes()[physical]
                    != style.writing.reversed_physical_axes()[physical],
                bounds: bounds[axis],
                origin: origins[axis],
                beyond: [origins[axis] - outer[axis][0], outer[axis][1] - ends[axis]],
                inset: inset[axis],
                margin: margin[axis],
                static_start: if static_grid_area {
                    origins[axis]
                } else {
                    parent.start[axis]
                },
                static_size: if static_grid_area {
                    bounds[axis]
                } else {
                    size[axis] - parent.edges[axis]
                },
                align,
                safe,
                authored: abspos_self_alignment(style, axis),
            }
        });
        let space = ConstraintSpace {
            writing: style.writing,
            orthogonal_flow: orthogonal,
            percent_basis: [0, 1].map(|axis| Some(bounds[axis ^ usize::from(orthogonal)])),
            env: parent.env,
            new_formatting_context: true,
            ..Default::default()
        };
        let offers = core::array::from_fn(|child_axis| {
            let grid_axis = child_axis ^ usize::from(orthogonal);
            let a = axes[grid_axis];
            let mut available = a.available();
            if let Some(entry) = inherited.filter(|_| a.inset == [None; 2]) {
                // A forwarded box with both insets automatic fits the space
                // its static position, or its static rectangle, leaves in
                // the containing block (CSS Position 3 §4, CSS Flexbox 1 §4.1).
                let physical_axis = grid_axis ^ usize::from(writing.mode.is_vertical());
                let r = containing.padding_box;
                let (origin, bound) = [(r.x, r.width), (r.y, r.height)][physical_axis];
                available = entry.static_offer(physical_axis, origin, bound);
            }
            PositionedAxis::new(
                available,
                sizing[grid_axis],
                !a.inset.contains(&None),
                abspos_self_alignment(style, grid_axis),
            )
        });
        Ok(Self {
            node,
            fit: space.size_positioned(style, offers, calc)?,
            axes,
            writing,
            parent_size: size,
            parent_offset,
            physical_margins,
            inherited,
            containing,
        })
    }

    /// The static position another box resolves: the static rectangle and
    /// the child's alignment in each axis. A centred or end position is
    /// left to that box, which knows the space it leaves around the
    /// rectangle, and so is a safe start, which that box holds at the start
    /// of the space when the child overflows it; any other start position
    /// is the rectangle's start edge.
    pub fn static_entry(&self) -> OutOfFlow {
        let size = self.axes.map(|a| a.static_size);
        let start = self.axes.map(|a| i64::from(a.static_start.raw()));
        grid_static_entry(
            self.node,
            self.writing,
            physical_offset(self.writing, self.parent_size, size, start),
            physical_size(self.writing, size),
            self.axes.map(|a| (a.align, a.safe)),
        )
    }

    pub fn offset(&self, physical: LayoutSize) -> LayoutPoint {
        let size = logical_size(self.writing, physical);
        let offset =
            core::array::from_fn(|axis| i64::from(self.axes[axis].offset(axis, size[axis]).raw()));
        let mut p = physical_offset(self.writing, self.parent_size, size, offset);
        p.x = p.x + self.parent_offset.x;
        p.y = p.y + self.parent_offset.y;
        // A static position is resolved in the containing block by one rule
        // (`OutOfFlow::static_offset`), whichever box exported it: this
        // grid's own child states its entry here.
        let entry = self.inherited.unwrap_or_else(|| self.static_entry());
        let inline = usize::from(self.writing.mode != WritingMode::HorizontalTb);
        let margins = self.physical_margins;
        for (axis, a) in self.axes.iter().enumerate() {
            if a.inset == [None; 2] {
                if axis ^ inline == 0 {
                    p.x = entry.static_offset(0, physical.width, margins, self.containing);
                } else {
                    p.y = entry.static_offset(1, physical.height, margins, self.containing);
                }
            }
        }
        p
    }
}
