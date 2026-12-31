use crate::expr_tests::{build, engine, pages};

/// A `fn` whose body maps a list, called with the caller's map index: the
/// body's callback must not take the name the caller's index has.
#[test]
fn a_fn_with_a_map_called_in_a_map_keeps_the_callers_index() {
    let source = r#"fn row(i: number) -> string = range(2).map(c => `${c * 10 + 10 + i}`).join(",")
component App:
  state n = 2
  derive grid = range(n).map((r, i) => row(i)).join("|")
  view:
    text grid testId="grid"
"#;
    let ids = ["grid".to_owned()];
    let [shown] = pages(&[build(source).unwrap()], &ids).try_into().unwrap();
    assert_eq!(shown["grid"], "10,20|11,21");
    assert_eq!(engine(source, &ids), shown);
}

#[test]
fn shared_arithmetic_in_scalar_labels_and_actions() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 1
  action more:
    n = score(n, 3)
  view:
    column:
      text `${n} ${score(n, 5)} ${score(n, 6)} ${score(n, 7)}` testId="score"
      button "More" press=more
"#;
    assert_eq!(contract::compile(source).unwrap().functions.len(), 1);
    let html = build(source).unwrap();
    let ids = ["score".to_owned()];
    let labels = engine(source, &ids);
    assert_eq!(labels["score"], "1 115 132 149");
    assert!(html.contains(&labels["score"]), "{html}");
    assert!(html.contains("(s0*31)"), "a simple read needs no wrapper");
}

#[test]
fn arithmetic_in_a_callback_binds_the_computed_argument_once() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 2
  derive label = range(n).map(i => score(i + 1, 5) + score(i, 3) - score(i, 2)).join("|")
  view:
    text label testId="label"
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let js = super::expr(&crate::plan::Plan::new(&plan), plan.derives[0].body).unwrap();
    assert_eq!(js.matches("+1)").count(), 1, "{js}");
    let ids = ["label".to_owned()];
    let [shown] = pages(&[build(source).unwrap()], &ids).try_into().unwrap();
    assert_eq!(shown["label"], "132|162", "{shown:?}");
    assert_eq!(engine(source, &ids), shown);
}

#[test]
fn shared_calls_in_a_live_derive_keep_nested_arguments_in_scope() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 2
  derive label = `${score(score(n + 1, 2), n + 3)} ${score(n + 1, score(n + 2, n + 1))}`
  action more:
    n = n + 1
  view:
    column:
      text label
      button "More" press=more
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let js = super::expr(&crate::plan::Plan::new(&plan), plan.derives[0].body).unwrap();
    let run = crate::tests::run_js(&format!("const s0=2; console.log({js})"));
    assert_eq!(run, b"3924 2997\n");
}

#[test]
fn shared_arithmetic_initializes_live_state_and_folds_fixed_styles() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
fn step(x: number) -> number = x < 100 ? 200 : 400
component App:
  state n = score(1, 2)
  state base = 1
  derive size = score(base, 2)
  action more:
    n = step(n)
  view:
    column:
      text `${n} ${score(n, 5)}` width=size
      button "More" press=more
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let web = crate::plan::Plan::new(&plan);
    assert_eq!(
        crate::bindings::evaluate(&web, plan.derives[0].body),
        Some(exact_plan::Value::Number(64.))
    );
    for app in [source, &source.replace("column:", "column padding-top=n:")] {
        let page = build(app).unwrap();
        assert!(page.contains("64 2068"), "{page}");
    }
}

#[test]
fn shared_calls_keep_turn_order_and_checked_numeric_segments() {
    let source = r#"routes nav
  home "/"
    item "/items/:id"
  notfound
type Row = { n: number }
fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App
  state n = 1e21
  state row = Row(n=1)
  state out = 0
  action more
    let next = score(n, 3)
    n = 0
    out = next
  action openNum
    nav = push(nav, path("item", `${score(n, 1)}`))
  action openRow
    nav = push(nav, path("item", `${score(row.n, 1)}`))
  view
    column
      text `${out}`
      button "More" press=more
      button "Number" press=openNum
      button "Field" press=openRow
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let web = crate::plan::Plan::new(&plan);
    let mut scope = super::Scope::default();
    scope.turns = true;
    let js = |i: usize| super::lower(&web, plan.actions[i].body, &scope).unwrap();
    let (write, num, field) = (js(0), js(1), js(2));
    assert!(
        write.find('%').unwrap() < write.find("write(").unwrap(),
        "{write}"
    );
    assert!(
        num.contains(".replace('+','%2B')") && !num.contains("urlEncode("),
        "{num}"
    );
    assert!(field.contains("urlEncode("), "{field}");
}

#[test]
fn selection_count_indexes_the_selection_in_plain_and_metered_scripts() {
    let src = r#"component App:
  state visible: number[256] = []
  state selected: number[256] = []
  derive count = visible.filter(id => selected.includes(id)).length
  view:
    text count.toString()
"#;
    let raw = contract::compile(src).unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let code = raw.derives[0].body;
    let plain = super::expr(&plan, code).unwrap();
    let metered = super::lower(
        &plan,
        code,
        &super::Scope {
            page: true,
            ..Default::default()
        },
    )
    .unwrap();
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers.definitions(&plan, false, false).unwrap();
    crate::tests::run_js(&format!(
        r#"
{helpers}
const s0 = Array.from({{length:256}}, (_,i)=>i), s1 = s0.map(i=>i+256);
let pageSteps = 512, kept = 0;
function pageSize() {{ kept++; }}
function count() {{ return {metered} }}
if (count() !== 0) throw Error('disjoint pages');
pageSteps--;
try {{ count(); throw Error('undercharged'); }}
catch(e) {{ if(e.message !== 'IterationLimit') throw e; }}
s0.splice(0,256,NaN,-0,2,2,8);
s1.splice(0,256,2,NaN,2,0);
s1.includes = () => {{ throw Error('rescanned'); }};
if ({plain} !== 4 || count() !== 4 || kept !== 4) throw Error('membership');
"#
    ));
}

#[test]
fn selection_count_shares_a_length_with_another_branch() {
    let source = r#"component App:
  state visible = ["a", "b", "b"]
  state selected = ["b", "b"]
  state all = false
  derive count = (all ? visible : visible.filter(id => selected.includes(id))).length
  view:
    text count.toString()
"#;
    let raw = contract::compile(source).unwrap();
    let js = super::expr(&crate::plan::Plan::new(&raw), raw.derives[0].body).unwrap();
    let run = crate::tests::bun::run(&format!(
        "const s0=['a','b','b'],s1=['b','b'],read=s2=>{js};console.log(read(false),read(true))"
    ));
    assert_eq!(run.stdout, b"2 3\n", "{js}");
}

/// A shared list is printed once, whichever `map` or `filter` reads it, and every value stays the
/// engine's. A list that one place reads, and one that the page can change, stay where they are.
#[test]
fn repeated_constant_lists_are_printed_once() {
    let source = r##"type Entry = { glyph: string, icon: string, filled: bool, note: option<string> }

fn icons() -> Entry[] = [
  Entry(glyph="a", icon="person.crop.circle", filled=true, note=some("first")),
  Entry(glyph="b", icon="storefront.circle", filled=true, note=none),
  Entry(glyph="c", icon="plus.circle", filled=true, note=none),
  Entry(glyph="d", icon="photo.badge.plus", filled=false, note=some("fourth"))
]

fn single() -> Entry[] = [
  Entry(glyph="a", icon="single.one", filled=true, note=none),
  Entry(glyph="b", icon="single.two", filled=false, note=none),
  Entry(glyph="c", icon="single.three", filled=true, note=none),
  Entry(glyph="d", icon="single.four", filled=false, note=none)
]

fn within(glyph: string) -> string = [
  Entry(glyph="a", icon="within.one", filled=true, note=none),
  Entry(glyph="b", icon="within.two", filled=false, note=none),
  Entry(glyph="c", icon="within.three", filled=true, note=none),
  Entry(glyph="d", icon="within.four", filled=false, note=none)
].filter(x => x.glyph == glyph).map(x => x.icon).join(",")

type Row = { id: string }
type Group = { title: string, items: Row[] }

fn groups() -> Group[] = [
  Group(title="North entrance of the station by the ticket office and platform", items=[Row(id="a"), Row(id="b")]),
  Group(title="West entrance of the station by the taxi stand and bus terminal", items=[Row(id="c"), Row(id="d")])
]

source load() -> Row[]:
  url "https://expr.example/rows"
source save() -> string:
  url "https://expr.example/save"
  method "POST"

component App:
  resource rows = load() as shape Row[] else empty()
  mutation saved as shape string
  action submit:
    send saved = save()
  derive on = rows.length > 1
  derive q = on ? "a" : "d"
  derive group = groups().filter(x => x.items.map(y => y.id).includes(q)).map(x => x.title).join(",")
  derive titles = groups().map(x => x.title + q).join(",")
  derive r1 = icons().filter(x => x.glyph == q).map(x => x.icon).join(",")
  derive r2 = icons().filter(x => x.filled && x.glyph != q).map(x => x.icon).join(",")
  derive r3 = icons().map(x => `${x.glyph == q}:${x.note ?? "-"}`).join(",")
  derive one = single().filter(x => x.glyph == q).map(x => x.icon).join(",")
  derive in1 = within(q)
  derive in2 = within(on ? "b" : "c")
  derive b1 = [on ? "a branch supplies the first item, this one" : "a branch supplies the first item, that one", "the second item is long enough to be a constant list on its own", "and so is the third item"].map(x => x + q).join(",")
  derive b2 = [!on ? "a branch supplies the first item, this one" : "a branch supplies the first item, that one", "the second item is long enough to be a constant list on its own", "and so is the third item"].map(x => q + x).join(",")
  view:
    column:
      button "Save" press=submit
      if on:
        text group testId="group"
        text titles testId="titles"
        text r1 testId="r1"
        text r2 testId="r2"
        text r3 testId="r3"
        text one testId="one"
        text in1 testId="in1"
        text in2 testId="in2"
        text b1 testId="b1"
        text b2 testId="b2"
"##;
    let html = build(source).unwrap();
    for _ in 0..8 {
        assert_eq!(build(source).unwrap(), html, "two builds must agree");
    }
    let definitions: Vec<_> = html.split("const $list").skip(1).collect();
    assert_eq!(definitions.len(), 1, "{html}");
    assert!(definitions[0].contains("person.crop.circle"));
    for (text, copies) in [
        ("photo.badge.plus", 1),
        ("single.four", 1),
        ("within.four", 1),
    ] {
        assert_eq!(html.matches(text).count(), copies, "{text}\n{html}");
    }
    // The definition and its readers. The number in the name is free.
    assert!(html.matches("$list").count() >= 4, "{html}");
    let ids = [
        "r1", "r2", "r3", "one", "in1", "in2", "b1", "b2", "group", "titles",
    ]
    .map(String::from);
    let expected = engine(source, &ids);
    assert_eq!(expected["r1"], "person.crop.circle");
    assert!(expected["group"].starts_with("North"));
    let unchecked = source
        .replace(
            "  mutation saved as shape string\n  action submit:\n    send saved = save()\n",
            "",
        )
        .replace("      button \"Save\" press=submit\n", "");
    let plain = build(&unchecked).unwrap();
    assert_eq!(plain.matches("North entrance").count(), 1);
    let [shown] = pages(&[html], &ids).try_into().unwrap();
    assert_eq!(shown, expected);
}

/// The page prints each body once for the actions, which read in order, and once for the other sites.
#[test]
fn requests_and_root_timers_call_shared_functions() {
    let source = r#"type Row = { id: string }
source load(q: string) -> Row[]:
  url "https://expr.example/{q}/rows"
fn tag(kind: string, code: string) -> string =
  (kind == "tw" ? `traditional-${code}-shared-by-timers-and-requests` :
  kind == "hk" ? `hongkong-${code}-shared-by-timers-and-requests` :
  `other-${kind}-${code}-shared-by-timers-and-requests`)
fn wait(kind: string, n: number) -> number =
  kind == "tw" ? n * 3 + 71001 : kind == "hk" ? n * 5 + 200 : kind == "jp" ? n * 7 + 300 : n * 11 + 400
component App:
  state lang = "tw"
  state code = "A1"
  state armed = false
  state out = ""
  resource one = load("one") when tag(lang, "1") != "" as shape Row[] else empty()
  resource two = load("two") when tag(lang, "2") != "" as shape Row[] else empty()
  action arm:
    armed = true
    lang = "hk"
    code = "A2"
  action first:
    out = tag(lang, code)
  action second:
    out = tag(code, lang)
  task a when armed && tag(lang, "3") != "" key=tag(lang, "4"):
    after(wait(lang, 1), first)
  task b when armed && tag(lang, "5") != "" key=tag(lang, "6"):
    after(wait(lang, 2), second)
  view:
    column:
      button "Arm" press=arm
      text `${one.length} ${two.length} ${out}` testId="shown"
"#;
    let html = build(source).unwrap();
    let (_, script) = html.split_once("<script").unwrap();
    assert_eq!(script.matches("other-").count(), 2, "{script}");
    assert_eq!(script.matches("71001").count(), 1, "{script}");
    let ids = ["shown".to_owned()];
    let [shown] = pages(&[html], &ids).try_into().unwrap();
    assert_eq!(shown, engine(source, &ids));
    assert!(!shown["shown"].starts_with('0'), "{shown:?}");
}

#[test]
fn searches_share_only_the_constant_list() {
    let source = r#"type Row = { n: number }
source load() -> Row[]:
  url "https://expr.example/rows"
component App:
  resource rows = load() as shape Row[] else empty()
  derive season = rows.length > 0 ? "Summer" : "Winter"
  derive found = ["Spring", "Summer", "Autumn", "Summer"].includes(season)
  derive first = ["Spring", "Summer", "Autumn", "Summer"].indexOf(season)
  derive current = ["January", season, "August", "December"].indexOf(season)
  derive other = season + "!"
  derive missing = ["Spring", "Summer", "Autumn", "Summer"].includes(other)
  derive absent = ["Spring", "Summer", "Autumn", "Summer"].indexOf(other)
  derive fixed = ["Spring", "Summer", "Autumn", "Summer"].includes("Summer")
  view:
    text `${found} ${first} ${current} ${missing} ${absent} ${fixed}` testId="result"
"#;
    let html = build(source).unwrap();
    assert_eq!(html.matches("Autumn").count(), 1, "{html}");
    let ids = ["result".to_owned()];
    let [shown] = pages(&[html], &ids).try_into().unwrap();
    assert_eq!(shown, engine(source, &ids));
    assert_eq!(shown["result"], "true 1 1 false -1 true");
}

#[test]
fn a_search_for_a_literal_argument_leaves_no_list() {
    let source = r#"fn known(name: string) -> bool =
  ["Spring", "Summer", "Autumn", "Summer"].includes(name)
component App:
  state count = 0
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      text `${count} ${known("Summer")} ${known("Winter")}` testId="result"
"#;
    let html = build(source).unwrap();
    assert!(!html.contains("Autumn"), "{html}");
    let ids = ["result".to_owned()];
    let [shown] = pages(&[html], &ids).try_into().unwrap();
    assert_eq!(shown["result"], "0 true false");
}

#[test]
fn boolean_searches_stop_at_the_first_match_without_skipping_checks() {
    use crate::expr::{expr, lower, Scope};
    let source = r#"type Row = { id: number, images: number[] }
component Inventory:
  state rows: Row[] = []
  state selected = 2
  derive wanted = selected
  derive found = rows.some(x => x.id == 2)
  derive index = rows.map(x => x.id == wanted).indexOf(true)
  derive images = rows.some(x => x.images.length > 0)
  derive both = rows.some(x => x.id == wanted && (x.images.length > 0 || x.id == 3))
  derive checked = rows.some(x => x.id == 2 || 10 / x.id > 1)
  derive joined = (rows.length == 0 ? [true] : rows.map(x => x.id == 2)).includes(true)
  derive ratio = 10 / selected
  derive conditional = rows.some(x => x.id == 2 || x.id == ratio)
  derive direct = rows.some(x => x.id == ratio)
  view:
    text index.toString()
"#;
    let raw = contract::compile(source).unwrap();
    let mut plan = crate::plan::Plan::new(&raw);
    let read = |i: usize| expr(&plan, raw.derives[i].body).unwrap();
    crate::tests::run_js(&format!(
        r#"{finite}
const lookup=(s0,s1)=>[{found},{index},{images},{both}];
const rows=[[4,[]],[2,[1]],[2,[1]]];
Object.defineProperty(rows,2,{{get(){{throw Error("visited a later match")}}}});
for(const [list,key,want] of [[rows,2,"true,1,true,true"],[[[1,[]]],2,"false,-1,false,false"],
    [[],2,"false,-1,false,false"],[[[-0,[]]],0,"false,0,false,false"],
    [[[NaN,[]]],0,"false,-1,false,false"],[[[3,[]]],3,"false,0,false,true"]])
  if(String(lookup(list,key))!==want)throw Error("lookup "+lookup(list,key));
if(!((s0)=>{joined})([]))throw Error("other branch");
const direct=(s0,s1)=>{direct}, conditional=(s0,s1)=>{conditional};
if(direct([],0)||!conditional([[2,[]]],0))throw Error("premature read");
for(const f of [direct,conditional]){{
  try{{f([[2,[]],[3,[]]],0);throw Error("missed refusal")}}
  catch(e){{if(!e.message.includes("NonFiniteValue"))throw e}}
}}"#,
        finite = include_str!("finite.js"),
        conditional = read(8),
        direct = read(9),
        found = read(1),
        index = read(2),
        images = read(3),
        both = read(4),
        joined = read(6),
    ));
    assert!(read(5).contains(".map("));
    assert!(read(9).contains(".some("));
    let counted = |scope| lower(&plan, raw.derives[1].body, &scope).unwrap();
    let page = counted(Scope {
        page: true,
        ..Default::default()
    });
    let shared = counted(Scope {
        inherits_steps: true,
        ..Default::default()
    });
    let helpers = plan
        .facts
        .expr_helpers
        .get()
        .definitions(&plan, false, true)
        .unwrap();
    crate::tests::run_js(&format!(
        r#"{helpers}
const s0=[[2,[]],[3,[]],[2,[]]], pageSize=()=>0;
const page=pageSteps=>{page};
const shared=left=>{{
    const $step=n=>{{if((left-=n)<0)throw Error("IterationLimit")}};
    return {shared};
}};
for(const run of [page, shared]){{
    if(!run(4))throw Error("three rows and the first match");
    try{{run(3);throw Error("skipped list steps")}}
    catch(e){{if(e.message!=="IterationLimit")throw e}}
}}"#
    ));
    plan.facts.development = true;
    assert!(expr(&plan, raw.derives[1].body).unwrap().contains("$each("));
}

#[test]
fn boolean_searches_agree_with_the_engine() {
    let ids = ["hits".to_owned()];
    let mut htmls = Vec::new();
    let mut expected = Vec::new();
    for n in [0, 1, 5, 12] {
        for key in [-1, 0, 2, 5] {
            let source = format!(
                r#"component App:
  state rows = range({n}).map(i => i % 4)
  state target = {key}
  derive wanted = target
  derive hit = rows.some(x => x == wanted)
  derive index = rows.map(x => x == wanted && (x > 0 || target == 0)).indexOf(true)
  action next:
    target = target + 1
  view:
    button press=next:
      text `${{hit}} ${{index}}` testId="hits"
"#
            );
            let html = build(&source).unwrap();
            assert!(html.contains(".findIndex(") && html.contains(".some("));
            htmls.push(html);
            expected.push(engine(&source, &ids));
        }
    }
    assert_eq!(pages(&htmls, &ids), expected);
}
