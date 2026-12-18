use super::{
    css_whitespace, grid_labels, inline, parity, replaced_flow, Child, Display, Document,
    FloatSide, LengthValue, Position, Resolved, Writing,
};
use crate::mutations::ScriptAction;
use std::collections::BTreeSet;

/// In normal block flow the lines in one block can move a sibling without
/// changing its available width or indefinite height basis (CSS 2 §9.4.1,
/// §10.3.3, §10.5). Both browser documents still lay out every line.
pub(super) fn independent_text(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
    has_generated_boxes: bool,
) -> Option<BTreeSet<usize>> {
    let body = doc.elements.iter().position(|node| node.name == "body")?;
    let plain_block = |i: usize| {
        let width = computed[i].style.size[0];
        styles[i].only_width_and_margins
            && (matches!(width, LengthValue::Auto | LengthValue::Px(_)) || width.is_percentage())
            && styles[i].writing == Writing::default()
            && styles[i].display == Display::Block
    };
    if has_generated_boxes
        || !styles[0].unstyled
        || !plain_block(0)
        || !plain_block(body)
        || doc.actions.iter().any(|action| match action {
            ScriptAction::SetDataAttr { .. } | ScriptAction::SetViewportSize { .. } => true,
            ScriptAction::SetStyle { prop, .. } => !matches!(prop.as_str(), "width" | "height"),
            _ => false,
        })
    {
        return None;
    }
    // The DOM is in preorder. Descend only through blocks whose width
    // comes from their containing block or an explicit length.
    let mut groups = vec![false; styles.len()];
    let mut labels = BTreeSet::new();
    for (i, node) in doc.elements.iter().enumerate().skip(body) {
        if i != body && (!node.parent.is_some_and(|p| groups[p]) || !plain_block(i)) {
            continue;
        }
        if i != body
            && !styles[i].font.monospace()
            && node.children.iter().all(|c| matches!(c, Child::Text(_)))
            && node
                .children
                .iter()
                .any(|c| matches!(c, Child::Text(t) if !css_whitespace(t)))
        {
            labels.insert(i);
            continue;
        }
        groups[i] = node.children.iter().all(|child| match *child {
            Child::Text(ref text) => css_whitespace(text),
            Child::Element(id) => {
                styles[id].hidden
                    || matches!(
                        styles[id].display,
                        Display::Block | Display::FlowRoot | Display::Flex | Display::Grid
                    )
                    || (i == body
                        && doc.elements[id].name == "br"
                        && doc.elements[id].attrs.is_empty())
                    || (i == body && replaced_flow::single_replaced_atom(doc, computed, id))
            }
        });
    }
    if labels.is_empty() || !independent_positions(doc, styles, computed, body) {
        return None;
    }
    // A label can change the height of every block around it. An offset
    // parent in an unaffected subtree moves together with its descendants.
    let containers: BTreeSet<_> = labels.iter().flat_map(|&i| doc.ancestors(i)).collect();
    let local = |i| i > body && !labels.contains(&i) && !containers.contains(&i);
    // The unverified strut beside an inline image can enlarge its
    // container's height even when its intrinsic width is known.
    let size = |i: usize, axis| {
        local(i)
            && (axis == 0 || doc.elements[i].parent != Some(body) || !inline(styles[i].display))
    };
    crate::compare::only_subtree_geometry(doc, size, |i| {
        local(i) && computed[i].style.position == Position::Relative
    })
    .then_some(labels)
}

fn independent_positions(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
    body: usize,
) -> bool {
    let isolates_floats = |i: usize| {
        i > body
            && styles[i].display != Display::Inline
            && exact_layout_block::isolates_floats(&computed[i].style)
    };
    computed
        .iter()
        .enumerate()
        .all(|(i, item)| match item.style.position {
            Position::Static | Position::Relative => {
                item.style.float == FloatSide::None || doc.ancestors(i).any(isolates_floats)
            }
            Position::Absolute => {
                doc.elements[i].parent == Some(body) && grid_labels::fixed_empty_grid(doc, i, item)
            }
            Position::Sticky | Position::Fixed => false,
        })
}
