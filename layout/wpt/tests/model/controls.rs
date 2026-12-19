//! Form controls whose checked sizes are independent of native text metrics.
use super::{
    css_whitespace, parity, values, BTreeMap, Child, Display, Document, FloatSide, LengthValue,
    Position, Resolved, SizeKeyword, VerticalAlign, WhiteSpace, Writing,
};
use crate::{document::form_control, mutations::ScriptAction};

fn pixel(value: &str) -> bool {
    matches!(values::dimension(value), Some((_, "px")))
}

fn box_declaration(name: &str, value: &str) -> bool {
    match name {
        "box-sizing" | "background" | "background-color" | "color" => true,
        key if key.starts_with("border-") => true,
        key if key.starts_with("margin-") || key.starts_with("padding-") => pixel(value),
        _ => false,
    }
}

fn button_defaults(rules: &mut BTreeMap<String, String>) {
    // Pinned Chrome supplies each edge independently of the author's other edges.
    for (side, padding) in [
        ("top", "1px"),
        ("right", "6px"),
        ("bottom", "1px"),
        ("left", "6px"),
    ] {
        for (property, value) in [
            (format!("padding-{side}"), padding),
            (format!("border-{side}-width"), "2px"),
            (format!("border-{side}-style"), "outset"),
        ] {
            rules.entry(property).or_insert_with(|| value.into());
        }
    }
}

pub(super) fn declarations(
    name: &str,
    item: bool,
    rules: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let display = rules.get("display").map(String::as_str);
    let button = name == "button" && matches!(display, Some("flex" | "grid"));
    if button || item {
        if !rules.iter().all(|(key, value)| match key.as_str() {
            "display" => button,
            "flex-direction" => display == Some("flex"),
            "grid-template-columns" => {
                display == Some("grid") && value.split_ascii_whitespace().all(pixel)
            }
            "row-gap" | "column-gap" => button && pixel(value),
            "width" | "height" => value == "auto" || pixel(value),
            "border-spacing" => false,
            _ => box_declaration(key, value),
        }) {
            return Err("form control".into());
        }
        if button {
            button_defaults(rules);
        }
        return Ok(());
    }
    let edges = ["top", "right", "bottom", "left"].into_iter().all(|side| {
        rules.contains_key(&format!("padding-{side}"))
            && rules.contains_key(&format!("border-{side}-width"))
            && rules.contains_key(&format!("border-{side}-style"))
    });
    if edges
        && rules.contains_key("width")
        && rules.contains_key("height")
        && rules.iter().all(|(name, value)| match name.as_str() {
            "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height" => {
                value == "stretch" || pixel(value)
            }
            _ => box_declaration(name, value),
        })
    {
        Ok(())
    } else {
        Err("form control".into())
    }
}

pub(super) fn prepare(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &mut [parity::Computed],
    generated: bool,
) -> Result<(), String> {
    let elements = &doc.elements;
    let mut controls = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| form_control(&e.name))
        .peekable();
    if controls.peek().is_none() {
        return Ok(());
    }
    let body = elements
        .iter()
        .position(|e| e.name == "body")
        .ok_or("form control")?;
    let local = crate::compare::only_local_geometry(doc, |id| id > body, |_| false);
    if generated
        || !local
        || !doc.stable_when_logging()
        || !styles[0].unstyled
        || !styles[body].unstyled
        || doc.actions.iter().any(|action| match action {
            ScriptAction::Check { .. } => false,
            ScriptAction::SetStyle { prop, .. } => prop != "box-sizing",
            _ => true,
        })
    {
        return Err("form control".into());
    }
    for (id, control) in controls {
        let parent = control.parent.ok_or("form control")?;
        if control.name == "button" && matches!(styles[id].display, Display::Flex | Display::Grid) {
            if parent != body
                || !doc.actions.is_empty()
                || styles[id].writing != Writing::default()
                || !control.children.iter().all(|child| match child {
                    Child::Text(text) => css_whitespace(text),
                    Child::Element(i) => {
                        matches!(elements[*i].name.as_str(), "div" | "span")
                            && styles[*i].writing == Writing::default()
                            && elements[*i].children.is_empty()
                    }
                })
            {
                return Err("form control".into());
            }
            // HTML §15.5.3 keeps the computed display but fits an automatic
            // inline size to the contents even on a block-level button.
            let width = &mut computed[id].style.size[0];
            if *width == LengthValue::Auto {
                *width = LengthValue::Keyword(SizeKeyword::FitContent);
            }
            continue;
        }
        let container = &computed[parent].style;
        let isolated = elements[parent].children.iter().all(|child| match child {
            Child::Element(child) => *child == id,
            Child::Text(text) => css_whitespace(text),
        });
        if !isolated
            || !control.children.is_empty()
            || styles[id].hidden
            || styles[id].writing != Writing::default()
            || elements[parent].parent != Some(body)
            || container.display != Display::InlineBlock
            || container.position != Position::Static
            || container.writing != Writing::default()
            || container.float != FloatSide::None
            || container.is_scroll_container()
            || computed[parent].text.white_space != WhiteSpace::Normal
            || styles[parent].vertical_align != VerticalAlign::Top
            || !container
                .size
                .into_iter()
                .all(LengthValue::is_nonneg_finite_px)
            || container.min_size != [LengthValue::Auto; 2]
            || container.max_size != [LengthValue::Auto; 2]
        {
            return Err("form control".into());
        }
    }
    Ok(())
}
