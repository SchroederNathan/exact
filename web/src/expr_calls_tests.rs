use super::*;
use crate::expr::Scope;
use crate::plan::Plan;
use exact_core_eval::{Step, Trap};
use exact_plan::Value;

#[test]
fn runner_refusals_are_ordered_standard_calls() {
    use exact_core_eval::{lower, run};
    use exact_plan::{asm::Asm, builder::PlanBuilder};

    let mut builder = PlanBuilder::new(exact_kernel_style::SCHEMA_DIGEST, 1);
    let programs = Stdlib::ALL.map(|function| {
        let mut code = Asm::new();
        for i in 0..function.arity() {
            code.load_param(i as u16);
        }
        code.call(function);
        (function, builder.code(code))
    });
    let plan = builder.finish().unwrap();
    const MAX_LIST_STEPS: usize = 65_536;
    let large = MAX_LIST_STEPS + 1;
    let number = Value::Number(1.);
    let numbers = Value::list(vec![number.clone(); large]);
    let words = Value::list(vec![Value::str("a"); large]);
    let nested = Value::list(vec![numbers.clone()]);
    let text = Value::str(&"a".repeat(large));
    let variants = [&numbers, &words, &nested];
    let mut refuses = Vec::new();
    for (function, code) in programs {
        let Ok(steps) = lower(plan.code(code)) else {
            continue;
        };
        for (variant, list) in variants.into_iter().enumerate() {
            let mut args = function
                .params()
                .iter()
                .enumerate()
                .map(|(i, ty)| match *ty {
                    "any" | "list<number>" if i == 0 => list.clone(),
                    "any" if variant == 0 => Value::list(Vec::new()),
                    "any" => Value::str("missing"),
                    "number" => Value::Number(if i == 1 { 0. } else { large as f64 }),
                    "string" if i == 0 && variant == 0 => Value::str(""),
                    "string" if i == 0 => text.clone(),
                    _ => Value::str(""),
                })
                .collect::<Vec<_>>();
            if function.localized() || function.platform() {
                args.push(Value::str(""));
            }
            let mut scope = crate::bindings::ConstantScope {
                params: &args,
                ..Default::default()
            };
            if matches!(run(&steps, &plan, &mut scope), Err(error) if !matches!(error, Trap::TypeMismatch { .. } | Trap::MissingCapability { .. }))
            {
                refuses.push(function);
                break;
            }
        }
    }
    let unordered = |classified: fn(Stdlib) -> bool| {
        refuses
            .iter()
            .copied()
            .filter(|f| !classified(*f))
            .collect::<Vec<_>>()
    };
    println!(
        "{} standard calls, {} observed runner refusals: {refuses:?}",
        Stdlib::ALL.len(),
        refuses.len()
    );
    assert!(refuses.len() >= 8);
    assert_eq!(unordered(can_refuse), []);
    assert_eq!(
        unordered(|f| f != Stdlib::EncodeRouteSegment && can_refuse(f)),
        [Stdlib::EncodeRouteSegment],
    );
}

#[test]
fn literal_search_still_spends_steps_through_the_first_match() {
    let source = r#"component App:
  state rows: number[] = []
  state found = false
  action check:
    rows = rows.concat([1])
    found = ["a", "金", "金"].includes("金")
  view:
    button press=check:
      text (found ? "Found" : "Check")
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope {
        turns: true,
        ..Scope::default()
    };
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    assert!(!body.contains("金"), "{body}");
    let helpers = plan
        .facts
        .expr_helpers
        .get()
        .definitions(&plan, false, false)
        .unwrap();
    let limit = exact_plan::bytecode::MAX_LIST_STEPS;
    let script = format!(
        r#"{helpers}
function check(n) {{
  const s0 = Array(n);
  let found;
  function write(i, value) {{ if (i === 1) found = value }}
  {body}
  return found
}}
const assert = require('node:assert/strict');
assert.equal(check({limit} - 3), true);
assert.throws(() => check({limit} - 2), /IterationLimit/);
"#
    );
    crate::tests::run_js(&script);
}

#[test]
fn seeded_bounded_path_segment_elides_runtime_string_and_segment_checks() {
    let source = include_str!("../tests/workloads/routes.contract");
    let page = crate::expr_tests::build(source).unwrap();
    assert!(
        !page.contains("$fits"),
        "bounded numeric path segment should not emit $fits"
    );
    assert!(
        !page.contains("$concat"),
        "bounded numeric path segment should not emit $concat"
    );
    assert!(
        !page.contains("$checkedText"),
        "bounded numeric path segment should not emit $checkedText"
    );
    assert!(
        !page.contains("PathParameter:"),
        "numeric path segment should not emit PathParameter runtime guard"
    );
    assert!(
        !page.contains("const $stores=[]"),
        "straight-line action without branches should not allocate $stores"
    );
    assert!(
        page.contains("\"/items/\""),
        "adjacent literal path parts should fold at compile time"
    );
    assert!(
        page.contains("checkVisibility({visibilityProperty:true})"),
        "routeVisible should use checkVisibility instead of getClientRects + getComputedStyle"
    );
    assert!(!page.contains("getClientRects()"));

    // Seeded: an arbitrary string parameter must still emit PathParameter and $fits.
    let dynamic = source
        .replace("action open", "action open(seg: string)")
        .replace("`${next}`", "seg")
        .replace("press=open", "press=open(\"a\")");
    let dynamic_page = crate::expr_tests::build(&dynamic).unwrap();
    assert!(dynamic_page.contains("PathParameter:"));
    assert!(dynamic_page.contains("$fits"));

    // A byte bound can remove extent checks, but the segment may still be invalid.
    for (other, needs_limit) in [(r#""🍒""#, false), ("seg", true)] {
        let segment = format!(r#"(next > 1 ? "é" : {other})"#);
        let page =
            crate::expr_tests::build(&dynamic.replace(", seg)", &format!(", {segment})"))).unwrap();
        assert!(page.contains("PathParameter:"));
        assert_eq!(page.contains("$checkedText"), needs_limit);
        assert_eq!(page.contains("$concat"), needs_limit);
    }
}

#[test]
fn seeded_straight_line_deferred_stores_keep_evaluation_and_write_order() {
    let source = r#"routes nav
  home "/"
    item "/items/:id"
  notfound

component App
  state count = 0
  state seen = 0
  state marked = false
  state tags: string[] = []
  action step
    let next = count + 1
    count = next
    seen = next
    nav = push(nav, path("item", `${next}`))
  action sameSlot
    let next = count + 1
    count = next
    count = next + 1
    nav = push(nav, path("item", `${next}`))
  action branch
    let was = count
    let next = count + 1
    count = next
    if was == 0
      marked = true
      count = 2
      tags = ["a", "b"]
      tags = ["was", `${was}`]
    seen = was
    nav = push(nav, path("item", `${next}`))
  action divide
    if `Value ${count}` == "Value 1"
      count = count / count
  action short
    let was = count
    count = was + 1
    if was == 0
      marked = true
    seen = was
    nav = push(nav, path("item", `${was}`))
  view
    main
      button press=step
        text `${count}:${seen}`
      button press=sameSlot
        text "Same"
      button press=divide
        text "Divide"
      button press=short
        text "Short"
      button press=branch
        text `Branch ${marked}`
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let straight = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    let same_slot = crate::expr::lower(&plan, plan.actions[1].body, &scope).unwrap();
    let branch = crate::expr::lower(&plan, plan.actions[2].body, &scope).unwrap();
    assert!(
        !straight.contains("const $stores=[];") && !same_slot.contains("const $stores=[];"),
        "straight-line actions should emit deferred stores directly without $stores: {straight} / {same_slot}"
    );
    assert!(
        branch.contains("$stores.push(2,true)") && !branch.contains("var $s"),
        "queued writes must carry their inputs directly: {branch}"
    );
    let divide = crate::expr::lower(&plan, plan.actions[3].body, &scope).unwrap();
    assert!(
        divide.contains("finite(") && !divide.contains("$stores"),
        "{divide}"
    );
    let short = crate::expr::lower(&plan, plan.actions[4].body, &scope).unwrap();
    assert!(
        short.contains("for(const $store of $stores)$store();")
            && !short.contains("$stores.push(2,true)"),
        "a short branch keeps its closures: {short}"
    );
    assert!(
        !branch.contains("=2;") && !branch.contains(r#"=["a","b"];"#),
        "{branch}"
    );
    let probe = format!(
        r#"
let s0 = 0, s1 = 0, nav = null;
const log = [];
const finite = v => v, $checkedList = v => v;
const write = (slot, v) => {{ log.push(['w', slot, v]); if (slot === 0) s0 = v; if (slot === 1) s1 = v; }};
const routeMove = (op, _live, url) => (log.push(['nav', op, url]), url);
{straight}
if (s0 !== 1 || s1 !== 1 || nav !== '/items/1')
  throw Error('wrong straight-line result: ' + JSON.stringify({{ s0, s1, nav, log }}));
const expected = [['nav', 'push', '/items/1'], ['w', 0, 1], ['w', 1, 1]];
if (JSON.stringify(log) !== JSON.stringify(expected))
  throw Error('wrong straight-line order: ' + JSON.stringify(log));
log.length = 0;
const divide = finite => {{ {divide} }};
divide(finite);
if (JSON.stringify(log) !== JSON.stringify([['w', 0, 1]])) throw Error(JSON.stringify(log));
log.length = 0;
try {{
  divide(() => {{ throw Error('stop'); }});
  throw Error('missing refusal');
}} catch (error) {{
  if (error.message !== 'stop' || log.length) throw error;
}}
s0 = 0; s1 = 0; nav = null; log.length = 0;
{same_slot}
if (s0 !== 2 || nav !== '/items/1')
  throw Error('wrong same-slot deferred order: ' + JSON.stringify({{ s0, nav, log }}));
const expectedSame = [['nav', 'push', '/items/1'], ['w', 0, 1], ['w', 0, 2]];
if (JSON.stringify(log) !== JSON.stringify(expectedSame))
  throw Error('wrong same-slot write sequence: ' + JSON.stringify(log));
s0 = 0; s1 = 0; nav = null; log.length = 0;
const choose = () => {{ {branch} }};
choose();
const chosen = [
  ['nav', 'push', '/items/1'], ['w', 0, 1], ['w', 2, true], ['w', 0, 2],
  ['w', 3, ['a','b']], ['w', 3, ['was','0']], ['w', 1, 0]
];
if (s0 !== 2 || nav !== '/items/1' || JSON.stringify(log) !== JSON.stringify(chosen))
  throw Error('wrong branching order: ' + JSON.stringify({{ s0, nav, log }}));
log.length = 0;
choose();
const skipped = [['nav', 'push', '/items/3'], ['w', 0, 3], ['w', 1, 2]];
if (nav !== '/items/3' || JSON.stringify(log) !== JSON.stringify(skipped))
  throw Error('wrong skipped branch: ' + JSON.stringify({{ nav, log }}));
"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn seeded_numeric_path_segment_encodes_every_js_number_including_1e21() {
    use exact_core_eval::{lower as eval_lower, run as eval_run};

    let source = r#"routes nav
  home "/"
    item "/items/:id"
  notfound

component App
  state n = 1e21
  state flag = true
  action openNum
    nav = push(nav, path("item", `${n}`))
  action openBool
    nav = push(nav, path("item", `${flag}`))
  action openNested
    nav = push(nav, path("item", encodeRouteSegment(`${n}`)))
  view
    main
      button press=openNum
        text "Num"
      button press=openBool
        text "Bool"
      button press=openNested
        text "Nested"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let open_num = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    let open_bool = crate::expr::lower(&plan, plan.actions[1].body, &scope).unwrap();
    let open_nested = crate::expr::lower(&plan, plan.actions[2].body, &scope).unwrap();
    assert!(
        !open_num.contains("PathParameter:") && !open_num.contains("urlEncode("),
        "numeric segment should avoid the general PathParameter/urlEncode path: {open_num}"
    );
    assert!(
        open_num.contains(".replace('+','%2B')"),
        "numeric segment must percent-encode scientific-notation '+': {open_num}"
    );
    assert!(
        !open_bool.contains("urlEncode(") && !open_bool.contains(".replace("),
        "boolean segment needs neither urlEncode nor replace: {open_bool}"
    );
    assert!(
        open_nested.contains("urlEncode("),
        "a second EncodeRouteSegment must use the general encoder, not reuse number_text: {open_nested}"
    );

    // Compare against the runner on every numeric case (including 1e21) for both single
    // and nested `encodeRouteSegment`, plus booleans.
    let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel_style::SCHEMA_DIGEST, 1);
    let mut single_asm = exact_plan::asm::Asm::new();
    single_asm
        .load_param(0)
        .call(Stdlib::ToString)
        .call(Stdlib::EncodeRouteSegment);
    let single_code = builder.code(single_asm);
    let mut nested_asm = exact_plan::asm::Asm::new();
    nested_asm
        .load_param(0)
        .call(Stdlib::ToString)
        .call(Stdlib::EncodeRouteSegment)
        .call(Stdlib::EncodeRouteSegment);
    let nested_code = builder.code(nested_asm);
    let eval_plan = builder.finish().unwrap();
    let single_steps = eval_lower(eval_plan.code(single_code)).unwrap();
    let nested_steps = eval_lower(eval_plan.code(nested_code)).unwrap();
    let run_eval = |steps: &[Step], arg: Value| -> String {
        let params = [arg];
        let mut s = crate::bindings::ConstantScope {
            params: &params,
            ..Default::default()
        };
        eval_run(steps, &eval_plan, &mut s)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    let numbers = [
        ("0", 0.0_f64),
        ("-0", -0.0),
        ("1", 1.0),
        ("-42", -42.0),
        ("0.5", 0.5),
        ("1e-7", 1e-7),
        ("1e20", 1e20),
        ("1e21", 1e21),
        ("1.7976931348623157e+308", f64::MAX),
        ("NaN", f64::NAN),
        ("Infinity", f64::INFINITY),
        ("-Infinity", f64::NEG_INFINITY),
    ];
    let num_cases: String = numbers
        .iter()
        .map(|(js, n)| {
            let single = format!("/items/{}", run_eval(&single_steps, Value::Number(*n)));
            let nested = format!("/items/{}", run_eval(&nested_steps, Value::Number(*n)));
            format!(
                "[{js},{},{}],",
                serde_json::to_string(&single).unwrap(),
                serde_json::to_string(&nested).unwrap()
            )
        })
        .collect();
    assert!(
        num_cases.contains("\"/items/1e%2B21\",\"/items/1e%252B21\""),
        "runner must encode 1e21 once as 1e%2B21 and twice as 1e%252B21: {num_cases}"
    );
    let bool_cases: String = [true, false]
        .iter()
        .map(|&b| {
            let single = format!("/items/{}", run_eval(&single_steps, Value::Bool(b)));
            format!("[{b},{}],", serde_json::to_string(&single).unwrap())
        })
        .collect();
    let encoder = include_str!("route-url-encode.js");
    let helpers = crate::expr::Helpers::default()
        .with(crate::expr::Helper::CheckedText)
        .with(crate::expr::Helper::CheckedConcat)
        .definitions(&plan, false, false)
        .unwrap();
    let probe = format!(
        r#"{encoder}{helpers}
for (const [n, expectedSingle, expectedNested] of [{num_cases}]) {{
  let s0 = n, s1 = true, nav = null, got = null;
  const routeMove = (_op, _live, url) => (got = url, null);
  {open_num}
  if (got !== expectedSingle) throw Error('single mismatch for ' + String(n) + ': got ' + got + ' expected ' + expectedSingle);
  got = null;
  {open_nested}
  if (got !== expectedNested) throw Error('nested mismatch for ' + String(n) + ': got ' + got + ' expected ' + expectedNested);
}}
for (const [b, expected] of [{bool_cases}]) {{
  let s0 = 0, s1 = b, nav = null, got = null;
  const routeMove = (_op, _live, url) => (got = url, null);
  {open_bool}
  if (got !== expected) throw Error('bool mismatch for ' + String(b) + ': got ' + got + ' expected ' + expected);
}}
"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn seeded_kept_restoration_refuses_wrong_scalar_types_before_path_interpolation() {
    let source = r#"type Boxed = {
  n: number,
}

routes nav
  tab home "/"
    item "/items/:id"
  tab other "/other"
  notfound

component App
  action go(url: string)
    nav = push(nav, url)
  view
    main
      for t in nav.tabs key=t.name
        for e in t.stack key=e.id
          if e.name == "home"
            Visit(open=go)

component Visit
  props
    open: action(string)
  state visit = 1
  state active = true
  state boxed: Boxed = Boxed(n=1)
  action jump
    open(path("item", `${visit + 1}`))
  action toggle
    open(path("item", `${active}`))
  action jumpBoxed
    open(path("item", `${boxed.n + 1}`))
  view
    column
      button press=jump
        text `${visit}`
      button press=toggle
        text `${active}`
      button press=jumpBoxed
        text `${boxed.n}`
"#;
    let page = crate::expr_tests::build(source).unwrap();
    assert!(
        page.contains("function keptBounds(row)"),
        "owned numeric/boolean kept slots must emit keptBounds type validation"
    );
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    // Checked scalar slot (`visit`) takes the short encoder; unchecked record field (`boxed.n + 1`)
    // must keep the general encoder.
    let action_body = |prefix: &str| {
        plan.actions
            .iter()
            .find(|a| plan.str(a.name).split('#').next() == Some(prefix))
            .unwrap()
            .body
    };
    let jump_js = crate::expr::lower(&plan, action_body("jump"), &scope).unwrap();
    let boxed_js = crate::expr::lower(&plan, action_body("jumpBoxed"), &scope).unwrap();
    assert!(
        !jump_js.contains("urlEncode(") && jump_js.contains(".replace('+','%2B')"),
        "checked scalar slot arithmetic should take the short path: {jump_js}"
    );
    assert!(
        boxed_js.contains("PathParameter:") && boxed_js.contains("urlEncode("),
        "arithmetic over an unchecked record field must keep the general encoder: {boxed_js}"
    );

    let start = page.find("function keptBounds(row)").unwrap();
    let end = page[start..].find("return row;}").unwrap() + "return row;}".len();
    let helper = &page[start..start + end];
    // Eligible own slots are sorted by name: active (0, bool), boxed (1, record), visit (2, number).
    let probe = format!(
        r#"{helper}
const bad = keptBounds(["not-bool", [1], "a/b"]);
if (0 in bad || 2 in bad) throw Error('wrong-typed scalar survived keptBounds: ' + JSON.stringify(bad));
const nonFinite = keptBounds([false, [1], NaN]);
if (nonFinite[0] !== false || 2 in nonFinite) throw Error('NaN survived or valid bool dropped: ' + JSON.stringify(nonFinite));
const inf = keptBounds([true, [1], Infinity]);
if (inf[0] !== true || 2 in inf) throw Error('Infinity survived or valid bool dropped: ' + JSON.stringify(inf));
const ok = keptBounds([true, [1], 42]);
if (ok[0] !== true || ok[2] !== 42) throw Error('valid scalars were dropped: ' + JSON.stringify(ok));
"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn seeded_literal_concat_folding_stops_when_short_limit_is_exceeded() {
    let mut source =
        String::from("component App\n  state n = 0\n  action double\n    let x0 = \"x\"\n");
    for i in 1..=20 {
        source.push_str(&format!("    let x{i} = x{} + x{}\n", i - 1, i - 1));
    }
    source.push_str("    n = x20.length\n  view\n    button press=double\n      text `${n}`\n");
    let compiled = contract::compile(&source).unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    assert!(
        body.len() < 4096,
        "20 literal doublings must stay compact instead of materializing a megabyte literal (got {} bytes)",
        body.len()
    );
    let chunk256 = format!("\"{}\"", "x".repeat(256));
    assert!(
        body.contains(&chunk256),
        "short literal concatenations up to 256 bytes should still fold: {body}"
    );
    assert!(
        body.contains("var l0=") && body.contains("(l0+l0)"),
        "number reused bindings from the first one that survives folding: {body}"
    );
    // Verify the folded + runtime action still produces 2^20.
    let probe = format!(
        r#"
let s0 = 0;
const write = (_slot, v) => (s0 = v);
const finite = v => v;
{body}
if (s0 !== 1048576) throw Error('expected 2^20, got ' + s0);
"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn a_later_binding_keeps_the_name_an_earlier_operand_reads() {
    let compiled = contract::compile(
        r#"fn past(x: number) -> number = x > 2 ? x : 0
component App:
  state n = 2
  action go:
    n = past(n * 3) * 100 + past(n * 5) / 2
  view:
    button press=go:
      text `${n}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    crate::tests::run_js(&format!(
        r#"
let s0 = 2;
const write = (_slot, v) => (s0 = v);
const finite = v => v;
{body}
if (s0 !== 605) throw Error('expected 605, got ' + s0);
"#
    ));
}

#[test]
fn seeded_unused_runtime_names_are_absent_where_unused_and_present_where_used() {
    // 1. `routes` workload: local routed page with no resources, no mutations, no scopes,
    // and view functions that do not reference `items` or `indices` (for example the outer
    // "Open" button and root container) while the repeated detail row does reference `items`.
    let routes_src = include_str!("../tests/workloads/routes.contract");
    let routes_page = crate::expr_tests::build(routes_src).unwrap();
    // The literal caption does not require an environment lookup.
    let button = |caption: &str| {
        format!(
            "(items,k){{return {{tag:'button',key:'n3'+k,attrs:{{role:\"button\",type:\"button\",\
             'data-testid':\"open\",class:'e0'}},children:[{{tag:'div',key:'n4'+k,attrs:{{}},\
             text:\"{caption}\"}}],press:"
        )
    };
    assert!(
        !routes_page.contains("forced=new Set()"),
        "local release page without resources or mutations should omit `forced`"
    );
    assert!(
        !routes_page.contains("regionCache"),
        "unscoped release page without covered regions should omit `regionCache`"
    );
    assert!(
        !routes_page.contains("const indices=env.at("),
        "joined view function that never references `indices` should omit it"
    );
    assert!(
        routes_page.contains("(items,k){return ") && !routes_page.contains("const items=env.at("),
        "joined view functions should receive the row on a miss"
    );
    assert!(
        routes_page.contains(&button("Open")),
        "a button whose press only names `/items/` in an address should omit `const items=env.at(`"
    );

    // 2. A joined row and its index travel in the same frame.
    let indexed_src = routes_src.replace(
        "for i in range(32) key=i\n            text `Item ${top(nav).params.id}, row ${i}`",
        "for i, idx in range(32) key=i\n            if idx == count\n              text `Item ${top(nav).params.id}, row ${i} (${idx})`",
    );
    assert_ne!(indexed_src, routes_src);
    let label = indexed_src.replace("text \"Open\"", "text \"Show items and indices\"");
    let indexed_page = crate::expr_tests::build(&label).unwrap();
    assert!(
        indexed_page.contains("String(items[1])") && !indexed_page.contains("const indices="),
        "the index follows the item in the captured frame"
    );
    assert!(
        !indexed_page.contains("[undefined,...items]"),
        "a condition binds no item and can reuse the enclosing row"
    );
    assert!(
        indexed_page.contains("(items[1]===s0)?[kept("),
        "a short conditional can read the row without calling an arm function"
    );
    assert!(
        !indexed_page.contains(".map((v,i)=>[v,i])") && indexed_page.contains("key(v,site,i)"),
        "keyed rows receive their position from the list traversal"
    );
    assert!(
        indexed_page.contains(&button("Show items and indices")),
        "a label that mentions row variables does not read them"
    );

    // 3. A page with a resource + mutation keeps `forced=new Set()`, and a routed page with
    // visit-owned slots (scopes) keeps `regionCache`.
    let save_src = include_str!("../tests/workloads/save.contract");
    let save_page = crate::expr_tests::build(save_src).unwrap();
    assert!(
        save_page.contains("forced=new Set()"),
        "page with a resource and mutation must keep `forced=new Set()`"
    );

    let scoped_src = r#"routes nav
  tab home "/"
    item "/items/:id"
  tab other "/other"
  notfound

component App
  action go(url: string)
    nav = push(nav, url)
  view
    main
      for t in nav.tabs key=t.name
        for e in t.stack key=e.id
          if e.name == "home"
            Panel(open=go)

component Panel
  props
    open: action(string)
  state n = 1
  action bump
    n = n + 1
  view
    button press=bump
      text `${n}`
"#;
    let scoped_page = crate::expr_tests::build(scoped_src).unwrap();
    assert!(
        scoped_page.contains("regionCache"),
        "scoped release page must keep `regionCache`"
    );
}

#[test]
fn params_lists_a_path_parameter_over_the_whole_stack() {
    let source = r#"routes nav:
  home "/":
    play "/g/:code":
      clue "/g/:code/c/:clue"
component App:
  derive codes = params(nav, "code").join("+")
  derive clues = params(nav, "clue").join("+")
  view:
    main navigationKey=`${top(nav).id}`:
      text `${codes} ${clues}`
"#;
    crate::expr_tests::build(source).unwrap();
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let read = |derive: usize| {
        let body = plan.derives[derive].body;
        crate::expr::lower(&plan, body, &crate::expr::Scope::default()).unwrap()
    };
    let entry = |url: &str, values: &str| format!("[1,'',{url:?},'home',{values},'']");
    crate::tests::run_js(&format!(
        "const nav={{stack:[{},{},{}]}};\n\
         const read=[{},{}].join();\n\
         if(read!=='abc+abc,9')throw Error(read);",
        entry("/", "['','']"),
        entry("/g/abc", "['abc','']"),
        entry("/g/abc/c/9", "['abc','9']"),
        read(0),
        read(1),
    ));
}

#[test]
fn shortcut_labels_match_the_page_cases() {
    use exact_core_eval::{lower, run};
    use exact_plan::{asm::Asm, builder::PlanBuilder};
    let cases: Vec<Vec<String>> =
        serde_json::from_str(include_str!("../tests/fixtures/shortcuts/labels.json")).unwrap();
    let mut builder = PlanBuilder::new(exact_kernel_style::SCHEMA_DIGEST, 1);
    let mut asm = Asm::new();
    asm.load_param(0)
        .load_param(1)
        .call(Stdlib::from_name("formatShortcut").unwrap());
    let code = builder.code(asm);
    let plan = builder.finish().unwrap();
    let steps = lower(plan.code(code)).unwrap();
    for row in cases {
        for (host, column) in [
            ("ios", 1),
            ("macos", 1),
            ("windows", 2),
            ("linux", 3),
            ("android", 4),
            ("", 5),
        ] {
            let params = [Value::str(&row[0]), Value::str(host)];
            let mut scope = crate::bindings::ConstantScope {
                params: &params,
                ..Default::default()
            };
            let expected = row.get(if column == 4 && row.len() == 4 {
                3
            } else {
                column
            });
            assert_eq!(
                run(&steps, &plan, &mut scope).unwrap(),
                Value::str(expected.map_or("", String::as_str)),
                "{} on {host}",
                row[0]
            );
        }
    }
}

#[test]
fn branch_temporaries_keep_both_selected_values() {
    let compiled = contract::compile(
        r#"component App:
  state first = true
  state second = false
  state label = "Ink"
  state result = ""
  action pair:
    result = (first ? label + "a" : label + "b") + (second ? label + "c" : label + "d")
  view:
    button press=pair:
      text result
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    let names: std::collections::BTreeSet<_> = body
        .split("var ")
        .skip(1)
        .map(|s| s.split_once('=').unwrap().0)
        .collect();
    assert_eq!(names.len(), 2, "{body}");
    crate::tests::run_js(&format!(
        r#"const s2="Ink", $concat=(a,b)=>a+b;
for (const s0 of [false,true]) for (const s1 of [false,true]) {{
    const results=[], write=(_,v)=>results.push(v);
    {body}
    const expected = (s0?"Inka":"Inkb")+(s1?"Inkc":"Inkd");
    if (results.length!==1 || results[0]!==expected) throw Error(results);
}}"#
    ));
}

#[test]
fn deferred_writes_keep_their_names_distinct_from_block_locals() {
    let compiled = contract::compile(
        r#"component App:
  view:
    column:
      for i in [1, 2] key=i:
        Counter()
component Counter:
  state n = 0
  state seen = 0
  action step:
    let next = n + 1
    n = next
    seen = next + 1
  action reset:
    let saved = 999
    n = 42
    seen = saved
  view:
    column:
      button press=step:
        text `${n}:${seen}`
      button "Reset" press=reset
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    scope.instances = true;
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    let reset = crate::expr::lower(&plan, plan.actions[1].body, &scope).unwrap();
    crate::tests::run_js(&format!(
        r#"const k = "row", routeLocal = () => ({{value: 4}}), finite = n => n;
const writes = [], routeWrite = (slot, key, value) => writes.push([slot,key,value]);
{body}
{reset}
if (JSON.stringify(writes) !== '[[0,"row",5],[1,"row",6],[0,"row",42],[1,"row",999]]') throw Error(writes);"#
    ));
}

#[test]
fn counted_actions_share_one_list_loop_and_keep_their_own_budgets() {
    let source = r#"component App:
  state items: number[] = [1, 2, 3, 4]
  state csv = "a,b,c"
  state total = 0
  state kept = 0
  action run(n: number):
    let mapped = items.concat([5]).map(x => x * 2)
    let filtered = mapped.filter(x => x > 3)
    let parts = csv.split(",")
    total = filtered.length + parts.length
    if n > 0:
      let over = range(n).map(i => i + 1)
      kept = over.length
  action double:
    items = items.concat(items).map(x => x + 1)
  action lookup(n: number):
    let allRows = items.concat([0])
    kept = allRows.find(x => x >= n && allRows.length > 0) ?? -1
  view:
    column:
      button "Run" press=run(2)
      button "Double" press=double
      button "Lookup" press=lookup(2)
      text `${total}:${kept}:${items.length}`
"#;
    let page = crate::expr_tests::build(source).unwrap();
    assert_eq!(page.matches("function $map(").count(), 1);
    assert_eq!(page.matches("$map($step,").count(), 4);
    assert_eq!(page.matches("function $budget(").count(), 1);
    assert_eq!(page.matches("const $step=$budget(").count(), 3);
    // An action that nothing on the page runs does not count.
    let unused = source
        .replace("      button \"Double\" press=double\n", "")
        .replace("      button \"Lookup\" press=lookup(2)\n", "");
    let page = crate::expr_tests::build(&unused).unwrap();
    assert!(!page.contains("$budget("));

    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let [run, double, lookup] =
        [0, 1, 2].map(|i| crate::expr::lower(&plan, plan.actions[i].body, &scope).unwrap());
    assert!(lookup.contains("$af("), "{lookup}");
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers.definitions(&plan, false, true).unwrap();
    crate::tests::run_js(&format!(
        r#"{helpers}
const finite = v => v;
let s0 = [1, 2, 3, 4], s1 = 'a,b,c', s2 = 0, s3 = 0, log = [];
const write = (slot, v) => log.push([slot, v]);
const run = p0 => {{ {run} }}, double = () => {{ {double} }};
const lookup = p0 => {{ {lookup} }};
const expect = (action, error, writes) => {{
  log = [];
  let message = '';
  try {{ action(); }} catch (e) {{ message = e.message; }}
  const seen = JSON.stringify([message, log]);
  if (seen !== JSON.stringify([error, writes])) throw Error(seen);
}};
expect(() => lookup(2), '', [[3, 2]]);
expect(() => lookup(5), '', [[3, -1]]);
expect(() => run(2), '', [[2, 7], [3, 2]]);
// A refusal in the last loop drops the write before it, and the next action has a full budget.
expect(() => run(65537), 'IterationLimit', []);
expect(() => run(5), '', [[2, 7], [3, 5]]);
expect(double, '', [[0, [2, 3, 4, 5, 2, 3, 4, 5]]]);
// Two joined lists take one step for each item, and the loop takes as many again.
s0 = Array(16384).fill(1);
expect(double, '', [[0, Array(32768).fill(2)]]);
s0.push(1);
expect(double, 'IterationLimit', []);
// The first row matches, but the filter still pays for every row after it.
s0 = Array(32767).fill(2);
expect(() => lookup(1), '', [[3, 2]]);
s0.push(2);
expect(() => lookup(1), 'IterationLimit', []);"#
    ));
}

#[test]
fn one_counted_action_keeps_its_list_calls_inline() {
    let source = r#"component App:
  state items: number[] = [1, 2, 3, 4]
  state top: number[] = []
  state found = false
  action add:
    let next = items.concat([5]).slice(1)
    items = next
    found = next.includes(5)
  action first:
    top = items.slice(0, 2).map(x => x + 1)
  action last:
    let next = items.slice(2).filter(x => x > 1)
    top = next
    found = next.includes(3)
  view:
    column:
      button "Add" press=add
      button "First" press=first
      button "Last" press=last
      text `${items.length}:${top.length}:${found}`
"#;
    let page = crate::expr_tests::build(source).unwrap();
    // Only `add` can lengthen a stored list, so only it counts its steps.
    assert_eq!(page.matches("const $step=").count(), 1);
    assert!(!page.contains("$budget"), "one action keeps its counter");
}

#[test]
fn checked_reads_follow_the_selected_action_arm() {
    let compiled = contract::compile(
        r#"component App:
  state first = true
  state code = "A"
  state result = ""
  derive label = code + "!"
  action show:
    if first
      if label != ""
        result = label
    else
      result = label
    result = label
  view:
    button press=show:
      text result
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let mut scope = Scope::default();
    scope.turns = true;
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    crate::tests::run_js(&format!(
        r#"for (const s0 of [false,true]) {{
  let reads=0;
  const results=[], d0=()=>++reads===1?"A!":"B!", write=(_,v)=>results.push(v);
  {body}
  if (reads!==2 || results.join()!=="A!,B!") throw Error([s0,reads,results]);
}}"#
    ));
}

/// A temporary of a checked read stands only where its own arm or callback has run.
#[test]
fn a_checked_read_outside_an_arm_or_a_callback_reads_again() {
    let compiled = contract::compile(
        r#"component App:
  state first = true
  state code = "A"
  state result = ""
  state items: number[] = []
  state names: string[] = []
  derive label = code + "!"
  action join:
    result = (first ? label : "") + label
  action list:
    names = items.map(i => `${i}${label}`)
    result = label
  view:
    column:
      button press=join:
        text result
      button press=list:
        text `${names.length}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let mut scope = Scope::default();
    scope.turns = true;
    let [join, list] =
        [0, 1].map(|i| crate::expr::lower(&plan, plan.actions[i].body, &scope).unwrap());
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers.definitions(&plan, false, true).unwrap();
    crate::tests::run_js(&format!(
        r#"{helpers}
const run=(s0,s3,action)=>{{
  let reads=0;
  const results={{}}, d0=()=>++reads===1?"A!":"B!", write=(slot,v)=>results[slot]=v;
  action(s0,s3,d0,write);
  return JSON.stringify(results);
}};
const join=(s0,s3,d0,write)=>{{ {join} }}, list=(s0,s3,d0,write)=>{{ {list} }};
const got=[run(true,[],join),run(false,[],join),run(true,[],list)];
if (got.join(" ")!=='{{"2":"A!B!"}} {{"2":"A!"}} {{"2":"A!","4":[]}}') throw Error(got.join(" "));"#
    ));
}

/// The shared body can change what the derive reads. Up to the call one check serves every read.
#[test]
fn a_checked_read_after_a_shared_action_reads_again() {
    let steps = (1..=15)
        .map(|i| format!("    let v{i} = v{} + 1\n", i - 1))
        .collect::<String>();
    let compiled = contract::compile(&format!(
        r#"component App:
  state count = 1
  state code = "A"
  state before = ""
  state after = ""
  derive label = code + "!"
  action add(v0: number):
{steps}    if count > 0:
      count = v15
  action both:
    before = label + label
    add(1)
    after = label + label
  view:
    column:
      button press=both:
        text `${{before}}${{after}}`
      button press=add(2):
        text `${{count}}`
"#
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let mut scope = Scope::default();
    scope.turns = true;
    let body = crate::expr::lower(&plan, plan.actions[1].body, &scope).unwrap();
    assert!(body.contains("_a0("), "{body}");
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers.definitions(&plan, false, true).unwrap();
    crate::tests::run_js(&format!(
        r#"{helpers}
let reads=0;
const results={{}}, k=null, d0=()=>++reads===1?"A!":"B!", _a0=()=>{{}}, write=(slot,v)=>results[slot]=v;
{body}
const got=JSON.stringify([reads,results]);
if (got!=='[2,{{"2":"A!A!","3":"B!B!"}}]') throw Error(got);"#
    ));
}
