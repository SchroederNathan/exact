use super::{only_metrics, BoxGeometry, LaidOut, Metric};
use crate::{document::Document, model_names::flex};
use exact_layout::*;
use std::collections::HashMap;

fn reads_block_size(s: &BoxStyle, containing: Writing, calc: &CalcTable) -> bool {
    let [lo, hi] = containing.axis_sides(1);
    let physical = usize::from(!containing.mode.is_vertical());
    let axis = physical ^ usize::from(s.writing.mode.is_vertical());
    if s.inset[lo].reads_basis(calc)
        || [s.size[axis], s.min_size[axis], s.max_size[axis]]
            .iter()
            .any(|v| v.reads_basis(calc) || v.is_stretch())
    {
        return true;
    }
    let reversed = containing.reversed_physical_axes()[physical];
    if s.inset[lo] == LengthValue::Auto {
        // With both insets auto the static position can start at the right edge.
        return s.inset[hi] != LengthValue::Auto || reversed;
    }
    // With two insets, a fixed size can still leave space to distribute
    // to automatic margins or self-alignment.
    s.inset[hi] != LengthValue::Auto
        && (!s.size[axis].is_nonneg_finite_px()
            || reversed
            || [s.margin[lo], s.margin[hi]].contains(&LengthValue::Auto)
            || !matches!(
                abspos_self_alignment(s, 1),
                GridAlignment::Standard(AlignSelf::Auto | AlignSelf::Normal)
            ))
}

fn overflows(tree: &SimpleTree, item: &BoxGeometry, container: &Fragment, axis: usize) -> bool {
    let s = tree.style(item.fragment.node);
    let containing = tree.style(container.node);
    let writing = containing.writing;
    let [lo, hi] = writing.axis_sides(axis);
    if s.inset[lo] == LengthValue::Auto
        || s.inset[hi] == LengthValue::Auto
        || s.margin[lo] == LengthValue::Auto
        || s.margin[hi] == LengthValue::Auto
        || matches!(
            abspos_self_alignment(s, axis),
            GridAlignment::Standard(AlignSelf::Auto | AlignSelf::Normal)
                | GridAlignment::Safe(_)
                | GridAlignment::SelfStart { safe: true }
                | GridAlignment::SelfEnd { safe: true }
                | GridAlignment::Left { safe: true }
                | GridAlignment::Right { safe: true }
        )
    {
        return false;
    }
    let physical = axis ^ usize::from(writing.mode.is_vertical());
    let border = containing.padding_edge_inset();
    let start = item.offset_in_parent[physical] - [border.left, border.top][physical];
    let bound = [
        container.size.width - border.left - border.right,
        container.size.height - border.top - border.bottom,
    ];
    let inline = bound[usize::from(writing.mode.is_vertical())];
    let Ok(margins) = resolve_signed_edges(&s.margin, Some(inline), tree.calc_table()) else {
        return true;
    };
    let extent = logical_size(writing, item.fragment.size)[axis];
    item.parent != Some(container.node)
        || start < margins[lo]
        || start + extent + margins[hi] > bound[physical]
}

// Overflow alignment changes a box's origin after sizing. An integral
// border-box extent survives snapping at either origin.
fn sizes_independent_of_placement(
    doc: &Document<'_>,
    nodes: &[NodeKey],
    frames: &HashMap<NodeKey, BoxGeometry>,
) -> bool {
    only_metrics(doc, |i, metric| match metric {
        Metric::Bounds(_) => true,
        Metric::OffsetSize(axis) => frames.get(&nodes[i]).is_some_and(|frame| {
            let size = frame.fragment.size;
            [size.width, size.height][axis].raw() % LayoutUnit::SCALE == 0
        }),
        _ => false,
    })
}

pub(super) fn check_flex(
    doc: &Document<'_>,
    laid: &LaidOut,
    nodes: &[NodeKey],
    hidden: &[bool],
    frames: &HashMap<NodeKey, BoxGeometry>,
) -> Result<(), String> {
    let tree = laid.job.tree();
    let visible = |i: usize| !hidden[i] && tree.contains(nodes[i]);
    let style = |i: usize| tree.style(nodes[i]);
    let is_flex = |i| visible(i) && flex(style(i).display);
    // A positioned wrapper can pass its size on to a flex box. A positioned
    // descendant can read the same size even if the flex box is static.
    let mut implicit_overflow = false;
    let mut contains_flex = vec![false; nodes.len()];
    for i in (0..nodes.len()).rev().filter(|&i| visible(i)) {
        let s = style(i);
        let subtree = contains_flex[i] || flex(s.display);
        if let Some(p) = doc.elements[i].parent {
            contains_flex[p] |= subtree;
        }
        if !matches!(s.position, Position::Absolute | Position::Fixed)
            || !(subtree || doc.ancestors(i).any(is_flex))
        {
            continue;
        }
        let parent = doc
            .ancestors(i)
            .find(|&p| visible(p) && style(p).position != Position::Static)
            .filter(|_| s.position == Position::Absolute);
        let index = parent.unwrap_or(0);
        let containing = style(index);
        if let (Some(item), Some(block)) = (frames.get(&nodes[i]), frames.get(&nodes[index])) {
            implicit_overflow |= (0..2).any(|axis| {
                overflows(tree, item, &block.fragment, axis)
                    && !laid.unsafe_axes.contains(&(i, axis))
            });
        }
        if !reads_block_size(s, containing.writing, tree.calc_table()) {
            continue;
        }
        // The root fills the viewport along the inline axis. Its block
        // size comes from the document, which can end before the viewport.
        let parent = parent.ok_or(if containing.writing.mode.is_vertical() {
            "flex viewport width"
        } else {
            "flex viewport height"
        })?;
        // After parsing, testharness.js can append its log before the first check.
        let fixed = containing.size[1].is_nonneg_finite_px()
            && [containing.min_size[1], containing.max_size[1]]
                .iter()
                .all(|&v| v == LengthValue::Auto || v.is_nonneg_finite_px());
        if !fixed
            && matches!(doc.elements[parent].name.as_str(), "html" | "body")
            && !doc.checks_during_parse()
            && doc.harness_log().is_none()
        {
            return Err("harness log".into());
        }
    }
    // CSS Align 3 §4.4.1.2 can move an overflowing box back into its
    // containing block unless the current alignment explicitly allows overflow.
    if implicit_overflow && !sizes_independent_of_placement(doc, nodes, frames) {
        return Err("positioned alignment".into());
    }
    Ok(())
}
