//! A flex item's main size can come from its line's block size (CSS Flexbox §9.2).
use super::{
    css_whitespace, empty_log, metadata, metrics, parity, regular_serif, run_length, Child,
    Document, Formatted, LineStyle, Resolved, VIEWPORT,
};
use exact_layout::*;

fn plain(style: &BoxStyle) -> bool {
    style.position == Position::Static
        && style.float == FloatSide::None
        && style.writing == Writing::default()
        && style.aspect_ratio.is_none()
        && style.block.is_none()
        && style.margin.iter().all(|v| v.is_zero_px())
        && style.padding.iter().all(|v| v.is_zero_px())
        && style.min_size[0] == LengthValue::Auto
        && style.max_size[0] == LengthValue::Auto
        && style.flex_item_keywords == FlexItemKeywords::default()
}

// A block flex container fills its parent's content box. Each item
// stretches across the whole column, even when its main size shrinks.
fn column_width(column: &BoxStyle, body: &BoxStyle) -> Option<LayoutUnit> {
    if column.display != Display::Flex
        || !matches!(
            column.flex_direction,
            FlexDirection::Column | FlexDirection::ColumnReverse
        )
        || column.flex_wrap != FlexWrap::Nowrap
        || exact_layout_block::requests_alignment(column, body)
        || !column
            .overflow
            .iter()
            .all(|o| matches!(o, Overflow::Visible | Overflow::Hidden))
    {
        return None;
    }
    match column.size[0] {
        LengthValue::Px(px) if column.box_sizing == BoxSizing::ContentBox => Some(parity::unit(px)),
        LengthValue::Auto => {
            let [_, LengthValue::Px(right), _, LengthValue::Px(left)] = body.margin else {
                return None;
            };
            Some(
                parity::unit(VIEWPORT[0] - left - right) - column.border.left - column.border.right,
            )
        }
        _ => None,
    }
}

pub(super) fn prepare(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
    body: usize,
) -> Option<Formatted> {
    if !styles[body].unstyled || !styles.iter().any(|s| s.display == Display::Flex) {
        return None;
    }
    let mut result = Formatted::default();
    for (i, node) in doc.elements.iter().enumerate() {
        if node.attrs.get("id").is_some_and(|id| id == "log") {
            if !empty_log(node, &styles[i], body) {
                return None;
            }
            continue;
        }
        if i <= body || metadata(&node.name) {
            continue;
        }
        // An ordinary paragraph and its inline code can move the column,
        // but have no part in its available width or the checked sizes.
        if node.name == "p" && node.parent == Some(body) && styles[i].unstyled {
            result.labels.insert(i);
            for child in &node.children {
                if let Child::Element(id) = *child {
                    let code = &doc.elements[id];
                    if code.name != "code"
                        || !styles[id].unstyled
                        || !code.children.iter().all(|c| matches!(c, Child::Text(_)))
                    {
                        return None;
                    }
                    result.labels.insert(id);
                }
            }
            continue;
        }
        if result.labels.contains(&i) {
            continue;
        }
        let s = &computed[i].style;
        if node.name != "div" || !plain(s) || computed[i].text.white_space != WhiteSpace::Normal {
            return None;
        }
        if node.parent == Some(body) {
            column_width(s, &computed[body].style)?;
            if node
                .children
                .iter()
                .any(|c| matches!(c, Child::Text(t) if !css_whitespace(t)))
            {
                return None;
            }
            continue;
        }
        let parent = node.parent?;
        let column = &computed[parent].style;
        let width = column_width(column, &computed[body].style)? - s.border.left - s.border.right;
        let [Child::Text(text)] = node.children.as_slice() else {
            return None;
        };
        if s.display != Display::Block
            || !s.cross_alignment(column, 0).1
            || s.overflow != [Overflow::Visible; 2]
            || !regular_serif(&styles[i])
            || run_length(text)? > (width.to_f64() / f64::from(styles[i].font.size)) as usize
        {
            return None;
        }
        result
            .lines
            .insert(i, metrics(&styles[i], LineStyle::default()).ok()?);
    }
    if result.lines.is_empty() {
        return None;
    }
    crate::compare::only_box_sizes(doc, |i, axis| {
        axis == 1 && (styles[i].display == Display::Flex || result.lines.contains_key(&i))
    })
    .then_some(result)
}
