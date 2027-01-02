//! Balanced columns with no measurements across continuations.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Container,
    Wrapper,
    Block,
    Text,
    CountedText,
    Paragraph,
}

fn pixels(value: &str) -> Option<f32> {
    match values::dimension(value) {
        Some((n, "px")) if n >= 0. && n.fract() == 0. => Some(n),
        _ => None,
    }
}

pub(super) fn part(
    parent: Option<&Resolved>,
    rules: &BTreeMap<String, String>,
) -> Result<Option<Part>, String> {
    let get = |name: &str| rules.get(name).map(String::as_str);
    let part = match parent.and_then(|p| p.column_part) {
        Some(Part::Block | Part::Text | Part::Paragraph) => return Err("column contents".into()),
        Some(Part::CountedText) => Part::Paragraph,
        Some(Part::Container) if get("height").is_none() => Part::Wrapper,
        Some(Part::Container | Part::Wrapper) => Part::Block,
        None if crate::model_names::auto_width_columns(get) => {
            if get("font-family").is_some() {
                Part::CountedText
            } else {
                Part::Container
            }
        }
        None if get("contain").is_none()
            && get("column-width").is_some_and(|v| v != "auto")
            && get("column-count").is_none()
            && get("font-family").is_some() =>
        {
            Part::Text
        }
        None if get("break-after").is_some() => return Err("column break".into()),
        None => return Ok(None),
    };
    if !rules.iter().all(|(key, value)| match (part, key.as_str()) {
        (_, "background" | "background-color" | "color") => true,
        (Part::CountedText, "display") => matches!(value.as_str(), "block" | "inline-block"),
        (_, "display") => value == "block",
        (
            Part::Text | Part::CountedText,
            "font-size" | "font-family" | "font-weight" | "line-height",
        ) => true,
        (Part::Text, "column-width" | "column-gap") => pixels(value).is_some(),
        (Part::Container | Part::CountedText, "column-count" | "column-width") => true,
        (Part::Container | Part::CountedText, "position") => value == "relative",
        (Part::CountedText, "column-gap") => {
            matches!(values::dimension(value), Some((n, "%")) if n.fract() == 0.)
        }
        (Part::CountedText, key) if key == "width" || flow::margin(key) => pixels(value).is_some(),
        (Part::Container, "width") => true,
        (Part::Container, "column-gap") => value == "normal" || pixels(value).is_some(),
        (Part::Block, "height" | "break-after") => true,
        (Part::Block, "contain") => value == "size",
        (
            Part::Wrapper,
            "padding-top"
            | "padding-bottom"
            | "margin-top"
            | "border-top-width"
            | "border-bottom-width",
        ) => pixels(value).is_some(),
        (
            Part::Wrapper,
            "padding-left" | "padding-right" | "border-left-width" | "border-right-width",
        ) => pixels(value) == Some(0.),
        (Part::Wrapper, key) if key.starts_with("border-") => {
            key.ends_with("-style") || key.ends_with("-color")
        }
        _ => false,
    }) {
        return Err("column style".into());
    }
    let count = || {
        get("column-count")
            .and_then(|s| s.parse::<std::num::NonZeroU16>().ok())
            .map(std::num::NonZeroU16::get)
            .ok_or("column sizing")
    };
    match part {
        Part::CountedText => {
            let (gap, _) = get("column-gap")
                .and_then(values::dimension)
                .ok_or("column sizing")?;
            if f32::from(count()? - 1) * gap >= 100. {
                return Err("column sizing".into());
            }
        }
        Part::Container => {
            let width = get("width").and_then(pixels).ok_or("column sizing")?;
            let count = count()?;
            let gap = get("column-gap")
                .and_then(pixels)
                .unwrap_or(FontStyle::default().size);
            if width < f32::from(count) + f32::from(count - 1) * gap {
                return Err("column sizing".into());
            }
        }
        Part::Block if !get("height").and_then(pixels).is_some_and(|n| n > 0.) => {
            return Err("column sizing".into());
        }
        _ => (),
    }
    Ok(Some(part))
}

fn children<'a>(doc: &'a Document<'_>, i: usize) -> impl Iterator<Item = usize> + Clone + 'a {
    doc.elements[i]
        .children
        .iter()
        .filter_map(|child| match child {
            Child::Element(i) => Some(*i),
            Child::Text(_) => None,
        })
}

fn words(children: &[Child]) -> Option<&str> {
    let [Child::Text(text)] = children else {
        return None;
    };
    let allowed = |c: char| c.is_ascii_alphanumeric() || inline_spacing::collapsible_space(c);
    (!css_whitespace(text) && text.chars().all(allowed)).then_some(text)
}

// Every admitted glyph advances one em. Identical word lengths give the
// same line breaks, so one paragraph per track balances without a split.
fn whole_paragraphs(doc: &Document<'_>, i: usize, count: usize) -> bool {
    let mut blocks = children(doc, i);
    if blocks.clone().count() != count {
        return false;
    }
    let paragraph = |j: usize| words(&doc.elements[j].children);
    let Some(first) = blocks.next().and_then(paragraph) else {
        return false;
    };
    let lengths = first.split_ascii_whitespace().map(str::len);
    blocks.all(|j| {
        paragraph(j).is_some_and(|text| {
            text.split_ascii_whitespace()
                .map(str::len)
                .eq(lengths.clone())
        })
    })
}

fn text_labels(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
) -> Result<BTreeSet<usize>, String> {
    let mut labels = BTreeSet::new();
    let body = doc
        .elements
        .iter()
        .position(|e| e.name == "body")
        .ok_or("column context")?;
    let counted = |i: usize| styles[i].column_part == Some(Part::CountedText);
    for (i, node) in doc.elements.iter().enumerate() {
        let s = &styles[i];
        let direct = node.parent == Some(body);
        if node.attrs.get("id").is_some_and(|id| id == "log") {
            if !flow::empty_log(doc, styles, body, i) {
                return Err("harness log".into());
            }
            continue;
        }
        if metadata(&node.name) && s.hidden && s.column_part.is_none() {
            continue;
        }
        if s.writing != Writing::default() {
            return Err("column context".into());
        }
        let b = &computed[i].style;
        let blank = || {
            node.children
                .iter()
                .all(|c| !matches!(c, Child::Text(t) if !css_whitespace(t)))
        };
        match node.name.as_str() {
            "html" if s.unstyled && blank() => (),
            "body" if s.unstyled && blank() => {
                // Spaces between inline blocks and preceding headings can
                // move a column set but cannot change local measurements.
                labels.insert(i);
            }
            name if direct
                && heading(name).is_some()
                && s.unstyled
                && children(doc, i).next().is_none() =>
            {
                labels.insert(i);
            }
            "div" if s.column_part == Some(Part::Paragraph) => (),
            "div" if matches!(s.column_part, Some(Part::Text | Part::CountedText)) => {
                let font = s.font;
                if !font.ready(doc)
                    || font.size <= 0.
                    || font.size.fract() != 0.
                    || !matches!(font.line_height, LineHeight::Factor(1.))
                {
                    return Err("font".into());
                }
                if counted(i) {
                    let n = b.column_style().count.ok_or("column sizing")?;
                    if !blank() || !whole_paragraphs(doc, i, usize::from(n.get())) {
                        return Err("column contents".into());
                    }
                    if b.display == Display::InlineBlock && !direct {
                        return Err("column context".into());
                    }
                } else if words(&node.children).is_none() || direct {
                    return Err("column contents".into());
                }
            }
            "div"
                if direct
                    && s.normal_flow_path
                    && blank()
                    && b.margin.into_iter().all(LengthValue::is_zero_px) =>
            {
                let valid = match b.size[0] {
                    LengthValue::Keyword(SizeKeyword::FitContent) => flow::only_child(doc, i)
                        .is_some_and(|j| styles[j].column_part == Some(Part::Text)),
                    LengthValue::Px(w) if w > 0. && w.fract() == 0. => {
                        children(doc, i).next().is_some() && children(doc, i).all(counted)
                    }
                    _ => false,
                };
                if !valid {
                    return Err("column context".into());
                }
            }
            _ => return Err("column context".into()),
        }
    }
    // Direct text can split across tracks. Its container's intrinsic width
    // is independent of the breaks selected during balancing.
    if !crate::compare::only_subtree_geometry(
        doc,
        |i, axis| match styles[i].column_part {
            Some(Part::Paragraph | Part::CountedText) => true,
            Some(Part::Text) => axis == 0,
            _ => false,
        },
        |i| counted(i) && computed[i].style.position == Position::Relative,
    ) {
        return Err("column geometry".into());
    }
    Ok(labels)
}

fn check_flow(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
    i: usize,
) -> Result<bool, String> {
    let direct: Vec<_> = children(doc, i).collect();
    let contained = |j: usize| styles[j].size_containment.is_some();
    let forced = |j: usize| computed[j].style.column_style().breaks[1] == ColumnBreak::Force;
    if let &[wrapper] = direct.as_slice() {
        if styles[wrapper].column_part == Some(Part::Wrapper) {
            let border = computed[wrapper].style.border;
            if border.left != LayoutUnit::ZERO || border.right != LayoutUnit::ZERO {
                return Err("column style".into());
            }
            let blocks: Vec<_> = children(doc, wrapper).collect();
            if blocks.len() > 2
                || !blocks.iter().all(|&j| contained(j) && !forced(j))
                || blocks.is_empty() && !computed[wrapper].style.margin[0].is_zero_px()
            {
                return Err("column contents".into());
            }
            return Ok(false);
        }
    }
    let Some((&last, rest)) = direct.split_last() else {
        return Err("column contents".into());
    };
    // A forced break can still follow several pieces of a taller sibling.
    // A contained last block at least as tall as every sibling keeps each
    // of them in a single track, even when columns remain unused.
    let height = |j: usize| match computed[j].style.size[1] {
        LengthValue::Px(n) => n,
        _ => 0.,
    };
    if !contained(last)
        || forced(last)
        || !rest.iter().all(|&j| forced(j) && height(j) <= height(last))
    {
        return Err("column contents".into());
    }
    Ok(computed[i].style.position == Position::Relative)
}

pub(super) fn labels(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
    generated: bool,
) -> Result<BTreeSet<usize>, String> {
    if doc.quirks
        || !doc.single_static_check()
        || doc.rules.iter().any(crate::css::Rule::reads_later_siblings)
        || generated
        || doc.rules.iter().any(crate::css::Rule::styles_first_line)
    {
        return Err("column context".into());
    }
    if styles
        .iter()
        .any(|s| matches!(s.column_part, Some(Part::Text | Part::CountedText)))
    {
        return text_labels(doc, styles, computed);
    }
    if doc.harness_log().is_some() {
        return Err("column context".into());
    }
    let mut labels = BTreeSet::new();
    let mut offsets = BTreeSet::new();
    for (i, node) in doc.elements.iter().enumerate() {
        let s = &styles[i];
        if metadata(&node.name) && s.hidden && s.column_part.is_none() {
            continue;
        }
        let direct = node.parent.is_some_and(|p| doc.elements[p].name == "body");
        if direct && node.name == "p" && s.unstyled && children(doc, i).next().is_none() {
            labels.insert(i);
            continue;
        }
        if node
            .children
            .iter()
            .any(|c| matches!(c, Child::Text(t) if !css_whitespace(t)))
            || s.writing != Writing::default()
        {
            return Err("column contents".into());
        }
        match (node.name.as_str(), s.column_part) {
            ("html" | "body", None) if s.unstyled => (),
            ("div", Some(Part::Container)) if direct => {
                if check_flow(doc, styles, computed, i)? {
                    offsets.insert(i);
                }
            }
            ("div", Some(Part::Wrapper | Part::Block)) => (),
            _ => return Err("column context".into()),
        }
    }
    if !crate::compare::only_local_geometry(
        doc,
        |i| styles[i].column_part == Some(Part::Container),
        |i| offsets.contains(&i),
    ) {
        return Err("column geometry".into());
    }
    Ok(labels)
}
