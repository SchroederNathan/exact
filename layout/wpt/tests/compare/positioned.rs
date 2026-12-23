use crate::{document::Document, model_names::flex};
use exact_layout::*;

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

pub(super) fn check_flex(
    doc: &Document<'_>,
    tree: &SimpleTree,
    nodes: &[NodeKey],
    hidden: &[bool],
) -> Result<(), String> {
    let visible = |i: usize| !hidden[i] && tree.contains(nodes[i]);
    let style = |i: usize| tree.style(nodes[i]);
    let is_flex = |i| visible(i) && flex(style(i).display);
    // A positioned wrapper can pass its size on to a flex box. A positioned
    // descendant can read the same size even if the flex box is static.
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
        let containing = style(parent.unwrap_or(0));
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
    Ok(())
}
