use super::{only_metrics, BoxGeometry, Metric};
use crate::{document::Document, model_names::flex};
use exact_layout::*;
use std::collections::HashMap;

fn reads_positioned_height(s: &BoxStyle, containing: Writing, calc: &CalcTable) -> bool {
    let h = usize::from(!s.writing.mode.is_vertical());
    let [top, _, bottom, _] = s.inset;
    if top.reads_basis(calc)
        || [s.size[h], s.min_size[h], s.max_size[h]]
            .iter()
            .any(|v| v.reads_basis(calc) || v.is_stretch())
    {
        return true;
    }
    // With two insets, a fixed height can still leave space to distribute
    // to automatic margins or self-alignment.
    let axis = usize::from(!containing.mode.is_vertical());
    bottom != LengthValue::Auto
        && (top == LengthValue::Auto
            || !s.size[h].is_nonneg_finite_px()
            || containing.reversed_physical_axes()[1]
            || [s.margin[0], s.margin[2]].contains(&LengthValue::Auto)
            || !matches!(
                abspos_self_alignment(s, axis),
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
    tree: &SimpleTree,
    nodes: &[NodeKey],
    hidden: &[bool],
    frames: &HashMap<NodeKey, BoxGeometry>,
) -> Result<(), String> {
    let visible = |i: usize| !hidden[i] && tree.contains(nodes[i]);
    let style = |i: usize| tree.style(nodes[i]);
    let is_flex = |i| visible(i) && flex(style(i).display);
    // A positioned wrapper can pass its height on to a flex box. A positioned
    // descendant can read the same height even if the flex box is static.
    let mut overflow = Vec::new();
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
            let axes = [0, 1].map(|axis| overflows(tree, item, &block.fragment, axis));
            if axes.contains(&true) {
                overflow.push((i, axes));
            }
        }
        if !reads_positioned_height(s, containing.writing, tree.calc_table()) {
            continue;
        }
        // The layout root measures the document. The viewport has its own height.
        let parent = parent.ok_or("flex viewport height")?;
        // After parsing, testharness.js can append its log before the first check.
        let h = usize::from(!containing.writing.mode.is_vertical());
        let fixed = containing.size[h].is_nonneg_finite_px()
            && [containing.min_size[h], containing.max_size[h]]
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
    if overflow.is_empty() || sizes_independent_of_placement(doc, nodes, frames) {
        return Ok(());
    }
    // CSS Align 3 §4.4.1.2 can move an overflowing box back into its
    // containing block. Only the cascade distinguishes center from unsafe center.
    let mut rules = doc.cascades().enumerate();
    for (i, axes) in overflow.into_iter().rev() {
        let (_, cascade) = rules.find(|&(j, _)| i == j).ok_or("positioned alignment")?;
        let cascade = cascade?;
        for (axis, name) in ["justify-self", "align-self"].into_iter().enumerate() {
            if axes[axis] && !cascade.get(name).is_some_and(|v| v.starts_with("unsafe ")) {
                return Err("positioned alignment".into());
            }
        }
    }
    Ok(())
}
