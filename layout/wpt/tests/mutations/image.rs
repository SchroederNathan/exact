//! A final script sets one image source before the load check.
use super::{
    global_variable_name, skip_comments, stable_targets, Document, ElementRef, Input, ParsedScript,
    ScriptAction, Selectors,
};

// HTML named access follows existing Window properties. Exclude the remaining
// lowercase names on the pinned Window and harness after the common checks.
fn named_image(id: &str) -> bool {
    const GLOBALS: &str =
        "alert atob blur btoa close confirm constructor escape external find focus \
        locationbar menubar navigation open origin performance personalbar print prompt \
        scheduler scroll scrollbars statusbar stop timeout toolbar unescape viewport when";
    global_variable_name(id)
        && id.bytes().all(|b| b.is_ascii_lowercase())
        && !GLOBALS.split_ascii_whitespace().any(|word| word == id)
}

fn program(doc: &Document<'_>, id: &str, src: &str, selectors: Selectors) -> Option<ParsedScript> {
    let index = doc.unique_id(id)?;
    let image = &doc.elements[index];
    if image.name != "img"
        || ["src", "alt", "width", "height"]
            .iter()
            .any(|&key| image.attrs.contains_key(key))
        || !src.ends_with(".png")
        || src.contains("//")
        || !stable_targets(doc)
    {
        return None;
    }
    let [root] = doc.select_indices(&selectors).try_into().ok()?;
    if root != index && !doc.ancestors(index).any(|i| i == root) {
        return None;
    }
    Some(ParsedScript {
        actions: vec![
            ScriptAction::LoadImage {
                index,
                src: src.into(),
            },
            ScriptAction::Check {
                selectors,
                done: true,
            },
        ],
        has_done_call: false,
        guards: vec![],
        grid_resize: None,
    })
}

fn check(input: &mut Input<'_>) -> Option<Selectors> {
    input.expect("checkLayout(")?;
    let selector = input.literal()?;
    input.expect(")")?;
    input.eat(";");
    if selector == "img" {
        Selectors::parse(selector).ok()
    } else {
        Selectors::stable_check(selector)
    }
}

pub fn before_load(source: &str, doc: &Document<'_>) -> Option<ParsedScript> {
    let mut input = Input(source);
    let id = input.word()?;
    if !named_image(id) {
        return None;
    }
    input.expect(".src")?;
    input.expect("=")?;
    let mut src = input.literal()?;
    if input.eat("+") {
        src = src.strip_suffix('?')?;
        input.expect("Math.random()")?;
    }
    input.expect(";")?;
    input.exact_word(id)?;
    input.expect(".offsetTop;")?;
    let body = ElementRef::Body.resolve(doc)?;
    let mut handler = Input(doc.elements[body].attrs.get("onload")?);
    let selectors = check(&mut handler)?;
    if !skip_comments(handler.0).ok()?.is_empty() || !skip_comments(input.0).ok()?.is_empty() {
        return None;
    }
    program(doc, id, src, selectors)
}
