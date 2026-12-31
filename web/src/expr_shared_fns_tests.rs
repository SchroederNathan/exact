//! A `fn` that a page prints more than once is one function, and every value stays the engine's.
use crate::expr_tests::{build, engine, pages, repository, starts};
use contract_difftest::gen::{case, Size};
use serde_json::json;
use std::{cell::Cell, collections::BTreeMap};

// Count copies even when the caller discards the text and uses only its length.
pub(super) struct Definition(String);

impl From<String> for Definition {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl std::ops::Deref for Definition {
    type Target = String;

    fn deref(&self) -> &String {
        &self.0
    }
}

impl Clone for Definition {
    fn clone(&self) -> Self {
        COPIES.set(COPIES.get() + 1);
        Self(self.0.clone())
    }
}

thread_local! {
    static COPIES: Cell<usize> = const { Cell::new(0) };
    /// Whether this test's builds print every call in place.
    pub(super) static IN_PLACE: Cell<bool> = const { Cell::new(false) };
}

fn in_place(source: &str) -> Result<String, String> {
    IN_PLACE.set(true);
    let html = build(source);
    IN_PLACE.set(false);
    html
}

/// The names and bodies of the functions a page shares.
fn shared(html: &str) -> Vec<&str> {
    let starts = html.match_indices("const ").filter(|(at, _)| {
        let name = html[at + 6..].split('=').next().unwrap();
        name.len() > 1
            && name.starts_with(['f', 'g'])
            && name[1..].bytes().all(|b| b.is_ascii_digit())
    });
    starts.map(|(at, _)| &html[at + 6..]).collect()
}

/// How often the scripts of `html` hold `text`.
fn printed(html: &str, text: &str) -> usize {
    let scripts = html.split("<script").skip(1);
    scripts.map(|script| script.matches(text).count()).sum()
}

const SOURCES: &str = r#"type Row = { id: string }
source load() -> Row[]:
  url "https://expr.example/rows"
source save() -> string:
  url "https://expr.example/save"
  method "POST"
"#;

/// A mutation and its button, which make a page's reads ordered.
const MUTATION: (&str, &str) = (
    "  mutation saved as shape string\n  action submit:\n    send saved = save()\n",
    "      button \"Save\" press=submit\n",
);

struct Page {
    html: String,
    source: String,
    /// What the engine shows for each test id.
    engine: BTreeMap<String, String>,
}

/// Pages that call generated `fn`s from three derives each, for the first `count` seeds whose page
/// shares one. A resource answers `on`, so no value is known when the page is built.
fn generated(count: usize) -> Vec<Page> {
    const THREADS: usize = 4;
    let mut found = vec![];
    for batch in 0..4 * count.div_ceil(32) as u64 {
        let seeds: Vec<_> = (batch * 32..(batch + 1) * 32).collect();
        let pages: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = seeds
                .chunks(seeds.len().div_ceil(THREADS))
                .map(|seeds| {
                    scope.spawn(|| seeds.iter().filter_map(|s| page(*s)).collect::<Vec<_>>())
                })
                .collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect()
        });
        found.extend(pages);
        if found.len() >= count {
            found.truncate(count);
            return found;
        }
    }
    panic!("too few generated programs build");
}

/// The fields of each generated type, by its name.
type Shapes<'a> = BTreeMap<&'a str, Vec<(&'a str, &'a str)>>;

/// A value of `ty`. Another `n` gives another value.
fn value(shapes: &Shapes, ty: &str, n: usize) -> String {
    if let Some(item) = ty.strip_suffix("[]") {
        let items: Vec<_> = (0..1 + n % 3).map(|k| value(shapes, item, n + k)).collect();
        return format!("[{}]", items.join(", "));
    }
    if let Some(held) = option(ty) {
        return format!("some({})", value(shapes, held, n));
    }
    match ty {
        "number" => ["2.5", "-7", "0.1", "1e21", "3"][n % 5].into(),
        "string" => ["\"a,b\"", "\" padded  \"", "\"émoji 😀\"", "\"12.5\""][n % 4].into(),
        "bool" => (n % 2 == 0).to_string(),
        shape => {
            let fields = shapes[shape].iter().enumerate();
            let fields =
                fields.map(|(k, (name, ty))| format!("{name}={}", value(shapes, ty, n + k)));
            format!("{shape}({})", fields.collect::<Vec<_>>().join(", "))
        }
    }
}

fn option(ty: &str) -> Option<&str> {
    ty.strip_prefix("option<")?.strip_suffix('>')
}

/// The text of `read`, a value of `ty`.
fn shown(shapes: &Shapes, ty: &str, read: &str, depth: usize) -> String {
    let inner = format!("x{depth}");
    if let Some(item) = ty.strip_suffix("[]") {
        let item = shown(shapes, item, &inner, depth + 1);
        return format!("(\"[\" + {read}.map({inner} => {item}).join(\",\") + \"]\")");
    }
    if let Some(held) = option(ty) {
        let held = shown(shapes, held, &inner, depth + 1);
        return format!(
            "(match {read} {{ case some({inner}) => \"some \" + {held}, case none => \"none\" }})"
        );
    }
    match shapes.get(ty) {
        Some(fields) => {
            let fields = fields
                .iter()
                .map(|(name, ty)| shown(shapes, ty, &format!("{read}.{name}"), depth));
            format!("({})", fields.collect::<Vec<_>>().join(" + \"|\" + "))
        }
        None => format!("`${{{read}}}`"),
    }
}

/// The types and `fn`s of a generated program, the derives that call each `fn` in three places,
/// and the text of each call's value.
fn calls(seed: u64) -> (String, String, Vec<String>) {
    let size = Size {
        depth: 4,
        ..Size::default()
    };
    let source = case(seed, &size).source;
    let end = source
        .find("routes ")
        .into_iter()
        .chain(source.find("component "));
    // One reading of the clock is never the next one.
    let items = source[..end.min().unwrap()].replace("performanceNow()", "1");
    let mut shapes = Shapes::new();
    for shape in items.split("type ").skip(1) {
        let (name, fields) = shape.split_once(" = {\n").unwrap();
        let fields = fields.split("\n}").next().unwrap().lines();
        let fields = fields.map(|f| f.trim().trim_end_matches(',').split_once(": ").unwrap());
        shapes.insert(name, fields.collect());
    }
    let (mut derives, mut texts) = (String::new(), vec![]);
    for function in items.lines().filter_map(|line| line.strip_prefix("fn ")) {
        let (head, _) = function.split_once(" = ").unwrap();
        let (head, result) = head.split_once(") -> ").unwrap();
        let (name, params) = head.split_once('(').unwrap();
        for call in 0..3 {
            let mut args = vec![];
            for (k, param) in params.split(", ").filter(|p| !p.is_empty()).enumerate() {
                let ty = param.split_once(": ").unwrap().1;
                let arg = format!("{name}_{call}_{k}");
                let [yes, no] = [1, 2].map(|n| value(&shapes, ty, n + call + k));
                derives.push_str(&format!("  derive {arg} = on ? {yes} : {no}\n"));
                args.push(arg);
            }
            let read = format!("{name}_{call}");
            derives.push_str(&format!("  derive {read} = {name}({})\n", args.join(", ")));
            texts.push(shown(&shapes, result, &read, 0));
        }
    }
    (items, derives, texts)
}

/// Every second page reads in order.
fn page(seed: u64) -> Option<Page> {
    let (items, derives, texts) = calls(seed);
    if texts.is_empty() {
        return None;
    }
    let (mutation, send) = if seed % 2 == 0 { ("", "") } else { MUTATION };
    let mut source = format!(
        r#"{items}
{SOURCES}
component App:
  resource rows = load() as shape Row[] else empty()
{mutation}  derive on = rows.length > 1
{derives}  view:
    column:
{send}      if on:
"#
    );
    for (k, text) in texts.iter().enumerate() {
        source.push_str(&format!("        text {text} testId=\"v{k}\"\n"));
    }
    contract::compile(&source).unwrap();
    if !starts(&source) {
        return None;
    }
    let html = build(&source);
    assert_eq!(
        in_place(&source).is_ok(),
        html.is_ok(),
        "{html:?}\n{source}"
    );
    let html = html.ok().filter(|html| !shared(html).is_empty())?;
    let ids: Vec<_> = (0..texts.len()).map(|k| format!("v{k}")).collect();
    let engine = engine(&source, &ids);
    // The engine keeps no answer that makes a derive infinite.
    let kept = engine.values().all(|text| text != "missing");
    kept.then_some(Page {
        html,
        source,
        engine,
    })
}

const APP: &str = r##"component App:
  state text = "#ff8800"
  derive shown = SHOWN
  view:
    column:
      input value=text input=edit aria-label="Colour" testId="field"
      text shown testId="shown"
  action edit(value: string):
    text = value
"##;

/// Parse, convert to OKLCH, map into sRGB, and mix, map and print.
const SHOWN: [&str; 4] = [
    "css(parse(text))",
    "`${hue(parse(text)).toFixed(2)} ${css(parse(text))}`",
    "css(gamut(parse(text)))",
    "hex(gamut(mix(parse(text), parse(\"#3366cc\"), 0.4)))",
];

fn colors(shown: &str) -> String {
    let module = repository().join("web/tests/fn-colors.contract");
    let module = std::fs::read_to_string(module).unwrap();
    format!("{module}\n{}", APP.replace("SHOWN", shown))
}

/// What `web/tests/expr-browser.test.mjs` compares in Chromium.
pub(crate) fn browser_cases() -> serde_json::Value {
    let generated: Vec<_> = generated(200)
        .iter()
        .map(|p| json!({"html": p.html, "engine": p.engine}))
        .collect();
    let pages: Vec<_> = SHOWN
        .iter()
        .map(|shown| {
            let source = colors(shown);
            let shown = ["shown".to_string()];
            let typed: Vec<_> = ["#000", "#3366cc", "#0f08", "#ff00ff80", "#fefefe", "no"]
                .iter()
                .map(|text| {
                    let source = source.replace("\"#ff8800\"", &format!("{text:?}"));
                    json!([text, engine(&source, &shown)["shown"]])
                })
                .collect();
            json!({"html": build(&source).unwrap(), "typed": typed})
        })
        .collect();
    let seeded = swapped(&build(&colors(SHOWN[0])).unwrap());
    json!({
        "generated": generated, "colors": pages, "seeded": seeded.unwrap(),
        "routes": build(ROUTE_BUILDER).unwrap(),
    })
}

/// `html` with the first two parameters of one shared function swapped.
fn swapped(html: &str) -> Option<String> {
    shared(html).into_iter().find_map(|function| {
        let (name, rest) = function.split_once("=(")?;
        let params = rest.split(')').next()?;
        let mut names: Vec<&str> = params.split(',').collect();
        (names.len() > 1).then(|| {
            names.swap(0, 1);
            html.replace(
                &format!("const {name}=({params})"),
                &format!("const {name}=({})", names.join(",")),
            )
        })
    })
}

/// Each value that a generated page shows and the engine does not.
fn differences(cases: &[Page], html: &[String]) -> Vec<String> {
    let mut out = vec![];
    for (case, found) in cases.iter().zip(pages(html, &[])) {
        for (id, wanted) in &case.engine {
            // The page run marks the ids that it was not told to expect.
            let text = found.get(id).or(found.get("error"));
            let text = text.map(|t| t.trim_start_matches("unexpected: "));
            if text != Some(wanted) {
                let source = &case.source;
                out.push(format!("{id}: page {text:?}, engine {wanted:?}\n{source}"));
            }
        }
    }
    out
}

#[test]
fn generated_functions_keep_the_engines_values() {
    let cases = generated(200);
    let html: Vec<_> = cases.iter().map(|p| p.html.clone()).collect();
    let wrong = differences(&cases, &html);
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong[0]);
    for name in ['f', 'g'] {
        let named = |html: &String| shared(html).iter().any(|f| f.starts_with(name));
        assert!(html.iter().any(named), "{name}");
    }
}

#[test]
fn swapped_parameters_of_a_shared_function_are_refused() {
    let mut cases = generated(40);
    let kept: Vec<_> = cases.iter().map(|p| p.html.clone()).collect();
    assert!(differences(&cases, &kept).is_empty());
    let seeds: Vec<_> = cases.iter().map(|p| swapped(&p.html)).collect();
    let mut seeded = seeds.iter();
    cases.retain(|_| seeded.next().unwrap().is_some());
    let seeds: Vec<_> = seeds.into_iter().flatten().collect();
    assert!(!differences(&cases, &seeds).is_empty());
}

/// A fractional `range` throws inside the body, and the page keeps what it showed before the answer.
#[test]
fn a_refusal_leaves_a_shared_function_as_it_leaves_the_body() {
    for (mutation, send) in [("", ""), MUTATION] {
        let source = format!(
            r#"fn list(n: number) -> string = range(n).map(i => `item ${{i}} of the list`).join(", ")
{SOURCES}
component App:
  resource rows = load() as shape Row[] else empty()
{mutation}  derive half = rows.length > 1 ? 0.5 : 0
  derive one = list(rows.length + half)
  derive two = list(rows.length * 2)
  derive three = list(rows.length * 3)
  view:
    column:
{send}      text `one ${{one}}` testId="one"
      text `${{two}} ${{three}}` testId="more"
"#
        );
        let refused = build(&source).unwrap();
        assert_eq!(shared(&refused).len(), 1);
        let kept = source.replace("0.5 : 0", "1 : 0");
        let all = [refused, in_place(&source).unwrap(), build(&kept).unwrap()];
        let [refused, in_place, kept] = pages(&all, &[]).try_into().unwrap();
        assert_eq!(refused, in_place);
        assert_ne!(refused, kept);
        assert!(kept["one"].contains("item 1 of the list"));
    }
}

#[test]
fn an_inlined_call_reads_its_resource_argument_once() {
    let source = format!(
        r#"{SOURCES}
fn describe(items: Row[]) -> string =
  `The list has ${{items.length}} entries and ${{items.length}} rows in total`
component App:
  resource rows = load() as shape Row[] else empty()
  derive one = describe(rows.length > 10 ? rows : [Row(id="fallback")])
  derive two = describe([Row(id=rows.length.toString())])
  derive three = describe([Row(id=(rows.length + 1).toString())])
  view:
    column:
      text one
      text two
      text three
"#
    );
    let html = build(&source).unwrap();
    let functions = shared(&html);
    assert_eq!(functions.len(), 1);
    let (_, script) = html.split_once("<script").unwrap();
    assert_eq!(script.matches("fallback").count(), 1);
    let name = functions[0].split_once('=').unwrap().0;
    assert_eq!(printed(&html, &format!("{name}(l")), 0);
}

#[test]
fn a_function_called_from_three_derives_is_printed_once() {
    let source = r#"fn label(name: string, n: number) -> string =
  n > 10 ? `${name} has more than ten items in the list` : `${name} has ${n.toFixed(2)} items in the list`

component App:
  state text = ""
  derive one = label(text, text.length + 1)
  derive two = label(text, text.length)
  derive three = label("all", text.length * 2)
  view:
    column:
      input value=text input=edit aria-label="Text"
      text one
      text two
      text three
  action edit(value: string):
    text = value
"#;
    let count = |html: &str| printed(html, "more than ten items");
    assert_eq!(count(&in_place(source).unwrap()), 3);
    COPIES.set(0);
    let html = build(source).unwrap();
    assert_eq!(COPIES.get(), 0, "shared definitions copied");
    assert_eq!(count(&html), 1);
    assert_eq!(shared(&html).len(), 1);
}

/// A known argument that decides nothing in the body stays an argument. One that decides a side
/// leaves only that side at its call.
#[test]
fn known_arguments_that_decide_nothing_leave_a_function_shared() {
    let page = |test: &str| {
        build(&format!(
            r#"fn label(name: string, n: number) -> string =
  {test} ? `${{name}} has more than ten items in the list` : `${{name}} has ${{n.toFixed(2)}} items in the list`
component App:
  state text = ""
  derive one = label("north", text.length)
  derive two = label("south", text.length + 1) + label("west", text.length + 2)
  derive three = label("east", text.length * 2)
  view:
    column:
      input value=text input=edit aria-label="Text"
      text one
      text two
      text three
  action edit(value: string):
    text = value
"#
        ))
        .unwrap()
    };
    let long = |html: &str| {
        let script = html.split_once("<script").unwrap().1;
        script.matches("more than ten items").count()
    };
    let undecided = page("n > 10");
    assert_eq!((shared(&undecided).len(), long(&undecided)), (1, 1));
    let decided = page("name == \"north\" && n > 10");
    assert_eq!(long(&decided), 1);
}

/// A call that begins its caller's body with the caller's own arguments keeps the caller shared.
#[test]
fn a_function_that_begins_with_a_call_is_printed_once() {
    let uses: String = (0..8)
        .map(|i| format!("      text describe(\"word {i}\", n)\n"))
        .collect();
    let html = build(&format!(
        r#"fn counted(a: string, n: number) -> string = n > 1 ? `${{a}} has ${{n}} of them` : `${{a}} has just one`
fn describe(a: string, n: number) -> string =
  counted(a, n) + " and " + a + (n > 3 ? ` are more than three, ${{n}}` : " are few")
component App:
  state n = 0
  state s = "q"
  action more:
    n = n + 1
    s = "r"
  view:
    column:
      button `${{n}}` press=more
{uses}      text ["a", s].map(x => x + "!").join(",")
"#
    ))
    .unwrap();
    let script = html.split_once("<script").unwrap().1;
    assert_eq!(script.matches("are more than three").count(), 1, "{script}");
}

const ROUTE_BUILDER: &str = r#"routes nav:
  home "/"
    book "/books/:id"
    photo "/photos/:id"
  notfound render=build

fn address(photo: bool, id: string) -> string =
  photo ? path("photo", id) : path("book", id)

component App:
  state seen: string[] = []
  state id = "1"
  action edit(value: string):
    id = value
  action open:
    let photo = seen.length > 0
    seen = seen.concat([address(photo, id), address(!photo, id)])
    nav = push(nav, address(photo, id))
  view:
    column:
      input value=id input=edit aria-label="Id"
      button "Open" press=open
      text top(nav).url testId="url"
      text `${seen.length}` testId="seen"
"#;

#[test]
fn a_shared_route_builder_checks_each_segment() {
    let html = build(ROUTE_BUILDER).unwrap();
    assert_eq!(shared(&html).len(), 1);
    assert!(html.contains("PathParameter:"));
    assert!(html.contains("$cc($step,"));
}

#[test]
fn a_mounted_dialog_keeps_the_route_builder_shared() {
    let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_mounted_references":true}"#;
    let source = ROUTE_BUILDER
        .replace("seen.concat([", "seen.concat([`count ${seen.length}`, ")
        .replace("nav = push(nav, address(photo, id))", "showModal(id)")
        .replace(
            "text top(nav).url testId=\"url\"",
            "dialog id=\"1\" aria-label=\"Details\":\n        text id",
        );
    let (dir, result) = crate::tests::build_app(manifest, &source, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
    let functions = shared(&html);
    assert_eq!(functions.len(), 1);
    let name = functions[0].split_once('=').unwrap().0;
    assert_eq!(printed(&html, &format!("{name}(")), 2);
    assert_eq!(printed(&html, "PathParameter:"), 1);
}

const ITEM_ROUTES: &str = r#"routes nav:
  home "/"
    item "/items/:id"
  notfound render=build
"#;

#[test]
fn a_route_builder_is_shared_inside_rows_and_match_arms() {
    let source = format!(
        r#"{ITEM_ROUTES}
fn address(id: string) -> string = path("item", id)

component App:
  state items = ["a", "b"]
  action add:
    items = items.concat(["c"])
  view:
    column:
      button "Add" press=add
      for id, i in items key=i:
        match items.at(i + 1):
          case some(next):
            text `${{i}}: ${{address(id)}} ${{address(next)}}`
          case none:
            text id
"#
    );
    let html = build(&source).unwrap();
    assert_eq!(shared(&html).len(), 1);
    assert!(html.len() < in_place(&source).unwrap().len());
}

#[test]
fn comparing_a_path_does_not_validate_a_returned_field() {
    let source = format!(
        r#"{ITEM_ROUTES}
type Item = {{ n: number, slug: string, url: string }}
fn selectedId(item: Item) -> number = path("item", item.slug) == item.url ? item.n : 0

component App:
  state item = Item(n=1, slug="a", url="/items/a")
  action open:
    nav = push(nav, path("item", `${{selectedId(item)}}`))
  action other:
    nav = replace(nav, path("item", `${{selectedId(item)}}`))
  view:
    column:
      button "Open" press=open
      button "Other" press=other
      text top(nav).url
"#
    );
    let html = build(&source).unwrap();
    assert!(!html.contains(".replace('+','%2B')"));
    assert_eq!(html.matches("PathParameter:").count(), 4);
}

#[test]
fn a_route_builder_cannot_assume_a_record_field_was_checked() {
    let source = format!(
        r#"{ITEM_ROUTES}
type Boxed = {{ n: number }}
fn address(n: number) -> string = path("item", `${{n}}`)

component App:
  state n = 1
  state boxed = Boxed(n=2)
  action open:
    nav = push(nav, address(n))
  action other:
    nav = push(nav, address(boxed.n))
  view:
    column:
      button "Open" press=open
      button "Other" press=other
      text top(nav).url
"#
    );
    let html = build(&source).unwrap();
    assert!(html.contains("PathParameter:"));
    assert!(html.contains(".replace('+','%2B')"));
    assert!(html.len() <= in_place(&source).unwrap().len());
}

#[test]
fn a_route_builder_keeps_the_short_encoding_of_numeric_text() {
    let source = format!(
        r#"{ITEM_ROUTES}
fn address(id: string) -> string = path("item", id)

component App:
  state n = 1e21
  action open:
    nav = push(nav, address(`${{n}}`))
  action next:
    nav = push(nav, address(`${{n + 1}}`))
  action bump:
    n = n + 1
  view:
    column:
      button "Open" press=open
      button "Next" press=next
      button "Bump" press=bump
      text top(nav).url
"#
    );
    let html = build(&source).unwrap();
    assert!(html.len() <= in_place(&source).unwrap().len());
    assert!(!html.contains("PathParameter:"));
}

#[test]
fn an_action_with_a_list_budget_shares_its_scalar_calls() {
    let source = r#"fn label(i: number) -> string =
  i == 0 ? "First sample in this batch" : "Another sample in this batch"
component App:
  state samples: string[] = []
  state n = 2
  view:
    column:
      button "Add" press=add
      text samples.join(",")
  action add:
    samples = samples.concat([label(n),label(n + 1),label(n + 2)])
"#;
    let count = |html: &str| html.matches("First sample in this batch").count();
    assert_eq!(count(&in_place(source).unwrap()), 3);
    assert_eq!(count(&build(source).unwrap()), 1);
}

/// An action that joins lists counts every step of its turn, also those of a function it calls.
#[test]
fn an_action_and_a_derive_use_separate_list_budgets() {
    let source = r#"fn marks(n: number) -> number[] = range(n).map(i => i * 7919).filter(i => i >= 0)

component App:
  state samples: number[] = []
  state n = 2
  derive one = marks(samples.length).length
  derive two = marks(samples.length + n).length
  derive three = marks(samples.length * n).length
  view:
    column:
      button "Add" press=add
      text `${one} ${two} ${three}`
  action add:
    samples = JOIN
"#;
    for (join, called) in [("marks(n)", true), ("samples.concat(marks(n))", false)] {
        let html = build(&source.replace("JOIN", join)).unwrap();
        // An action refuses what a derive does not, so it calls a function of its own.
        assert_eq!(html.contains("f0("), called, "{join}");
        assert_eq!(html.matches("7919").count(), 2, "{join}");
    }
}

#[test]
fn nested_calls_spend_one_list_budget() {
    let html = build(
        r#"fn marks(n: number) -> number[] =
  range(n).map(i => i * 7919).filter(i => i >= 0)
fn batch(n: number) -> number[] =
  marks(n).concat(marks(n + 1))
component App:
  state samples: number[] = []
  state size = 8191
  view:
    column:
      text `${samples.length}` testId="total"
      button "At" press=atLimit
      button "Over" press=over
      button "Increase" press=increment
  action atLimit:
    samples = batch(size)
  action over:
    samples = batch(size + 1)
  action increment:
    size = size + 1
"#,
    )
    .unwrap();
    assert_eq!(html.matches("7919").count(), 1);
    assert_eq!(html.matches("function $map(").count(), 1);
    let press = |index| {
        format!("{html}<script>document.currentScript.parentElement.children[0].children[{index}].onclick({{stopPropagation(){{}}}})</script>")
    };
    // The two ranges, maps, filters and final concatenation charge 4 * (2 * size + 1).
    let result = pages(&[press(1), press(2)], &["total".to_owned()]);
    assert_eq!(result[0]["total"], "16383");
    assert_eq!(result[1]["total"], "0");
}

#[test]
fn a_shared_split_spends_the_list_budget_of_its_action() {
    let html = build(
        r#"fn tags(line: string) -> string[] =
  line.split(",").filter(tag => tag != "none of these").map(tag => `tag ${tag}`)
component App:
  state line = "a,b"
  state all: string[] = []
  view:
    column:
      text `${all.length}` testId="total"
      button "Add" press=add
      button "Fill" press=fill
      button "Long" press=long
  action add:
    all = all.concat(tags(line)).concat(tags(line + ",c"))
  action fill:
    line = range(9000).map(i => "x").join(",")
  action long:
    all = all.concat(tags(line)).concat(tags(line))
"#,
    )
    .unwrap();
    assert_eq!(html.matches("none of these").count(), 1);
    let press = |presses: &[usize]| {
        let clicks: String = presses
            .iter()
            .map(|index| format!("b[{index}].onclick({{stopPropagation(){{}}}});"))
            .collect();
        format!("{html}<script>{{const b=document.currentScript.parentElement.children[0].children;{clicks}}}</script>")
    };
    let result = pages(&[press(&[1]), press(&[2, 3])], &["total".to_owned()]);
    assert_eq!(result[0]["total"], "5");
    assert_eq!(result[1]["total"], "0");
}

#[test]
fn a_page_that_calls_each_function_once_keeps_its_bytes() {
    let source = r#"fn long(name: string, n: number) -> string =
  n > 10 ? `${name} has more than ten items in the list` : `${name} has ${n.toFixed(2)} items`
fn half(n: number) -> number = n / 2

component App:
  state text = ""
  derive one = long(text, half(text.length))
  view:
    column:
      input value=text input=edit aria-label="Text"
      text one
  action edit(value: string):
    text = value
"#;
    let html = build(source).unwrap();
    assert!(shared(&html).is_empty());
    assert!(html == in_place(source).unwrap());
}

#[test]
fn a_colour_page_prints_each_long_function_once() {
    let sizes: Vec<_> = SHOWN
        .iter()
        .map(|shown| {
            let source = colors(shown);
            let (before, after) = (in_place(&source).unwrap(), build(&source).unwrap());
            println!("{shown}: {} to {} bytes", before.len(), after.len());
            assert!(after.len() < before.len(), "{shown}");
            (before.len(), after.len())
        })
        .collect();
    let (before, after) = sizes[2];
    assert!(after * 3 <= before * 2, "{after} of {before} bytes");
}

/// The keys of rows in the view and in a component's factory call the page's function.
#[test]
fn row_keys_call_a_shared_function() {
    let source = r#"fn slug(kind: string, n: number) -> string =
  n > 10 ? `${kind} after the tenth row of the list` : `${kind} row ${n.toFixed(2)} of the list`
component App:
  state n = 2
  state kind = "a"
  action more:
    n = n + 1
  view:
    column:
      button "More" press=more
      for i in range(n) key=slug(kind, i):
        text `first ${i}` testId=`first-${i}`
      for i in range(n) key=slug("b", i):
        text `second ${i}` testId=`second-${i}`
      Rows(kind=kind, n=n)
      Rows(kind="c", n=n)
component Rows(kind: string, n: number):
  view:
    column:
      for i in range(n) key=slug(kind, i):
        text `${kind} ${i}` testId=`${kind}-${i}`
      for i in range(n) key=slug("d", i):
        text `${kind} other ${i}` testId=`${kind}-other-${i}`
"#;
    let bodies = |html: &str| printed(html, "after the tenth row");
    let html = build(source).unwrap();
    let expanded = in_place(source).unwrap();
    assert!(html.contains("function _c0(k,$p)"));
    assert_eq!(bodies(&expanded), 4);
    assert_eq!((shared(&html).len(), bodies(&html)), (1, 1));
    let ids = ["first-1", "second-1", "a-1", "c-other-1"].map(String::from);
    let [shown, in_place] = pages(&[html, expanded], &ids).try_into().unwrap();
    assert_eq!(shown, in_place);
    for (id, text) in engine(source, &ids) {
        assert_eq!(shown[&id], text);
    }
}

#[test]
fn repeated_pushes_share_the_checked_move_and_leave_the_stack_live() {
    let source = format!(
        r#"{ITEM_ROUTES}
fn next(history: Router, ids: string[]) -> Router =
  match ids.at(stack(history).length-1) {{
    case some(id) => push(history, path("item", id)),
    case none => history
  }}

component App:
  state ids = ["red", "blue"]
  action forward:
    let first = next(nav, ids)
    nav = next(first, ids)
  action more:
    ids = ids.concat(["green"])
  view:
    column:
      button "Forward" press=forward
      button "More" press=more
      text top(nav).url
"#
    );
    let html = build(&source).unwrap();
    let inline = in_place(&source).unwrap();
    assert_eq!(printed(&inline, "PathParameter:"), 2);
    assert_eq!(printed(&html, "PathParameter:"), 1);
    assert!(html.len() < inline.len());
}

#[test]
fn a_view_preview_does_not_count_as_a_second_push() {
    let source = format!(
        r#"{ITEM_ROUTES}
fn next(h: Router, id: string) -> Router = push(h, path("item", id))

component App:
  state id = "red"
  action open:
    nav = next(nav, id)
  view:
    column:
      button "Open" press=open
      text top(next(nav, id)).url
"#
    );
    let html = build(&source).unwrap();
    assert!(html == in_place(&source).unwrap());
}

#[test]
fn an_inline_push_leaves_the_inner_address_shared() {
    let source = format!(
        r#"{ITEM_ROUTES}
type Boxed = {{ n: number }}
fn address(id: string) -> string = path("item", id)
fn advance(history: Router, id: string, n: number) -> Router =
  push(history, n < 50 ? address(id) : address(`${{n}}`))

component App:
  state first = "one"
  state second = "two"
  state boxed = Boxed(n=12)
  action open:
    nav = advance(nav, first, boxed.n)
  action next:
    nav = advance(nav, second, boxed.n)
  action more:
    nav = advance(nav, first, 17)
  view:
    column:
      text top(nav).url testId="url"
      button "Open" press=open
      button "Next" press=next
      button "More" press=more
"#
    );
    let html = build(&source).unwrap();
    assert_eq!(printed(&html, "PathParameter:"), 1);
    assert!(html.len() < in_place(&source).unwrap().len());
}

#[test]
fn an_inline_wrapper_can_start_with_a_shared_address() {
    let source = format!(
        r#"{ITEM_ROUTES}
fn address(id: string) -> string = path("item", id)
fn pair(id: string, other: string) -> string = address(id) + path("item", other)

component App:
  state id = "book"
  state n = 1e21
  state label = ""
  action show:
    label = address(id) + address(id) + pair(id, id) + pair(id, id) + pair(id, `${{n}}`)
    n = n + 1
  action edit(value: string):
    id = value
  view:
    column:
      input value=id input=edit aria-label="Id"
      button "Show" press=show
      text label testId="label"
"#
    );
    let html = build(&source).unwrap();
    assert!(html.contains(".replace('+','%2B')"));
    assert_eq!(printed(&html, "PathParameter:"), 2);
}

#[test]
fn pushes_share_only_calls_with_the_same_list_budget() {
    let source = format!(
        r#"{ITEM_ROUTES}
fn next(h: Router, parts: string[]) -> Router = push(h, path("item", parts.join("-")))

component App:
  state parts = ["red", "blue"]
  action open:
    nav = next(nav, parts)
  action extend:
    let longer = parts.concat(["green"])
    nav = next(nav, longer)
    parts = longer
  view:
    column:
      button "Open" press=open
      button "Extend" press=extend
      text top(nav).url
"#
    );
    let html = build(&source).unwrap();
    let inline = in_place(&source).unwrap();
    assert!(html == inline);

    let twice = source.replace("next(nav, longer)", "next(next(nav, parts), longer)");
    let html = build(&twice).unwrap();
    assert_eq!(shared(&html).len(), 1);
    assert_eq!(printed(&html, "PathParameter:"), 2);
    assert!(html.len() < in_place(&twice).unwrap().len());
}

#[test]
fn long_initial_state_preserves_lazy_boot() {
    let mut source = String::from(
        r#"component App
  state label = "abcdefghijklmnopqrstuvwxyz12"
  state open = false
  action change
    label = "changed"
    open = !open
  view
    column
      button press=change
        text label
"#,
    );
    for i in 0..220 {
        source.push_str(&format!(
            "      if open\n        text `Visible row {i} displays the current label ${{label}}`\n"
        ));
    }
    let reference = in_place(&source).unwrap();
    assert!(
        reference.contains("function _boot("),
        "unshared page, {} bytes",
        reference.len()
    );
    let shared = build(&source).unwrap();
    assert!(
        shared.contains("function _boot("),
        "shared page, {} bytes",
        shared.len()
    );
    assert!(!shared.contains("$ct_"));
}

#[test]
fn shared_strings_fold_before_emission() {
    let compiled = contract::compile(
        r#"component App
  derive same = "abcdefghijklmnopqrstuvwxyz12" == "abcdefghijklmnopqrstuvwxyz12"
  derive different = "abcdefghijklmnopqrstuvwxyz12" != "abcdefghijklmnopqrstuvwxyz123"
  view
    text `${same} ${different}`
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    for derive in &plan.derives {
        let js = super::lower(
            &plan,
            derive.body,
            &super::Scope {
                shares_fns: true,
                ..super::Scope::default()
            },
        )
        .unwrap();
        assert_eq!(js, "true");
    }
}

#[test]
fn shared_strings_store_directly() {
    let compiled = contract::compile(
        r#"routes nav
  home "/"
  notfound
component App
  state label = ""
  state count = 0
  action step
    label = "abcdefghijklmnopqrstuvwxyz12"
    nav = push(nav, path("home"))
    count = count + 1
  view
    button press=step
      text `${label} ${count}`
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let js = super::lower(
        &plan,
        plan.actions[0].body,
        &super::Scope {
            shares_fns: true,
            turns: true,
            ordered: true,
            ..super::Scope::default()
        },
    )
    .unwrap();
    assert!(js.contains("write(0,$ct_"), "{js}");
}

/// A check or a count around a constant runs with the reads, before the first write.
#[test]
fn wrapped_constants_run_before_deferred_writes() {
    let compiled = contract::compile(
        r#"routes nav
  home "/"
  notfound
component App
  state limit = 0
  state label = ""
  state count = 0
  derive top = 42
  derive title = "a constant title of more than 28 bytes"
  action step
    nav = push(nav, path("home"))
    limit = top
    label = title
    count = count + 1
  view
    button press=step
      text `${label} ${limit} ${count}`
"#,
    )
    .unwrap();
    for (development, wrappers) in [
        (false, &["finite(42,"][..]),
        (true, &["finite(42,", "$wd(0)", "$wd(1)"]),
    ] {
        let mut plan = crate::plan::Plan::new(&compiled);
        plan.facts.development = development;
        let scope = super::Scope {
            shares_fns: true,
            turns: true,
            ordered: true,
            ..super::Scope::default()
        };
        let js = super::lower(&plan, plan.actions[0].body, &scope).unwrap();
        let write = js.find("write(").unwrap();
        for wrapper in wrappers {
            let at = js.find(wrapper).expect(&js);
            assert!(at < write, "{development} {wrapper}: {js}");
        }
    }
}

/// A page without routes shares the literals of its component calls under names of two bytes.
#[test]
fn component_props_share_medium_literals_under_short_names() {
    let texts = [
        "abcdefghijklmnopqrstuvwxyz12",
        "abcdefghijklmnopqrstuvwxyz1234567890123456789012345678",
    ];
    let props = texts.map(|text| ("string", format!("{text:?}")));
    let list = (
        "string[]",
        format!("[{:?}, {:?}]", texts[0], "a second path"),
    );
    for (kind, value) in props.into_iter().chain([list]) {
        for uses in [2, 3] {
            let calls = format!("      Badge(value={value})\n").repeat(uses);
            let shown = if kind == "string" {
                "value"
            } else {
                "`${value.length}`"
            };
            let source = format!(
                "component App:\n  view:\n    column:\n{calls}
component Badge(value: {kind}):
  state open = false
  action toggle:
    open = !open
  view:
    button {shown} press=toggle
      if open:
        text \"open\"
"
            );
            let html = build(&source).unwrap();
            assert_eq!(html, in_place(&source).unwrap(), "{uses} uses of {value}");
            let script = html.rsplit("<script").next().unwrap();
            assert_eq!(script.matches("abcdefghijklmnopqrstuvwxyz12").count(), 1);
        }
    }
}

/// A literal with one use is written in place, so every file of a routed page is the one that a
/// build without shared literals makes. A lazy start or a split at a wrong place changes a file.
#[test]
fn single_use_literals_keep_routed_starts() {
    let page = |other: &str, button: &str| {
        let rows = |name: &str| -> String {
            let row = |i| {
                format!("          text \"Row {i} of the {name} takes this page over the size of an inline script\"\n")
            };
            (0..180).map(row).collect()
        };
        format!(
            r#"routes nav
  home "/" render=build
  about "/about" render=build
  notfound render=build
component App
  state before = "the first label, longer than 28 bytes"
  state open = true
  state after = "the last label, longer than 28 bytes"
  action change
    open = !open
    before = "the changed label, longer than 28 bytes"
  action follow(url: string)
    nav = go(nav, url)
  {other}
  view
    column navigationKey=`${{top(nav).id}}` navigate=follow
      link "About" href="/about"
      if top(nav).name == "home"
        column
          button before press=change
          {button}
          if open
            text after
{}      if top(nav).name == "about"
        column
          text after
{}"#,
            rows("first page"),
            rows("second page"),
        )
    };
    let away = "action away\n    nav = go(nav, \"/about\")";
    let sources = [
        (
            "function _boot(_s",
            page(away, "button \"Away\" press=away"),
        ),
        ("verifiedRegion(", page("", "")),
    ];
    let files = |source: &str, place: bool| {
        let (_dir, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        IN_PLACE.set(place);
        let site = crate::prepare(&request);
        IN_PLACE.set(false);
        site.unwrap().files
    };
    for (start, source) in sources {
        let shared = files(&source, false);
        let holds = |bytes: &Vec<u8>| String::from_utf8_lossy(bytes).contains(start);
        assert!(shared.values().any(holds), "{start}");
        assert!(shared == files(&source, true), "{start}");
    }
}

/// The name of a text is shorter than the text. An action that several buttons share still
/// becomes one function, so its text has one use.
#[test]
fn long_texts_count_where_actions_are_shared() {
    let buttons = "      button \"Mark\" press=mark\n".repeat(8);
    let source = format!(
        r#"component App
  state marks = 0
  state note = ""
  action mark
    marks = marks + 1
    note = "the changed note, longer than 28 bytes"
  view
    column
      text `${{note}} ${{marks}}`
      if marks > 2
        text "more"
      for n in [1, 2, 3] key=n
        text `${{n}}`
{buttons}"#
    );
    assert_eq!(build(&source).unwrap(), in_place(&source).unwrap());
}

/// Every place that a page's start records moves with the literals written before it.
#[test]
fn boot_places_move_with_written_literals() {
    use crate::region_tx::{Writer, TX_BOOT_MARK};
    let compiled = contract::compile("component App\n  view\n    text \"x\"\n").unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let tail = "})();</script>";
    let parts = |text: &dyn Fn(usize) -> String| {
        let gap = Cell::new(0);
        let gap = || {
            gap.set(gap.get() + 1);
            format!("f({});", text(gap.get()))
        };
        let mut js = String::from(super::SCRIPT_START);
        let root = js.len();
        let mut boot = crate::tx_lazy::Boot::default();
        js += &gap();
        boot.remove = Some(js.len() - root);
        js += &gap();
        let session = js.len();
        boot.session = session - root;
        js += &gap();
        boot.nav = Some(js.len() - session);
        js += &gap();
        boot.session_len = js.len() - session;
        js += &format!("{}{}{}{}", gap(), Writer::MAKE, gap(), Writer::PAINT);
        js += &format!("{}{}{}", gap(), Writer::REUSE, gap());
        boot.writer = Writer::record(&mut js);
        boot.writer.relative_to(js.len());
        js += TX_BOOT_MARK;
        let split = js.len();
        js += &gap();
        let removal = js.len();
        js += &gap();
        let startup = js.len();
        js += &gap();
        let end = js.len();
        boot.split = Some(end - split);
        boot.tail_remove = Some(end - removal);
        boot.startup = Some(end - startup);
        (js + tail, boot, end)
    };
    let places = |mut boot: crate::tx_lazy::Boot| {
        let writer = std::cell::RefCell::new(Vec::new());
        boot.writer.map_offsets(|at| {
            writer.borrow_mut().push(at);
            at
        });
        let session = [boot.session, boot.session_len];
        let tail = [boot.split, boot.tail_remove, boot.startup];
        (writer.take(), session, [boot.remove, boot.nav], tail)
    };
    let text = |gap: usize| format!("\"{}\"", "x".repeat(30 + gap));
    let (mut script, mut boot, end) =
        parts(&|gap| super::fns::intern_const_table(&plan, &text(gap)));
    assert!(script.contains("$ct_"));
    super::fns::definitions(&plan, &mut script, |expansion| boot.expand(expansion, end));
    let (written, expected, _) = parts(&text);
    assert_eq!(script, written);
    assert_eq!(places(boot), places(expected));
}

#[test]
fn list_calls_share_their_code_and_charge_the_callers_counter() {
    let source = r#"component App:
  state tags: string[] = []
  state total = 0
  action north:
    total = total + tags.concat(tags).length
    tags = tags.includes("north") ? tags.slice(0, 1) : tags
  action south:
    total = total + tags.concat(tags).length
    tags = tags.includes("south") ? tags : tags.slice(0, 1)
  view:
    column:
      button "North" press=north
      button "South" press=south
      text `${tags.length}:${total}`
"#;
    let html = build(source).unwrap();
    for name in ["$ci", "$cs", "$cc"] {
        assert_eq!(html.matches(&format!("function {name}(")).count(), 1);
        let calls = html.replace(&format!("function {name}("), "");
        assert_eq!(calls.matches(&format!("{name}($step,")).count(), 2);
    }

    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let scope = crate::expr::Scope {
        turns: true,
        ..Default::default()
    };
    let [north, south] =
        [0, 1].map(|i| crate::expr::lower(&plan, plan.actions[i].body, &scope).unwrap());
    let helpers = plan
        .facts
        .expr_helpers
        .get()
        .definitions(&plan, false, true)
        .unwrap();
    crate::tests::run_js(&format!(
        r#"{helpers}
const assert = require('node:assert/strict');
const north = () => {{ {north} }}, south = () => {{ {south} }};
const writes = [], write = (i, v) => writes.push([i, v]);
// Concatenation leaves two steps. The first match costs one, the slice one more.
const s0 = Array(32767).fill('east'), s1 = 0, finite = x => x;
s0[0] = 'north';
north();
assert.deepEqual(writes, [[1, 65534], [0, ['north']]]);
writes.length = 0;
s0[0] = 'east';
s0[1] = 'north';
s0[2] = 'south';
assert.throws(north, /IterationLimit/);
assert.deepEqual(writes, []);
assert.throws(south, /IterationLimit/);
assert.deepEqual(writes, []);"#
    ));
}

#[test]
fn a_route_builder_used_by_a_granted_command_is_shared() {
    let source = ROUTE_BUILDER.replace(
        "seen = seen.concat([address(photo, id), address(!photo, id)])",
        "seen = seen.concat([`item ${seen.length}`])\n    copyText(address(!photo, id))",
    );
    assert!(build(&source).unwrap_err().contains("clipboard.write"));
    let manifest =
        r#"{"app":{"id":"dev.exact.books","name":"Books"},"grants":["clipboard.write"]}"#;
    let (dir, result) = crate::tests::build_app(manifest, &source, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
    assert_eq!(shared(&html).len(), 1);
    assert!(html.contains("PathParameter:"));
}

#[test]
fn share_a_route_change_before_a_checked_push() {
    let source = format!(
        r#"{ITEM_ROUTES}
type Choice = {{ resetFirst: bool, id: number }}
fn address(id: string) -> string = path("item", id)
fn visit(history: Router, choice: Choice, clear: bool) -> Router =
  let start = clear ? reset(history, "/") : history
  push(start, address(`${{choice.id}}`))

component App:
  state book = Choice(resetFirst=true, id=3)
  state card = Choice(resetFirst=false, id=4)
  action open:
    nav = visit(nav, book, book.resetFirst)
  action next:
    nav = visit(nav, book, book.resetFirst)
    book = card
  view:
    column:
      button "Open" press=open
      button "Next" press=next
      text top(nav).url
"#
    );
    let html = build(&source).unwrap();
    assert_eq!(printed(&html, "PathParameter:"), 1);
    assert_eq!(printed(&html, "routeNext(\"push\","), 1);
    assert!(html.len() < in_place(&source).unwrap().len());
}

#[test]
fn a_label_of_the_given_stack_is_shared() {
    let source = r#"routes nav:
  home "/"
    item "/item"
  notfound render=build
fn label(history: Router, name: string) -> string =
  let active = top(history)
  let parent = stack(history).at(-2) ?? active
  `${name}: ${parent.name} / ${active.name} (${stack(history).length})`

component App:
  state saved = nav
  action open:
    nav = push(nav, "/item")
  view:
    column:
      button "Open" press=open
      text label(nav, "Now") testId="now"
      text label(saved, "Start") testId="start"
      text label(nav, "End") testId="end"
"#;
    let html = build(source).unwrap();
    assert_eq!(shared(&html).len(), 1);
    let plain = in_place(source).unwrap();
    assert!(html.len() < plain.len());
    let ids = ["now", "start", "end"].map(str::to_owned);
    let [shared, plain] = pages(&[html, plain], &ids).try_into().unwrap();
    assert_eq!(shared, plain);
    assert_eq!(shared["now"], "Now: home / home (1)", "{shared:?}");
}

#[test]
fn shared_strings_in_view_and_action_are_counted_together() {
    use super::fns::{definitions, intern_const_table};

    let compiled = contract::compile("component App\n  view\n    text \"x\"\n").unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let once = intern_const_table(&plan, r#""a long string only used once in an action""#);
    let both = intern_const_table(
        &plan,
        r#""a long string shared by the action and the view that pays for a binding""#,
    );
    let mut script =
        format!("const view=()=>render({both});function action(){{write({once},{both},{both})}}");
    let defs = definitions(&plan, &mut script, |_| {});
    assert!(
        defs.starts_with("const $k0=\"a long string shared"),
        "{defs}"
    );
    assert!(!defs.contains("only used once"), "{defs}");
    assert!(script.contains("only used once"));
}
