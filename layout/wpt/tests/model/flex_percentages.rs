use super::{css_whitespace, metadata, parity, Child, Document, Resolved};
use exact_layout::*;

/// The percentage height quirk skips automatic block containers, but a
/// flex container stops the search even when its own height is automatic
/// (Quirks Mode §3.5). The viewport can still change the root and body.
pub(super) fn local_sizes(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
) -> bool {
    let Some(body) = doc.elements.iter().position(|node| node.name == "body") else {
        return false;
    };
    let flex = |i: usize| styles[i].display == Display::Flex;
    let item = |i: usize| doc.elements[i].parent.is_some_and(flex);
    if !styles[0].unstyled
        || !styles[body].unstyled
        || !crate::compare::only_subtree_geometry(doc, |i, _| flex(i) || item(i), |_| false)
    {
        return false;
    }
    let mut percentage = false;
    for (i, node) in doc.elements.iter().enumerate() {
        if node.attrs.get("id").is_some_and(|id| id == "log")
            && !(node.parent == Some(body)
                && node.name == "div"
                && node.attrs.len() == 1
                && node.children.is_empty()
                && styles[i].unstyled)
        {
            return false;
        }
        if metadata(&node.name) {
            continue;
        }
        let s = &computed[i].style;
        let label = node.name == "p"
            && node.parent == Some(body)
            && styles[i].unstyled
            && node
                .children
                .iter()
                .all(|child| matches!(child, Child::Text(_)));
        let replaced = item(i) && matches!(node.name.as_str(), "img" | "canvas");
        if styles[i].hidden
            || s.writing != Writing::default()
            || s.position != Position::Static
            || s.float != FloatSide::None
            || !matches!(s.display, Display::Block | Display::Flex)
            || s.flex_item_keywords != FlexItemKeywords::default()
            || (i > body && node.name != "div" && !label && !replaced)
            || (item(i)
                && (flex(i)
                    || !node
                        .children
                        .iter()
                        .all(|child| matches!(child, Child::Text(text) if css_whitespace(text)))))
        {
            return false;
        }
        for value in [s.size[1], s.min_size[1], s.max_size[1], s.flex_basis] {
            if value.is_percentage() && item(i) {
                percentage = true;
            } else if !matches!(value, LengthValue::Auto | LengthValue::Px(_)) {
                return false;
            }
        }
    }
    percentage
}
