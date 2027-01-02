//! Which children the fast path can lay out.
use super::abs::abs_child_is_simple;
use super::images::image_child_is_simple;
use super::line::rises_over_ratio;
use super::support::{
    sized_by_ratio, ALLOW_BLOCK, ALLOW_GRID, ALLOW_LEAF, ALLOW_ORDER, ALLOW_TEXT,
};
use exact_layout::*;

/// Whether the box's own children pass `child_is_simple`.
const SIMPLE_CHILDREN_SLOT: u8 = 3;

/// Whether the box has children and none in flow, nor words of its own.
#[inline]
pub(super) fn block_has_only_abs_children(tree: &dyn LayoutTree, info: &NodeInfo<'_>) -> bool {
    !info.children.is_empty()
        && !info.has_text
        && info.children.iter().all(|&c| {
            let cs = tree.style(c);
            cs.display == Display::None || cs.position == Position::Absolute
        })
}

/// The solvers and leaves that the fast path can lay out children with, as `ALLOW_` flags.
#[inline(always)]
pub(super) fn allowed_solvers(cold: &mut ColdContext<'_>) -> u8 {
    (u8::from(cold.has_builtin(Solver::Block)) * ALLOW_BLOCK)
        | (u8::from(cold.has_builtin(Solver::Grid)) * ALLOW_GRID)
        | (u8::from(cold.has_builtin_leaf()) * ALLOW_LEAF)
        | (u8::from(cold.asks_generally()) * ALLOW_TEXT)
}

/// Whether the fast path can lay out a child, which can be out of flow.
#[inline(always)]
fn item_is_simple(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    ch: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    if info.style.position == Position::Absolute {
        abs_child_is_simple(tree, ch, info, allowed)
    } else {
        child_is_simple::<false>(tree, parent, a, ch, info, allowed)
    }
}

/// Whether the general solver can answer for the child, a text that no host measures, and its
/// style is one that a container can have here.
#[cold]
#[inline(never)]
fn text_child_is_simple(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    ch: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    allowed & ALLOW_TEXT != 0
        && info.has_text
        && !parent.uses_ratio()
        && child_is_simple::<true>(tree, parent, a, ch, info, allowed)
}

#[inline(always)]
fn child_is_simple<const TEXT: bool>(
    tree: &dyn LayoutTree,
    parent: &BoxStyle,
    a: usize,
    ch: NodeKey,
    cinfo: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    let cs = cinfo.style;
    let has_kids = TEXT || !cinfo.children.is_empty();
    let is_grid = matches!(cs.display, Display::Grid | Display::GridLanes);
    let empty_grid = cs.display == Display::Grid
        && !has_kids
        && !cinfo.has_leaf
        && !cs.is_scroll_container()
        && !cs.uses_ratio()
        && cs.grid.columns.is_empty()
        && cs.grid.rows.is_empty()
        && cs.grid_container.auto_repeat == [None, None]
        && !cs.grid_container.projected_subgrid
        && cs.gap[0].is_zero_px()
        && cs.gap[1].is_zero_px();
    let blockified_inline = cs.display == Display::Inline && !has_kids;
    if (!matches!(cs.display, Display::Block | Display::Flex)
        && !blockified_inline
        && !empty_grid
        && !(is_grid && has_kids))
        || !(cinfo.is_plain_item() || allowed & ALLOW_ORDER != 0 && cs.is_plain_once_ordered())
        || cinfo.has_text != TEXT
        || cinfo.deps.nan_lengths != 0
        || a == 0
            && cs.size[0].is_intrinsic_keyword()
            && cs.display != Display::Flex
            && !cinfo.has_leaf
        || match cs.alignment_in(parent) {
            AlignItems::Baseline => a == 1,
            alignment => alignment == AlignItems::LastBaseline,
        }
    {
        return false;
    }
    if has_kids {
        let abs_ratio_ok = a == 1
            && cs.display == Display::Flex
            && !cs.size[0].is_auto()
            && cs.size[1].is_auto()
            && cs.flex_basis.is_auto()
            && cs.min_size[1].is_auto()
            && cs.max_size[1].is_auto()
            && block_has_only_abs_children(tree, cinfo);
        if cinfo.has_leaf
            || (cs.uses_ratio()
                && !abs_ratio_ok
                && !sized_by_ratio(cs)
                && !(a == 1 && rises_over_ratio(cs)))
            || !(if matches!(cs.display, Display::Flex | Display::Block | Display::Grid) {
                cs.has_no_gutter()
            } else {
                non_scrolling_overflow(cs)
            })
            || (cs.flex_basis.is_auto()
                && cs.size[a].is_auto_or_intrinsic()
                && cs.flex_grow == 0.
                && a == 0
                && !(cs.min_size[0].is_auto() || matches!(cs.min_size[0], LengthValue::Px(_)))
                && !(cs.display == Display::Block && block_has_only_abs_children(tree, cinfo)))
        {
            return false;
        }
        match cs.display {
            Display::Flex => true,
            Display::Block | Display::Grid | Display::GridLanes => {
                let solver_ok = if cs.display == Display::Block {
                    (allowed & ALLOW_BLOCK) != 0
                } else {
                    (allowed & ALLOW_GRID) != 0
                };
                if !solver_ok {
                    return false;
                }
                let known_min = !cs.automatic_content_minimum(0);
                a == 1
                    || !cs.size[0].is_auto()
                    || !cs.flex_basis.is_auto()
                    || (cs.flex_grow >= 1. && cs.flex_shrink >= 1. && known_min)
                    || (cs.display != Display::GridLanes && cinfo.deps.calc[0] == 0)
                    || (cs.display == Display::Block && block_has_only_abs_children(tree, cinfo))
            }
            _ => false,
        }
    } else {
        simple_childless_box(tree, ch, cinfo, allowed)
    }
}

#[inline(always)]
pub(super) fn simple_childless_box(
    tree: &dyn LayoutTree,
    node: NodeKey,
    info: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    let style = info.style;
    // A scroll container with no child, or a text leaf that clips its overflow, has its
    // padding box as its scrollport unless a scrollbar gutter takes room.
    if !style.has_no_gutter() {
        return false;
    }
    if info.has_leaf {
        allowed & ALLOW_LEAF != 0
            && !style.uses_ratio()
            && tree.text_style(node).properties.is_none()
            && (tree.leaf_source(node).flatten())
                .is_some_and(|source| is_simple_leaf(style, source.as_ref()))
    } else if style.display == Display::Grid {
        allowed & ALLOW_GRID != 0
    } else {
        !matches!(style.display, Display::Block | Display::Inline) || allowed & ALLOW_BLOCK != 0
    }
}

/// Whether the fast path can lay out each child of `node`, and what the solve reads of them.
/// `again`: later runs of this tree are likely, so the answer is kept. In a first layout that
/// costs more than most checks.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn validate_flex_children(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    s: &BoxStyle,
    a: usize,
    kids: &[NodeKey],
    allowed: u8,
    again: bool,
) -> Option<(Option<NodeKey>, usize, usize, bool, bool, bool)> {
    let gen = tree.natural_gen().filter(|_| again);
    let known = gen.and_then(|gen| arena.natural_flag(node, gen, SIMPLE_CHILDREN_SLOT));
    let keep = |simple| {
        if let Some(gen) = gen.filter(|_| known.is_none()) {
            arena.set_natural_flag(node, gen, SIMPLE_CHILDREN_SLOT, simple);
        }
    };
    if known == Some(false) {
        return None;
    }
    let mut sole_flex = None;
    let mut flex_count = 0u8;
    let mut visible_kids = 0usize;
    let mut abs_count = 0usize;
    let mut has_container = false;
    let mut has_image = false;
    let mut keeps = true;
    let mut any_explicit_flex_basis = false;
    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None {
            continue;
        }
        let absolute = cs.position == Position::Absolute;
        debug_assert!(
            known.is_none() || item_is_simple(tree, s, a, ch, &cinfo, allowed),
            "a wrong mark"
        );
        if known.is_none() && !item_is_simple(tree, s, a, ch, &cinfo, allowed) {
            let text = !absolute && text_child_is_simple(tree, s, a, ch, &cinfo, allowed);
            if absolute || !text && !image_child_is_simple(tree, s, a, ch, &cinfo, allowed) {
                // Which runs can take a text is no property of the tree.
                if !cinfo.has_text {
                    keep(false);
                }
                return None;
            }
            // Without a mark, each check finds the image or the text again.
            keeps = false;
            has_image |= !text;
            has_container |= text;
        }
        if absolute {
            abs_count += 1;
            continue;
        }
        visible_kids += 1;
        has_container |= !cinfo.children.is_empty();
        any_explicit_flex_basis |= !cs.flex_basis.is_auto();
        if cs.flex_grow > 0. || cs.flex_shrink > 0. {
            flex_count = flex_count.saturating_add(1);
            sole_flex = (flex_count == 1).then_some(ch);
        }
    }
    if keeps {
        keep(true);
    }
    Some((
        sole_flex,
        visible_kids,
        abs_count,
        has_container,
        has_image,
        any_explicit_flex_basis,
    ))
}
