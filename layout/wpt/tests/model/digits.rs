//! At a given width, digit advances and `overflow-wrap` (CSS Text §5.5)
//! determine the line breaks. With one face and one explicit line height
//! per paragraph, the baseline cannot affect the checked block sizes.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Style {
    Other,
    Run,
    WidthInCh(f32),
}

pub(super) fn style(
    name: &str,
    rules: &BTreeMap<String, String>,
    font: FontStyle,
    writing: Writing,
) -> Style {
    let height = match font.line_height {
        LineHeight::Factor(n) => n * font.size,
        LineHeight::Px(px) => px,
        LineHeight::Normal => return Style::Other,
    };
    let block = matches!(name, "div" | "p");
    let eligible = (block || name == "span")
        && font.family == Family::Serif
        && font.weight == 400
        && writing == Writing::default()
        && (6.0..=64.0).contains(&font.size)
        && font.size.fract() == 0.
        && height >= font.size
        && height.fract() == 0.
        && rules.keys().all(|key| match key.as_str() {
            "overflow-wrap" => true,
            "width" | "font-size" | "line-height" | "font-family" | "font-weight" => block,
            _ => false,
        });
    if !eligible {
        return Style::Other;
    }
    match rules.get("width").and_then(|v| values::dimension(v)) {
        Some((n, "ch")) => Style::WidthInCh(n),
        _ => Style::Run,
    }
}

pub(super) fn paragraphs(
    doc: &Document<'_>,
    styles: &[Resolved],
    generated: bool,
) -> Result<bool, String> {
    let verified = !generated && plain_runs(doc, styles);
    if !verified
        && styles
            .iter()
            .any(|s| matches!(s.digit_style, Style::WidthInCh(_)))
    {
        return Err("font".into());
    }
    Ok(verified)
}

fn plain_runs(doc: &Document<'_>, styles: &[Resolved]) -> bool {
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
            Child::Element(i) => {
                metadata(&doc.elements[*i].name)
                    || block(*i) && digit_run(doc, styles, *i, &mut false)
            }
        })
}

// The regular serif face can kern two ones across span boundaries.
// At 64 px the pair measures 61.625 px, less than two half-em advances.
fn digit_run(doc: &Document<'_>, styles: &[Resolved], i: usize, after_one: &mut bool) -> bool {
    let node = &doc.elements[i];
    styles[i].digit_style != Style::Other
        && !node.children.is_empty()
        && node.children.iter().all(|child| match child {
            Child::Element(j) => {
                doc.elements[*j].name == "span"
                    && styles[*j].display == Display::Inline
                    && digit_run(doc, styles, *j, after_one)
            }
            Child::Text(text) => {
                !text.is_empty()
                    && text.bytes().all(|b| {
                        let kerned = *after_one && b == b'1';
                        *after_one = b == b'1';
                        b.is_ascii_digit() && !kerned
                    })
            }
        })
}
