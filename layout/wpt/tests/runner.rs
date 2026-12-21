//! Replay literal style writes in a persistent layout job. Offset reads and
//! checker calls flush pending edits through transactional revalidation.

use crate::{
    ahem::{FaceSizes, Font},
    compare::{Checks, Reading},
    document::Document,
    input::Files,
    model::{self, LaidOut},
    mutations::{flex::Edit, ElementRef, ScriptAction},
    Outcome,
};
use exact_layout::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

/// Execute a scripted WPT document (with `doc.actions` non-empty) using real
/// `LayoutJob` incremental transactions and return the combined `Outcome`,
/// `Reading`, layout area, and reading HTML.
pub fn evaluate_scripted(
    doc: &Document<'_>,
    path: &str,
    files: &Files,
    font: &Font<'_>,
    select: impl Fn(&str) -> bool,
) -> Result<(Outcome, Reading, &'static str, String), String> {
    let mut inline_overrides: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();
    let mut attr_overrides: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();

    // Build initial model and start a persistent `LayoutSession`.
    let mut faces = FaceSizes::default();
    let mut initial_case =
        model::convert_with_overrides(doc, path, files, font, &inline_overrides, &mut faces)?;
    let area = initial_case.area;
    let initial_reading = std::mem::take(&mut initial_case.reading);
    let html_reading = crate::reading::html(doc, &initial_reading);
    let nodes = initial_case.nodes.clone();
    let mut hidden = initial_case.hidden.clone();
    let mut rtl = initial_case.rtl;

    let (mut laid, mut prev_styles) = {
        let styles_snapshot: Vec<BoxStyle> = nodes
            .iter()
            .map(|&k| initial_case.tree().style(k).clone())
            .collect();
        let laid = match initial_case.run() {
            Ok(laid) => laid,
            Err(LayoutRefusal::InvalidLength(_)) => return Err("length out of range".into()),
            Err(reason) => {
                return Ok((
                    Outcome::Refused(format!("{reason:?}")),
                    Reading::default(),
                    area,
                    html_reading,
                ));
            }
        };
        (laid, styles_snapshot)
    };

    // Precompute subtree sizes for checker visit lists.
    let mut subtree = vec![1usize; doc.elements.len()];
    for idx in (1..subtree.len()).rev() {
        if let Some(parent) = doc.elements[idx].parent {
            subtree[parent] += subtree[idx];
        }
    }

    let resolve_target =
        |target: &ElementRef| target.resolve(doc).ok_or_else(|| "script".to_owned());
    let mut dirty = false;
    let mut changed_field = None;
    // Pending roots belong to the next transaction. The cumulative list only
    // masks DOM indices after their removal has committed.
    let mut pending_removals = Vec::new();
    let mut removed = Vec::new();
    let mut temporary = None;
    let mut total = Reading {
        harness_tests: doc.harness_tests,
        calls: doc.calls,
        ..Reading::default()
    };
    let mut total_visits = 0usize;

    fn apply_styles(
        doc: &Document<'_>,
        path: &str,
        files: &Files,
        font: &Font<'_>,
        faces: &mut FaceSizes,
        nodes: &[NodeKey],
        laid: &mut LaidOut,
        prev_styles: &mut [BoxStyle],
        hidden: &mut Vec<bool>,
        rtl: &mut bool,
        initial_reading: &crate::reading::Styles,
        overrides: &BTreeMap<usize, BTreeMap<String, String>>,
        removed: &[usize],
    ) -> Result<(), String> {
        let updated = model::convert_with_overrides(doc, path, files, font, overrides, faces)?;
        let resize_only = overrides
            .values()
            .all(|props| props.keys().all(|p| p == "font-size"));
        let elements: BTreeSet<_> = nodes.iter().copied().collect();
        let removed_keys: BTreeSet<_> = removed.iter().map(|&i| nodes[i]).collect();
        for (i, &key) in nodes.iter().enumerate() {
            if removed.binary_search(&i).is_ok() {
                continue;
            }
            let new_key = updated.nodes[i];
            if resize_only
                && !initial_reading.replays_resize(&updated.reading, i, overrides.contains_key(&i))
            {
                return Err("script dynamic font".into());
            }
            if updated.tree().text_style(new_key) != laid.job.tree().text_style(key) {
                // The transaction addresses DOM elements. Anonymous and generated
                // boxes would otherwise retain the old text style.
                let elements = doc.elements[i]
                    .children
                    .iter()
                    .filter(|child| matches!(child, crate::document::Child::Element(_)))
                    .count();
                if !resize_only
                    || !updated.verified_font[i]
                    || updated.tree().has_measured_leaf(new_key)
                    || updated.tree().children(new_key).len() != elements
                {
                    return Err("script dynamic font".into());
                }
            }
            // The transaction only targets DOM elements. Anonymous text
            // and generated boxes must keep their original content and style.
            let old = laid.job.tree();
            let new = updated.tree();
            let same_children = if removed.is_empty() {
                old.children(key) == new.children(new_key)
            } else {
                old.children(key).iter().copied().eq(new
                    .children(new_key)
                    .iter()
                    .copied()
                    .filter(|child| !removed_keys.contains(child)))
            };
            if key != new_key || !same_children {
                return Err("script dynamic structure".into());
            }
            for &child in old.children(key) {
                if !elements.contains(&child)
                    && (old.style(child) != new.style(child)
                        || old.text_style(child) != new.text_style(child)
                        || old.text(child) != new.text(child))
                {
                    return Err("script dynamic structure".into());
                }
            }
            if updated.tree().has_measured_leaf(new_key) != laid.job.tree().has_measured_leaf(key) {
                return Err("script dynamic leaf".into());
            }
            let new_style = updated.tree().style(new_key);
            if *new_style != prev_styles[i] {
                let has_calc = new_style
                    .size
                    .iter()
                    .chain(&new_style.min_size)
                    .chain(&new_style.max_size)
                    .chain(&new_style.margin)
                    .chain(&new_style.padding)
                    .chain(&new_style.inset)
                    .chain(&new_style.gap)
                    .chain([&new_style.flex_basis])
                    .any(|v| matches!(v, LengthValue::Calc(_)));
                if has_calc {
                    return Err("script dynamic calc".into());
                }
            }
        }
        laid.job.set_shaper(Some(Box::new(updated.shaper.clone())));
        laid.job.begin_txn();
        for (i, &key) in nodes.iter().enumerate() {
            if removed.binary_search(&i).is_ok() {
                continue;
            }
            let new_key = updated.nodes[i];
            let new_style = updated.tree().style(new_key).clone();
            if new_style != prev_styles[i] {
                laid.job.txn_set_style(key, new_style.clone());
                prev_styles[i] = new_style;
            }
            let new_ts = updated.tree().text_style(new_key).clone();
            if new_ts != *laid.job.tree().text_style(key) {
                laid.job.txn_set_text_style(key, new_ts);
            }
            let text = updated.tree().text(new_key);
            if text != laid.job.tree().text(key) {
                laid.job.txn_set_text(key, text.to_owned());
            }
        }
        *hidden = updated.hidden;
        laid.unverified_rows = updated.unverified_rows;
        *rtl = updated.rtl;
        Ok(())
    }

    fn publish(
        laid: &mut LaidOut,
        root_node: NodeKey,
    ) -> Result<Result<(), LayoutRefusal>, String> {
        let writing = laid.job.tree().style(root_node).writing;
        let vp = if writing.mode.is_vertical() {
            [crate::VIEWPORT[1], crate::VIEWPORT[0]]
        } else {
            crate::VIEWPORT
        };
        let mut space = ConstraintSpace::root(
            vp.map(|px| Available::Definite(crate::parity::unit(px))),
            EnvRevision(1),
        );
        space.writing = writing;
        let solver = match laid.job.tree().style(root_node).display {
            Display::Flex => Solver::Flex,
            Display::Grid => Solver::Grid,
            _ => Solver::Block,
        };
        let slices = LayoutCheckpoints::default();
        let roots = [(root_node, space, solver)];
        let reval_res = {
            let mut fut = laid.job.txn_revalidate_roots(&roots, &slices);
            loop {
                let mut budget = Budget::new(4096);
                match slices.poll(fut.as_mut(), &mut budget) {
                    std::task::Poll::Ready(res) => break res,
                    std::task::Poll::Pending => (),
                }
            }
        };
        while !laid.job.commit_txn(&mut Budget::new(4096)) {}
        match reval_res {
            Ok(_) => {
                laid.root = laid.job.accepted_root().unwrap_or(laid.root);
                Ok(Ok(()))
            }
            Err(LayoutRefusal::InvalidLength(_)) => Err("length out of range".into()),
            Err(reason) => Ok(Err(reason)),
        }
    }

    for action in &doc.actions {
        if dirty
            && matches!(
                action,
                ScriptAction::ForceLayout
                    | ScriptAction::Check { .. }
                    | ScriptAction::CheckTargets { .. }
            )
        {
            let mut committed_removals = None;
            if let Some(index) = changed_field.take() {
                // Fixed field sizing depends on the column count even after a
                // value edit. Revalidate the measured leaf at the next read.
                let metrics = model::field_metrics(&doc.elements[index])?;
                laid.job.begin_txn();
                laid.job.txn_set_leaf(nodes[index], Some(Rc::new(metrics)));
            } else if let Some((grid, size)) = temporary.take() {
                laid.job.begin_txn();
                let child = laid.job.txn_insert(
                    Some(grid),
                    BoxStyle {
                        size,
                        ..Default::default()
                    },
                );
                laid.job.txn_remove_begin(child);
                while !laid.job.txn_remove_step() {}
            } else if pending_removals.is_empty() {
                apply_styles(
                    doc,
                    path,
                    files,
                    font,
                    &mut faces,
                    &nodes,
                    &mut laid,
                    &mut prev_styles,
                    &mut hidden,
                    &mut rtl,
                    &initial_reading,
                    &inline_overrides,
                    &removed,
                )?;
            } else {
                laid.job.begin_txn();
                let pending = std::mem::take(&mut pending_removals);
                for &item in pending.iter().rev() {
                    laid.job.txn_remove_begin(nodes[item]);
                    while !laid.job.txn_remove_step() {}
                }
                committed_removals = Some(pending);
            }
            match publish(&mut laid, nodes[0])? {
                Ok(()) => {
                    if let Some(pending) = committed_removals {
                        for root in pending {
                            removed.extend(root..root + subtree[root]);
                        }
                        removed.sort_unstable();
                        removed.dedup();
                    }
                    dirty = false;
                }
                Err(reason) => {
                    return Ok((
                        Outcome::Refused(format!("{reason:?}")),
                        Reading::default(),
                        area,
                        html_reading,
                    ));
                }
            }
        }
        let indices = match action {
            ScriptAction::SetInputValue(index) => {
                changed_field = Some(*index);
                dirty = true;
                continue;
            }
            ScriptAction::TemporaryGridItem { grid, size } => {
                let key = nodes[*grid];
                let tree = laid.job.tree();
                if hidden[*grid]
                    || !crate::model_names::grid(tree.style(key).display)
                    || !tree.children(key).is_empty()
                {
                    return Err("script".into());
                }
                temporary = Some((key, size.map(LengthValue::Px)));
                dirty = true;
                continue;
            }
            ScriptAction::Flex(Edit::AutoHeight { blocks, .. }) => {
                for &block in blocks {
                    inline_overrides
                        .entry(block)
                        .or_default()
                        .insert("height".into(), "auto".into());
                }
                dirty = true;
                continue;
            }
            ScriptAction::Flex(Edit::Remove(items)) => {
                let before = pending_removals.len();
                pending_removals.extend(items.iter().copied());
                pending_removals.sort_unstable();
                pending_removals.dedup();
                pending_removals.retain(|item| removed.binary_search(item).is_err());
                dirty |= pending_removals.len() != before;
                continue;
            }
            ScriptAction::Flex(Edit::Padding { item, value }) => {
                inline_overrides
                    .entry(*item)
                    .or_default()
                    .insert("padding".into(), value.clone());
                dirty = true;
                continue;
            }
            ScriptAction::SetStyle {
                target,
                prop,
                value,
            } => {
                let idx = resolve_target(target)?;
                // CSSOM leaves the previous inline value intact on a parse error.
                if prop == "grid-auto-flow" && crate::css::invalid_auto_flow(value) {
                    continue;
                }
                inline_overrides
                    .entry(idx)
                    .or_default()
                    .insert(prop.clone(), value.clone());
                dirty = true;
                continue;
            }
            ScriptAction::WidthClass { index, width, .. } => {
                inline_overrides
                    .entry(*index)
                    .or_default()
                    .insert("width".into(), width.clone());
                dirty = true;
                continue;
            }
            ScriptAction::SetDataAttr {
                target,
                attr,
                value,
            } => {
                let idx = resolve_target(target)?;
                attr_overrides
                    .entry(idx)
                    .or_default()
                    .insert(attr.clone(), value.clone());
                continue;
            }
            ScriptAction::SetViewportSize {
                target,
                axis,
                deduction,
            } => {
                let mut size = f64::from(crate::VIEWPORT[*axis]);
                if let Some((id, factor)) = deduction {
                    let probe = doc.unique_id(id).ok_or("script")?;
                    let width = crate::compare::width_difference(
                        doc,
                        &nodes,
                        &hidden,
                        &laid,
                        probe,
                        Display::Block,
                        Overflow::Scroll,
                    )?;
                    size -= f64::from(*factor) * width;
                }
                let attr = ["data-expected-width", "data-expected-height"][*axis];
                attr_overrides
                    .entry(resolve_target(target)?)
                    .or_default()
                    .insert(attr.into(), size.to_string());
                continue;
            }
            ScriptAction::SetMeasuredSizes {
                probe,
                base,
                targets,
            } => {
                let gap = crate::compare::width_difference(
                    doc,
                    &nodes,
                    &hidden,
                    &laid,
                    *probe,
                    Display::InlineBlock,
                    Overflow::Auto,
                )?;
                for target in targets {
                    let size = f64::from(*base) + if target.add_gap { gap } else { 0. };
                    let attr = ["data-expected-width", "data-expected-height"][target.axis];
                    attr_overrides
                        .entry(target.index)
                        .or_default()
                        .insert(attr.into(), size.to_string());
                }
                continue;
            }
            ScriptAction::SelectMeasurements { probe, targets } => {
                let multiple = doc.elements[*probe].attrs.contains_key("multiple");
                let measure = |laid: &LaidOut| {
                    crate::compare::client_size(doc, &nodes, &hidden, laid, *probe)
                };
                // Saved values precede every row edit. A direct clientHeight
                // read flushes the new native size before the next iteration.
                let saved = measure(&laid)?;
                for target in targets {
                    let size = if let Some(rows) = target.rows {
                        let natural = model::select_size(multiple, rows)?;
                        laid.job.begin_txn();
                        laid.job.txn_set_leaf(
                            nodes[*probe],
                            Some(Rc::new(LeafMetrics::fixed(natural))),
                        );
                        if let Err(reason) = publish(&mut laid, nodes[0])? {
                            return Ok((
                                Outcome::Refused(format!("{reason:?}")),
                                Reading::default(),
                                area,
                                html_reading,
                            ));
                        }
                        measure(&laid)?[1]
                    } else {
                        saved[target.axis]
                    };
                    let attr =
                        ["data-expected-client-width", "data-expected-client-height"][target.axis];
                    attr_overrides
                        .entry(target.index)
                        .or_default()
                        .insert(attr.into(), size.to_string());
                }
                continue;
            }
            ScriptAction::ForceLayout => continue,
            ScriptAction::Check { selectors, .. } => {
                let indices = doc.select_indices(selectors);
                if let Some(ScriptAction::SetViewportSize { target, .. }) = doc.actions.first() {
                    if !indices.contains(&resolve_target(target)?) {
                        return Err("unchecked target".into());
                    }
                }
                indices
            }
            ScriptAction::CheckTargets { targets } => {
                // A generated ID selects one element. A phase class can select
                // several elements, which the checker visits in document order.
                let mut indices = targets
                    .iter()
                    .map(resolve_target)
                    .collect::<Result<Vec<_>, _>>()?;
                indices.sort_unstable();
                indices.dedup();
                indices
            }
        };
        let mut visit_lists = Vec::with_capacity(indices.len());
        for idx in indices {
            let parent = doc.elements[idx].parent;
            total_visits += usize::from(parent.is_some()) + subtree[idx];
            if total_visits > crate::document::MAX_VISITS {
                return Err("checker visits".into());
            }
            total.harness_tests += 1;
            // DOM indices stay stable. Only the removed leaves have left
            // the checker's subtree and no longer have live layout keys.
            let children = (idx..idx + subtree[idx]).filter(|i| removed.binary_search(i).is_err());
            visit_lists.push(parent.into_iter().chain(children).collect());
        }
        let checks = Checks::from_visits_with_overrides(
            doc,
            laid.job.tree(),
            &nodes,
            &hidden,
            &visit_lists,
            &attr_overrides,
        )?;
        let step = checks.compare(doc, &nodes, &hidden, rtl, &laid, &select)?;
        total.elements += step.elements;
        total.expectations += step.expectations;
        if total.difference.is_none() {
            total.difference = step.difference;
        }
    }

    let outcome = total
        .difference
        .clone()
        .map_or(Outcome::Matched, Outcome::Differs);
    Ok((outcome, total, area, html_reading))
}
