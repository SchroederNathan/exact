//! Expand a bounded set of detached subtrees before a single class check.
use super::{columns, css_name, skip_comments, Input, Rule, Selectors, MAX_ACTIONS};
use scraper::{ElementRef, Html};
use std::{collections::BTreeSet, fmt::Write, ops::Range};

impl<'a> Input<'a> {
    pub(super) fn choices<T>(
        &mut self,
        names: &mut BTreeSet<&'a str>,
        count: &mut usize,
        read: impl Fn(&mut Self) -> Option<T>,
    ) -> Option<(&'a str, Vec<T>)> {
        self.exact_word("for")?;
        self.expect("(")?;
        self.exact_word("let")?;
        let name = self.fresh_name(names)?;
        self.exact_word("of")?;
        self.expect("[")?;
        let mut values = vec![read(self)?];
        while self.eat(",") {
            if values.len() == MAX_ACTIONS / *count {
                return None;
            }
            values.push(read(self)?);
        }
        *count *= values.len();
        self.expect("]")?;
        self.expect(")")?;
        self.expect("{")?;
        Some((name, values))
    }

    fn create(&mut self, names: &mut BTreeSet<&'a str>, tag: &str) -> Option<&'a str> {
        let name = self.global_binding("let", names)?;
        self.expect("document.createElement(")?;
        self.exact_literal(tag)?;
        self.expect(");")?;
        Some(name)
    }

    fn append(&mut self, parent: &str, child: &str) -> Option<()> {
        self.exact_word(parent)?;
        self.expect(".appendChild(")?;
        self.exact_word(child)?;
        self.expect(");")
    }

    fn square(&mut self, name: &str, width: &str, height: &str) -> Option<&'a str> {
        for prop in [width, height] {
            self.exact_word(name)?;
            self.expect(prop)?;
            self.expect("=")?;
        }
        let size = self.literal()?;
        self.expect(";")?;
        (size.len() <= 5
            && size.bytes().all(|b| b.is_ascii_digit())
            && size.parse::<u16>().ok()? > 0)
            .then_some(size)
    }
}

fn class(value: &str) -> Option<&str> {
    (value.len() <= 64 && css_name(value)).then_some(value)
}

fn clones<'a>(input: &mut Input<'a>) -> Option<(&'a str, &'a str, String)> {
    let mut names = BTreeSet::new();
    let canvas = input.create(&mut names, "canvas")?;
    let side = input.square(canvas, ".width", ".height")?;
    let item = input.create(&mut names, "div")?;
    input.append(item, canvas)?;
    let expected = input.square(item, ".dataset.expectedWidth", ".dataset.expectedHeight")?;
    let container = input.create(&mut names, "div")?;
    input.append(container, item)?;
    let wrapper = input.global_binding("let", &mut names)?;
    input.expect("document.getElementById(")?;
    let id = input.literal()?;
    if id.is_empty() || id == "log" {
        return None;
    }
    input.expect(");")?;

    let mut count = 1;
    let (label, labels) = input.choices(&mut names, &mut count, |i| class(i.literal()?))?;
    input.exact_word(container)?;
    input.expect(".className")?;
    input.expect("=")?;
    let outer = class(input.literal()?.strip_suffix(' ')?)?;
    input.expect("+")?;
    input.exact_word(label)?;
    input.expect(";")?;

    let (flag, flags) = input.choices(&mut names, &mut count, |i| match i.word()? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    })?;
    input.exact_word(item)?;
    input.expect(".className")?;
    input.expect("=")?;
    let inner = class(input.literal()?)?;
    input.expect("+")?;
    input.expect("(")?;
    input.exact_word(flag)?;
    input.expect("?")?;
    let extra = input.literal()?;
    if inner == outer || class(extra.strip_prefix(' ')?)? == outer {
        return None;
    }
    input.expect(":")?;
    input.exact_literal("")?;
    input.expect(");")?;

    let (basis, bases) = input.choices(&mut names, &mut count, |i| {
        let value = i.literal()?;
        (value == "auto" || crate::model_names::size_keyword(value).is_some()).then_some(value)
    })?;
    input.exact_word(item)?;
    input.expect(".style.flexBasis")?;
    input.expect("=")?;
    input.exact_word(basis)?;
    input.expect(";")?;
    input.exact_word(wrapper)?;
    input.expect(".appendChild(")?;
    input.exact_word(container)?;
    input.expect(".cloneNode(true));")?;
    for _ in 0..3 {
        input.expect("}")?;
    }

    let mut output = String::new();
    for label in labels {
        for &flag in &flags {
            let suffix = if flag { extra } else { "" };
            for basis in &bases {
                write!(
                    output,
                    r#"<div class="{outer} {label}"><div class="{inner}{suffix}"
                        style="flex-basis:{basis};" data-expected-width="{expected}"
                        data-expected-height="{expected}"><canvas width="{side}"
                        height="{side}"></canvas></div></div>"#
                )
                .ok()?;
            }
        }
    }
    Some((id, outer, output))
}

pub(crate) fn expand(
    source: &str,
    html: &Html,
    rules: &[Rule],
) -> Option<(Html, Selectors, Range<usize>)> {
    let mut input = Input(source);
    let (wrapper, class, output) = match Input(source).word()? {
        "for" if rules.is_empty() => {
            let (class, output) = columns::parse(&mut input)?;
            (None, class, output)
        }
        // Only the clones have classes. No rule can reach the authored
        // wrapper, the harness log or a generated pseudo-element.
        "let" if rules.iter().all(Rule::scoped_to_classes) => {
            let (id, class, output) = clones(&mut input)?;
            (Some(id), class, output)
        }
        _ => return None,
    };
    input.expect("checkLayout(")?;
    let query = input.literal()?;
    input.expect(")")?;
    input.eat(";");
    if !skip_comments(input.0).ok()?.is_empty() || query.strip_prefix('.')? != class {
        return None;
    }
    let selectors = Selectors::stable_check(query)?;
    let fragment = Html::parse_fragment(&output);
    if !fragment.errors.is_empty() {
        return None;
    }
    let mut count = 0;
    let mut log = false;
    let mut body = None;
    let mut target = None;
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
                    && el.value().attrs.len() == 1
                    && !el.has_children()
                    && el.parent()?.id() == body? =>
            {
                let id = el.attr("id")?;
                if id == "log" {
                    log = true;
                } else if wrapper == Some(id) && target.is_none() {
                    target = Some((el.id(), count));
                } else {
                    return None;
                }
            }
            name if crate::document::metadata(name)
                && (wrapper.is_none() || el.attr("id").is_none()) =>
            {
                ()
            }
            _ => return None,
        }
    }
    let (parent, start) = if wrapper.is_some() {
        target?
    } else {
        (body?, count)
    };
    let len = fragment
        .root_element()
        .descendants()
        .skip(1)
        .filter_map(ElementRef::wrap)
        .count();
    let mut tree = html.clone();
    let root = tree.tree.extend_tree(fragment.tree).first_child()?.id();
    tree.tree.get_mut(parent)?.reparent_from_id_append(root);
    Some((tree, selectors, start..start + len))
}
