use super::{css_whitespace, parity, Child, Document, Family, Resolved};
use exact_layout::*;
use std::collections::BTreeSet;

// A single flex line fills the column's definite cross size. An item with
// automatic width can still use its text width instead of stretching.
fn fills_column(item: &BoxStyle, column: &BoxStyle) -> bool {
    matches!(item.align_self, AlignSelf::Normal | AlignSelf::Stretch)
        || item.align_self == AlignSelf::Auto
            && matches!(column.align_items, AlignItems::Normal | AlignItems::Stretch)
}

fn independent_width(item: &BoxStyle, parent: &BoxStyle) -> bool {
    if item.flex_item_keywords.preferred(0).is_some()
        || [item.size[0], item.min_size[0], item.max_size[0]]
            .into_iter()
            .any(LengthValue::is_intrinsic_keyword)
    {
        return false;
    }
    match parent.display {
        Display::Block => !exact_layout_block::requests_alignment(item, parent),
        Display::Flex => {
            matches!(
                parent.flex_direction,
                FlexDirection::Column | FlexDirection::ColumnReverse
            ) && parent.flex_wrap == FlexWrap::Nowrap
                && (item.size[0] != LengthValue::Auto
                    || (fills_column(item, parent)
                        && item.margin[1] != LengthValue::Auto
                        && item.margin[3] != LengthValue::Auto))
        }
        _ => false,
    }
}

/// Follow the definite width from the body through normal blocks and
/// single-line columns. Line breaking can change heights along this path.
pub(super) fn widths(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
    body: usize,
) -> Option<BTreeSet<usize>> {
    if !styles[body].unstyled
        || doc
            .rules
            .iter()
            .any(|rule| rule.reads_later_siblings() || rule.reads_style())
        || !crate::compare::only_widths(doc, body, |i| {
            doc.elements[i].parent.is_some_and(|p| {
                computed[p].style.display == Display::Block
                    && computed[p].style.position == Position::Relative
            })
        })
    {
        return None;
    }
    let mut text = BTreeSet::new();
    for (i, node) in doc.elements.iter().enumerate() {
        if node.attrs.get("id").is_some_and(|id| id == "log")
            && !(node.parent == Some(body)
                && node.name == "div"
                && node.attrs.len() == 1
                && node.children.is_empty()
                && styles[i].unstyled)
        {
            return None;
        }
        if i <= body || super::metadata(&node.name) {
            continue;
        }
        let s = &computed[i].style;
        if styles[i].hidden
            || !matches!(s.display, Display::Block | Display::Flex)
            || !matches!(s.position, Position::Static | Position::Relative)
            || s.float != FloatSide::None
            || s.writing != Writing::default()
            || s.aspect_ratio.is_some()
            || s.overflow != [Overflow::Visible; 2]
            || styles[i].margin_trim.is_some()
            || !independent_width(s, &computed[node.parent?].style)
        {
            return None;
        }
        if node
            .children
            .iter()
            .any(|c| matches!(c, Child::Text(t) if !css_whitespace(t)))
        {
            if s.display != Display::Block
                || styles[i].font.family != Family::Serif
                || computed[i].text.white_space != WhiteSpace::Normal
                || !node.children.iter().all(|c| matches!(c, Child::Text(_)))
            {
                return None;
            }
            text.insert(i);
        }
    }
    (!text.is_empty()).then_some(text)
}
