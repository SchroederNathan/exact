//! Each combination of literal values supplies one flex column before a single check.
use super::{css_name, skip_comments, Input, Selectors, MAX_ACTIONS};
use scraper::{ElementRef, Html};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

const MAX_EXPANDED_ELEMENTS: usize = 1_280;

struct Axis<'a> {
    name: &'a str,
    values: Vec<&'a str>,
    line_break: bool,
}

#[derive(Clone, Copy)]
enum Value<'a> {
    Literal(&'a str),
    Choice(usize),
}

#[derive(Default)]
struct Column<'a> {
    class: Option<&'a str>,
    attributes: BTreeMap<&'static str, &'a str>,
    style: BTreeMap<&'static str, Value<'a>>,
    text: Option<&'a str>,
    children: Vec<Column<'a>>,
}

fn token<'a>(input: &mut Input<'a>) -> Option<&'a str> {
    let mut next = Input(input.0);
    let value = next.literal()?;
    (value.len() <= 64
        && !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'.' | b'#' | b'_')))
    .then(|| {
        *input = next;
        value
    })
}

impl<'a> Column<'a> {
    fn expand(&self, axes: &[Axis<'a>], row: &mut Vec<&'a str>, html: &mut String) -> Option<()> {
        let Some((axis, rest)) = axes.split_first() else {
            return self.write(row, 0, html);
        };
        for value in &axis.values {
            row.push(value);
            self.expand(rest, row, html)?;
            row.pop();
            if axis.line_break {
                html.push_str("<br>");
            }
        }
        Some(())
    }

    fn property(&mut self, input: &mut Input<'a>, axes: &[Axis<'a>]) -> Option<()> {
        match input.word()? {
            "style" => {
                input.expect(".")?;
                let key = match input.word()? {
                    "display" => "display",
                    "flexDirection" => "flex-direction",
                    "flexBasis" if !self.style.contains_key("flex") => "flex-basis",
                    "flex" if !self.style.contains_key("flex-basis") => "flex",
                    "minHeight" => "min-height",
                    "placeContent" => "place-content",
                    "border" => "border",
                    _ => return None,
                };
                input.expect("=")?;
                let value = if let Some(literal) = token(input) {
                    Value::Literal(literal)
                } else {
                    let name = input.name()?;
                    Value::Choice(axes.iter().position(|axis| axis.name == name)?)
                };
                self.style.insert(key, value).is_none().then_some(())
            }
            "className" if self.class.is_none() => {
                input.expect("=")?;
                let class = token(input)?;
                self.class = Some(class);
                css_name(class).then_some(())
            }
            "dataset" => {
                input.expect(".")?;
                let attr = match input.word()? {
                    "expectedHeight" => "data-expected-height",
                    "expectedClientHeight" => "data-expected-client-height",
                    _ => return None,
                };
                input.expect("=")?;
                let value = token(input)?;
                self.attributes.insert(attr, value).is_none().then_some(())
            }
            "textContent" if self.text.is_none() && self.children.is_empty() => {
                input.expect("=")?;
                let text = token(input)?;
                self.text = Some(text);
                matches!(text.as_bytes(), [ch] if ch.is_ascii_alphanumeric()).then_some(())
            }
            _ => None,
        }
    }

    fn write(&self, row: &[&str], depth: usize, html: &mut String) -> Option<()> {
        let style = |key: &str| {
            self.style.get(key).map(|v| match v {
                Value::Literal(s) => *s,
                Value::Choice(axis) => row[*axis],
            })
        };
        let shape = match depth {
            0 => self.children.len() == 1 && style("display") == Some("inline-flex"),
            1 => !self.children.is_empty() && style("display") == Some("flex"),
            2 => self.text.is_some() && self.children.is_empty() && style("display").is_none(),
            _ => false,
        };
        if !shape
            || (depth == 0) != self.class.is_some()
            || (depth < 2 && !matches!(style("flex-direction"), Some("column" | "column-reverse")))
        {
            return None;
        }
        html.push_str("<div");
        if let Some(class) = self.class {
            write!(html, " class=\"{class}\"").ok()?;
        }
        for (key, value) in &self.attributes {
            write!(html, " {key}=\"{value}\"").ok()?;
        }
        html.push_str(" style=\"");
        for key in self.style.keys() {
            write!(html, "{key}:{};", style(key)?).ok()?;
        }
        html.push_str("\">");
        html.push_str(self.text.unwrap_or(""));
        for child in &self.children {
            child.write(row, depth + 1, html)?;
        }
        html.push_str("</div>");
        Some(())
    }
}

fn template<'a>(
    input: &mut Input<'a>,
    axes: &[Axis<'a>],
    names: &mut BTreeSet<&'a str>,
) -> Option<Column<'a>> {
    let mut nodes = BTreeMap::<&str, Column>::new();
    loop {
        let name = input.word()?;
        match name {
            "const" => {
                if names.len() - axes.len() == 16 {
                    return None;
                }
                let id = input.fresh_name(names)?;
                input.expect("=")?;
                let mut node = Column::default();
                if input.eat("document.createElement(") {
                    input.exact_literal("div")?;
                    input.expect(")")?;
                } else {
                    let source = nodes.get(input.name()?)?;
                    input.expect(".cloneNode()")?;
                    // A shallow clone copies attributes, including inline
                    // declarations and expectations, but no child nodes.
                    node.class = source.class;
                    node.attributes.clone_from(&source.attributes);
                    node.style.clone_from(&source.style);
                }
                nodes.insert(id, node);
            }
            "document" => {
                input.expect(".body.appendChild(")?;
                let root = nodes.remove(input.name()?)?;
                input.expect(");")?;
                return nodes.is_empty().then_some(root);
            }
            _ => {
                input.expect(".")?;
                if input.eat("appendChild(") {
                    let child = nodes.remove(input.name()?)?;
                    input.expect(")")?;
                    let parent = nodes.get_mut(name)?;
                    if parent.text.is_some() {
                        return None;
                    }
                    parent.children.push(child);
                } else {
                    nodes.get_mut(name)?.property(input, axes)?;
                }
            }
        }
        input.expect(";")?;
    }
}

fn columns(source: &str) -> Option<(Html, Selectors)> {
    let mut input = Input(source);
    let mut names = BTreeSet::new();
    let mut axes = Vec::new();
    let mut count = 1usize;
    while input.eat("for") {
        if axes.len() == 8 {
            return None;
        }
        input.expect("(")?;
        input.exact_word("let")?;
        let name = input.fresh_name(&mut names)?;
        input.exact_word("of")?;
        input.expect("[")?;
        let mut values = vec![token(&mut input)?];
        while input.eat(",") {
            if values.len() == MAX_ACTIONS {
                return None;
            }
            values.push(token(&mut input)?);
        }
        input.expect("]")?;
        input.expect(")")?;
        input.expect("{")?;
        count *= values.len();
        if count > MAX_ACTIONS {
            return None;
        }
        axes.push(Axis {
            name,
            values,
            line_break: false,
        });
    }
    if axes.is_empty() {
        return None;
    }
    let root = template(&mut input, &axes, &mut names)?;
    let mut elements = names.len() - axes.len();
    let mut has_break = false;
    for axis in axes.iter_mut().rev() {
        if !has_break && input.eat("document.body.appendChild(document.createElement(") {
            input.exact_literal("br")?;
            input.expect("));")?;
            axis.line_break = true;
            has_break = true;
            elements += 1;
        }
        elements *= axis.values.len();
        if elements > MAX_EXPANDED_ELEMENTS {
            return None;
        }
        input.expect("}")?;
    }
    input.expect("checkLayout(")?;
    let query = input.literal()?;
    input.expect(")")?;
    input.eat(";");
    if !skip_comments(input.0).ok()?.is_empty() || query.strip_prefix('.')? != root.class? {
        return None;
    }
    let selectors = Selectors::stable_check(query)?;
    let mut output = String::new();
    root.expand(&axes, &mut Vec::new(), &mut output)?;
    let fragment = Html::parse_fragment(&output);
    fragment.errors.is_empty().then_some((fragment, selectors))
}

pub(crate) fn expand(source: &str, html: &Html) -> Option<(Html, Selectors, usize)> {
    let (fragment, selectors) = columns(source)?;
    let mut count = 0;
    let mut log = false;
    let mut body = None;
    for el in html
        .root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        count += 1;
        if el.attr("class").is_some() || el.attr("style").is_some() {
            return None;
        }
        match el.value().name() {
            "html" if el.value().attrs.is_empty() => (),
            "body" if el.value().attrs.is_empty() => {
                if el.children().any(|child| {
                    child
                        .value()
                        .as_text()
                        .is_some_and(|text| !text.chars().all(crate::css::space))
                }) {
                    return None;
                }
                body = Some(el.id());
            }
            "div"
                if !log
                    && el.attr("id") == Some("log")
                    && el.value().attrs.len() == 1
                    && !el.has_children()
                    && el.parent()?.id() == body? =>
            {
                log = true
            }
            name if crate::document::metadata(name) => (),
            _ => return None,
        }
    }
    let mut tree = html.clone();
    let root = tree.tree.extend_tree(fragment.tree).first_child()?.id();
    tree.tree.get_mut(body?)?.reparent_from_id_append(root);
    Some((tree, selectors, count))
}
