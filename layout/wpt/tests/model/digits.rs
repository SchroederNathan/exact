//! CSS Text §5.5. With one face and an explicit line height throughout
//! each paragraph, glyph advances determine wrapping and the position of
//! the baseline cannot affect the checked block sizes.
use super::*;

pub(super) fn style(
    name: &str,
    rules: &BTreeMap<String, String>,
    font: FontStyle,
    writing: Writing,
) -> bool {
    let height = match font.line_height {
        LineHeight::Factor(n) => n * font.size,
        LineHeight::Px(px) => px,
        LineHeight::Normal => return false,
    };
    let block = matches!(name, "div" | "p");
    (block || name == "span")
        && font.family == Family::Serif
        && font.weight == 400
        && writing == Writing::default()
        && (6.0..=64.0).contains(&font.size)
        && font.size.fract() == 0.
        && height > 0.
        && height.fract() == 0.
        && rules.keys().all(|key| match key.as_str() {
            "overflow-wrap" => true,
            "width" | "font-size" | "line-height" | "font-family" | "font-weight" => block,
            _ => false,
        })
}

pub(super) fn paragraphs(doc: &Document<'_>, styles: &[Resolved]) -> bool {
    let Some(body) = doc.elements.iter().position(|node| node.name == "body") else {
        return false;
    };
    let block =
        |i: usize| doc.elements[i].parent == Some(body) && styles[i].display == Display::Block;
    !doc.quirks
        && doc.single_static_check()
        && doc.stable_when_logging()
        && inline_spacing::plain_block(&styles[0])
        && inline_spacing::plain_block(&styles[body])
        && !doc.rules.iter().any(crate::css::Rule::styles_first_line)
        && crate::compare::only_box_sizes(doc, |i, _| block(i))
        && doc.elements[body].children.iter().all(|child| match child {
            Child::Text(text) => css_whitespace(text),
            Child::Element(i) => block(*i) || metadata(&doc.elements[*i].name),
        })
        && doc
            .elements
            .iter()
            .enumerate()
            .skip(body + 1)
            .all(|(i, node)| {
                metadata(&node.name)
                    || styles[i].digit_style
                        && (block(i) || styles[i].display == Display::Inline)
                        && node.children.iter().all(|child| match child {
                            Child::Element(_) => true,
                            Child::Text(t) => t.bytes().all(|b| b.is_ascii_digit()),
                        })
            })
}
