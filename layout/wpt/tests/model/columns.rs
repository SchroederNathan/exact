//! Balanced columns with no measurements across continuations.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Container,
    Wrapper,
    Block,
    Text,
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
        Some(Part::Block | Part::Text) => return Err("column contents".into()),
        Some(Part::Container) if get("height").is_none() => Part::Wrapper,
        Some(Part::Container | Part::Wrapper) => Part::Block,
        None if get("column-width").is_some_and(|v| v != "auto")
            && get("column-count").is_none()
            && get("contain").is_none()
            && get("font-family").is_some() =>
        {
            Part::Text
        }
        None if get("column-count").is_some()
            && matches!(get("column-width"), None | Some("auto"))
            && get("contain").is_none() =>
        {
            Part::Container
        }
        None if get("break-after").is_some() => return Err("column break".into()),
        None => return Ok(None),
    };
    if !rules.iter().all(|(key, value)| match (part, key.as_str()) {
        (_, "background" | "background-color" | "color") => true,
        (_, "display") => value == "block",
        (Part::Text, "font-size" | "font-family" | "font-weight" | "line-height") => true,
        (Part::Text, "column-width" | "column-gap") => pixels(value).is_some(),
        (Part::Container, "column-count" | "column-width" | "width") => true,
        (Part::Container, "column-gap") => value == "normal" || pixels(value).is_some(),
        (Part::Container, "position") => value == "relative",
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
    match part {
        Part::Container => {
            let width = get("width").and_then(pixels).ok_or("column sizing")?;
            let count = get("column-count")
                .and_then(|s| s.parse::<std::num::NonZeroU16>().ok())
                .ok_or("column sizing")?
                .get();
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

fn children<'a>(doc: &'a Document<'_>, i: usize) -> impl Iterator<Item = usize> + 'a {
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

fn text_labels(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
) -> Result<BTreeSet<usize>, String> {
    let text = |i: usize| styles[i].column_part == Some(Part::Text);
    for (i, node) in doc.elements.iter().enumerate() {
        let s = &styles[i];
        if metadata(&node.name) && s.hidden && s.column_part.is_none() {
            continue;
        }
        if s.writing != Writing::default() {
            return Err("column context".into());
        }
        let direct = node.parent.is_some_and(|p| doc.elements[p].name == "body");
        let b = &computed[i].style;
        match node.name.as_str() {
            "html" | "body" if s.unstyled => (),
            "div"
                if direct
                    && s.normal_flow_path
                    && b.size[0] == LengthValue::Keyword(SizeKeyword::FitContent)
                    && b.margin.into_iter().all(LengthValue::is_zero_px)
                    && flow::only_child(doc, i).is_some_and(text) =>
            {
                ()
            }
            "div" if text(i) && !direct => {
                let font = s.font;
                if !font.ready(doc)
                    || font.size <= 0.
                    || font.size.fract() != 0.
                    || !matches!(font.line_height, LineHeight::Factor(1.))
                {
                    return Err("font".into());
                }
                if words(&node.children).is_none() {
                    return Err("column contents".into());
                }
            }
            _ => return Err("column context".into()),
        }
    }
    // A paragraph can split across tracks. Its container's intrinsic width
    // is independent of the breaks selected during balancing.
    if !crate::compare::only_subtree_geometry(doc, |i, axis| text(i) && axis == 0, |_| false) {
        return Err("column geometry".into());
    }
    Ok(BTreeSet::new())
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
        || !doc.stable_when_logging()
        || generated
        || doc.rules.iter().any(crate::css::Rule::styles_first_line)
    {
        return Err("column context".into());
    }
    if styles.iter().any(|s| s.column_part == Some(Part::Text)) {
        return text_labels(doc, styles, computed);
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
