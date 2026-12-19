//! A final body script forces layout before changing a flex size.
use super::{
    css_name, skip_comments, stable_targets, Document, Input, ParsedScript, ScriptAction, Selectors,
};

pub(crate) enum Edit {
    Padding { item: usize, value: String },
}

fn padding(input: &mut Input<'_>, doc: &Document<'_>) -> Option<Edit> {
    input.expect("document.getElementById(")?;
    let id = input.literal()?;
    input.expect(").offsetHeight;")?;
    input.expect("document.getElementById(")?;
    input.exact_literal(id)?;
    input.expect(").style.padding")?;
    input.expect("=")?;
    let value = input.literal()?;
    input.expect(";")?;
    let px = value.strip_suffix("px")?;
    if id.is_empty() || !px.bytes().all(|b| b.is_ascii_digit()) || px.parse::<u16>().is_err() {
        return None;
    }
    let item = doc.unique_id(id)?;
    // A physical shorthand can move past logical longhands in the inline
    // declaration order. The browser reading stores only physical sides.
    let style = doc.cascades().nth(item)?.ok()?;
    if [
        "padding-inline-start",
        "padding-inline-end",
        "padding-block-start",
        "padding-block-end",
    ]
    .iter()
    .any(|name| style.get(name).is_some())
    {
        return None;
    }
    Some(Edit::Padding {
        item,
        value: value.into(),
    })
}

pub(crate) fn before_load(source: &str, doc: &Document<'_>) -> Option<ParsedScript> {
    let mut input = Input(source);
    let edit = padding(&mut input, doc)?;
    let body = doc.elements.iter().find(|e| e.name == "body")?;
    let mut check = Input(body.attrs.get("onload")?);
    check.expect("checkLayout(")?;
    let query = check.literal()?;
    check.expect(")")?;
    check.eat(";");
    if !skip_comments(input.0).ok()?.is_empty()
        || !skip_comments(check.0).ok()?.is_empty()
        || !css_name(query.strip_prefix('.')?)
        || !stable_targets(doc)
    {
        return None;
    }
    Some(ParsedScript {
        actions: vec![
            ScriptAction::ForceLayout,
            ScriptAction::Flex(edit),
            ScriptAction::Check {
                selectors: Selectors::stable_check(query)?,
                done: true,
            },
        ],
        has_done_call: false,
        guard: None,
        grid_resize: None,
    })
}
