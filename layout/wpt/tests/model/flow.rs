use super::{
    css_whitespace, parity, Child, Display, Document, FloatSide, Position, Resolved, Writing,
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
        styles[i].only_margins
            && styles[i].writing == Writing::default()
            && styles[i].display == Display::Block
    };
    let isolates_floats = |i: usize| {
        i > body
            && styles[i].display != Display::Inline
            && exact_layout_block::isolates_floats(&computed[i].style)
    };
    if has_generated_boxes
        || !styles[0].unstyled
        || !plain_block(0)
        || !plain_block(body)
        || styles.iter().enumerate().any(|(i, s)| {
            s.positioned
                || (s.float != FloatSide::None && !doc.ancestors(i).any(isolates_floats))
                || computed[i].style.position == Position::Sticky
        })
        || doc.actions.iter().any(|action| match action {
            ScriptAction::SetDataAttr { .. } | ScriptAction::SetViewportSize { .. } => true,
            ScriptAction::SetStyle { prop, .. } => !matches!(prop.as_str(), "width" | "height"),
            _ => false,
        })
    {
        return None;
    }
    let mut labels = BTreeSet::new();
    for child in &doc.elements[body].children {
        match child {
            Child::Text(text) if !css_whitespace(text) => return None,
            Child::Element(id) if !styles[*id].hidden => {
                let i = *id;
                if !matches!(
                    styles[i].display,
                    Display::Block | Display::FlowRoot | Display::Flex | Display::Grid
                ) {
                    return None;
                }
                let contents = &doc.elements[i].children;
                if plain_block(i)
                    && !styles[i].font.monospace()
                    && contents.iter().all(|c| matches!(c, Child::Text(_)))
                    && contents
                        .iter()
                        .any(|c| matches!(c, Child::Text(t) if !css_whitespace(t)))
                {
                    labels.insert(i);
                }
            }
            _ => (),
        }
    }
    // Every relative ancestor below the body belongs to a sibling
    // subtree. Subtracting its origin cancels the translation.
    let local = |i| i > body && !labels.contains(&i);
    (!labels.is_empty()
        && crate::compare::only_subtree_geometry(doc, local, |i| {
            local(i) && computed[i].style.position == Position::Relative
        }))
    .then_some(labels)
}
