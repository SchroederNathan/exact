//! The headers, bars and tabs of a page, and the properties of their items.
use super::*;
use alloc::collections::BTreeSet;
use exact_plan::NodesId;

/// The headers that a page can show as its bar, by the rule of `exact_schema::bars::header_shape`.
pub fn native_bars(plan: &Plan, mounts: &Mounts) -> BTreeSet<NodesId> {
    page_headers(plan, mounts, |id| keyed(plan, id))
}

/// A split mounts its detail page directly inside the column wrapper, without a visit key.
/// The release build selects the wrapper support only for a header in that position.
pub fn uikit_bars(plan: &Plan, mounts: &Mounts, detail_only: bool) -> BTreeSet<NodesId> {
    let mut details = BTreeSet::new();
    if !plan.route_splits.is_empty() {
        mounts.visit_child_sites(|id, parent, _| {
            if literal_text(plan, &plan.node(parent), vocab::PropId::NavigationSplit)
                == Some("placeholder")
            {
                details.insert(id);
            }
        });
    }
    page_headers(plan, mounts, |id| {
        details.contains(&id) || !detail_only && keyed(plan, id)
    })
}

fn keyed(plan: &Plan, id: NodesId) -> bool {
    node_bindings(plan, &plan.node(id)).any(|b| b.is_prop(vocab::PropId::NavigationKey))
}

fn page_headers(plan: &Plan, mounts: &Mounts, page: impl Fn(NodesId) -> bool) -> BTreeSet<NodesId> {
    use crate::vocab::{NodeType, PropId, StyleId};
    let appearance_none = |node: &exact_plan::NodesRow| {
        node_bindings(plan, node)
            .filter(|b| b.is_style(StyleId::Appearance))
            .last()
            .is_some_and(|b| native_tables::literal_string(plan, b.expr) == Some("none"))
    };
    // The first non-metadata child supplies the bar. A conditional child can
    // disappear, so only an earlier fixed sibling rules out a header.
    let mut first = vec![u32::MAX; plan.nodes.len()];
    for node in plan.nodes.iter() {
        if let Some(parent) = node.parent {
            if !NodeType::from_wire(node.node_type).is_some_and(NodeType::is_metadata) {
                let slot = &mut first[parent.0 as usize];
                *slot = (*slot).min(node.order);
            }
        }
    }
    let mut bars = BTreeSet::new();
    mounts.visit_child_sites(|id, parent, order| {
        let header = plan.node(id);
        if order <= first[parent.0 as usize]
            && literal_text(plan, &header, PropId::SemanticTag) == Some("header")
            && !appearance_none(&header)
            && page(parent)
            && literal_text(plan, &plan.node(parent), PropId::NavigationBar) != Some("none")
        {
            bars.insert(id);
        }
    });
    bars
}

/// The same row selects the native presenter and requests compact menu support.
pub fn bar_groups(plan: &Plan, compact_only: bool) -> bool {
    use crate::vocab::{PropId, StyleId};
    if plan.router.is_none() {
        return false;
    }
    let mut index = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut index);
    let bars = uikit_bars(plan, &mounts, false);
    plan.nodes.iter().any(|node| {
        let word = |style| {
            node_bindings(plan, &node)
                .filter(|b| b.is_style(style))
                .last()
                .and_then(|b| native_tables::literal_string(plan, b.expr))
        };
        literal_text(plan, &node, PropId::AccessibilityRole) == Some("group")
            && node_bindings(plan, &node).any(|b| b.is_prop(PropId::AccessibilityLabel))
            && !literal_text(plan, &node, PropId::AccessibilityLabel)
                .is_some_and(|s| s.trim().is_empty())
            && word(StyleId::Display) == Some("flex")
            && word(StyleId::FlexDirection).is_none_or(|v| v == "row")
            && (!compact_only
                || literal_text(plan, &node, PropId::ToolbarPlacement) == Some("menu"))
            && mounts
                .ancestors(&node)
                .into_iter()
                .any(|id| bars.contains(&id))
    })
}

/// Whether a route offers inline title editing.
pub fn title_editor(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        literal_text(plan, &node, crate::vocab::PropId::ToolbarPlacement) == Some("title")
    })
}

/// Whether a header adds commands to the navigation title.
pub fn title_menu(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        literal_text(plan, &node, crate::vocab::PropId::ToolbarPlacement) == Some("title-menu")
    })
}

/// Whether UIKit should offer its navigation bar editor.
pub fn customizable_bar(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        literal_text(plan, &node, crate::vocab::PropId::ToolbarPlacement) == Some("customizable")
    })
}

/// Whether a header requests a navigation style or a command placement.
pub fn bar_placement(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        matches!(
            literal_text(plan, &node, crate::vocab::PropId::ToolbarPlacement),
            Some("pinned-trailing" | "overflow" | "center" | "editor" | "browser")
        )
    })
}

/// Whether any bar button has an overflow priority.
pub fn visibility_priority(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::VisibilityPriority)
}

/// Whether any bar button requests an axis.
pub fn bar_axis(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::BarAxis)
}

/// Whether a route can show the title of its Back control.
pub fn back_display(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::NavigationBackDisplay)
}

/// Whether the search tab stands apart from the others.
pub fn tab_placement(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::TabPlacement)
}
