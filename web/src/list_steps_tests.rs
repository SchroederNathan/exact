//! A development page stops an evaluation at the list-step limit of the native hosts. It may
//! accept a little more than they do, and must never refuse what they accept.
use super::super::*;

/// The largest size up to `most` that `accepts`, which holds for every smaller one.
fn largest(most: usize, mut accepts: impl FnMut(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, most + 1);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if accepts(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// The largest `size` that the native engine and a page of `source` accept. A page without
/// `cached` derives prints each in place.
fn limits(source: &str, development: bool, cached: bool) -> (usize, usize) {
    const MOST: usize = 2_000;
    let compiled = contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    let native = largest(MOST, |size| {
        let host = crate::tests::host();
        let mut engine = exact_core_engine::CoreEngine::new(compiled.clone(), 1, host).unwrap();
        exact_engine_api::Engine::open(&mut engine, "/").unwrap();
        let size = exact_plan::Value::Number(size as f64);
        engine.act_by_name("grow", &[size]).is_ok()
    });
    let mut plan = Plan::new(&compiled);
    plan.facts.development = development;
    plan.facts.derive_cache.set(cached);
    let reads: String = (0..plan.derives.len())
        .map(|id| {
            let scope = Scope::at_arm(&plan, plan.derives[id].owner);
            call(&plan, id as u32, &scope).unwrap() + ";"
        })
        .collect();
    let functions = emit_definitions(&plan);
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers.definitions(&plan, development, true).unwrap();
    assert!(!helpers.contains("$uncounted") && !helpers.contains("$free"));
    let script = format!(
        "const k='',$work={{derives:{{}}}};let s0=0;{}{}{}{helpers}{}{functions}\
        const accepts=size=>{{s0=size;try{{{reads}return true}}catch(error){{\
        if(!error.message.startsWith('IterationLimit'))throw error;return false}}}};\
        let low=0,high={MOST}+1;while(high-low>1){{const middle=(low+high)>>1;\
        if(accepts(middle))low=middle;else high=middle}}console.log(low);",
        crate::bindings::EQUALITY,
        equality(),
        include_str!("finite.js"),
        for_page(&plan, false, false, false),
    );
    let page = String::from_utf8(crate::tests::run_js(&script)).unwrap();
    (native, page.trim().parse().unwrap())
}

fn app(derives: &str, child: bool) -> String {
    // A native host refuses the turn when a component's guard fails, and only blanks a text.
    let body =
        format!("{derives}  view:\n    column:\n      if found > 3:\n        text \"many\"\n");
    let start = "component App:\n  state size = 0\n  action grow(n: number):\n    size = n\n";
    if child {
        let body = body.replace("size", "count");
        format!("{start}  view:\n    column:\n      if size > 0:\n        Desk(count=size)\ncomponent Desk(count: number):\n{body}")
    } else {
        format!("{start}{body}")
    }
}

const REPEATED: &str = "  derive whole = range(size).map(n => `${n}`).join(\" \")\n  derive found = range(size).filter(n => whole.includes(`${n}`)).length\n";

#[test]
fn a_development_page_stops_close_to_the_native_limit_and_never_below_it() {
    for (name, derives) in [
        ("a derive read for each item", REPEATED),
        ("a scan for each item", "  derive rows = range(size).map(n => n * 2)\n  derive found = rows.filter(n => rows.some(m => m == n + 1)).length\n"),
        ("a search for each item", "  derive rows = range(size).map(n => n * 2)\n  derive found = rows.filter(n => rows.includes(n + 1)).length\n"),
        ("lists made for each item", "  derive rows = range(size).map(n => n * 2)\n  derive found = rows.map(n => rows.slice(1).concat([n]).length).length\n"),
        ("a local for each item", "  derive rows = range(size).map(n => n * 2)\n  derive found = rows.filter(n => match rows.find(m => m > n) { case some(m) => m > 3 && rows.indexOf(m) > 0, case none => false }).length\n"),
    ] {
        for (child, cached) in [(false, true), (true, true), (false, false)] {
            let (native, page) = limits(&app(derives, child), true, cached);
            let name = format!("{name}, child {child}, cached {cached}");
            println!("{name}: native {native}, development page {page}");
            assert!(page >= native, "{name}: {native}, {page}");
            assert!(
                page as f64 <= native as f64 * 1.5,
                "{name}: {native}, {page}"
            );
        }
    }
}

/// A view reads its expression outside any list callback or derive, so each call is counted alone.
#[test]
fn a_call_that_lists_the_pieces_of_a_text_counts_them_all() {
    for call in ["graphemes(word)", "word.split(\"\")"] {
        let source = format!(
            "component App:\n  state word = \"\"\n  derive found = {call}.length\n  action edit(v: string):\n    word = v\n  view:\n    column:\n      input value=word input=edit aria-label=\"Word\"\n      text `${{found}}`\n"
        );
        let compiled = contract::compile(&source).unwrap();
        let mut plan = Plan::new(&compiled);
        plan.facts.development = true;
        let scope = Scope::at_arm(&plan, None);
        let read = crate::expr::lower(&plan, plan.derives[0].body, &scope).unwrap();
        let helpers = plan.facts.expr_helpers.get();
        let helpers = helpers.definitions(&plan, true, true).unwrap();
        let script = format!(
            "let s0;{}{helpers}for(const n of [65536,65537]){{s0='a'.repeat(n);\
            try{{{read};console.log('listed')}}catch(e){{console.log(e.message.split(':')[0])}}}}",
            include_str!("finite.js"),
        );
        let said = String::from_utf8(crate::tests::run_js(&script)).unwrap();
        assert_eq!(said, "listed\nIterationLimit\n", "{call}");
    }
}

#[test]
fn the_page_and_the_native_hosts_share_one_limit() {
    let source = crate::expr::Helper::ListSteps.source();
    let limit = exact_plan::bytecode::MAX_LIST_STEPS;
    assert_eq!(limit, 65_536);
    assert!(source.contains(&format!("$left={limit}")));
}

/// A style record can read a derive that the page skips. The page's own read of it still stops.
#[test]
fn an_uncounted_read_does_not_hide_the_limit_from_the_page() {
    let script = format!(
        r#"{}{}{}
        const big=n=>$derive(true,run=>derived('',[n],()=>$each(Array(n).fill(0),true,()=>true).length,0,run));
        const said=read=>{{try{{return read()}}catch(e){{return e.message.split(':')[0]}}}};
        for(const n of [65536,65537])console.log(said(()=>$uncounted(()=>big(n))),said(()=>big(n)),said(()=>$each([1],true,()=>true).length));"#,
        crate::expr::Helpers::default()
            .with_uncounted_steps()
            .definitions(&Plan::new(&Default::default()), true, true)
            .unwrap(),
        crate::bindings::EQUALITY,
        cache_runtime(false, false, false, false, true),
    );
    let said = String::from_utf8(crate::tests::run_js(&script)).unwrap();
    assert_eq!(said, "65536 65536 1\n65537 IterationLimit 1\n");
}

#[test]
fn seeded_published_page_has_no_counter() {
    let source = app(REPEATED, true);
    let (native, page) = limits(&source, false, true);
    assert!(native < 300 && page == 2_000, "{native}, {page}");
}

/// Each helper answers as its list call does and charges the turn one step for each item it reads
/// or lists. A text argument of `slice`, `includes` or `indexOf` costs nothing.
#[test]
fn counted_helpers_charge_the_steps_of_their_calls() {
    use crate::expr::Helper::*;
    let compiled =
        contract::compile("component App:\n  view:\n    column:\n      text \"\"\n").unwrap();
    let plan = Plan::new(&compiled);
    let mut probe = String::new();
    let mut expected = String::new();
    for (helper, call, answer) in [
        (CountedRange, "$cr(s,3)", "3 [0,1,2]"),
        (CountedJoin, "$cj(s,['a','b'],'-',9)", "2 \"a-b\""),
        (CountedSum, "$cm(s,[1,2,3])", "3 6"),
        (CountedConcat, "$cc(s,[1,2],[3])", "3 [1,2,3]"),
        (CountedFlat, "$cf(s,[[1,2],[3]])", "5 [1,2,3]"),
        (
            CountedSplit,
            "$cp(s,'a,b,c',',',9)",
            "3 [\"a\",\"b\",\"c\"]",
        ),
        (CountedSplit, "$cp(s,'a,b,c',',',2)", "2 [\"a\",\"b\"]"),
        (CountedGraphemes, "$cg(s,'ab')", "2 [[\"a\",0],[\"b\",1]]"),
        (CountedSlice, "$cs(s,[1,2,3,4],-3,9)", "3 [2,3,4]"),
        (CountedSlice, "$cs(s,[1,2],2,1)", "0 []"),
        (CountedSlice, "$cs(s,'abc',1,2)", "0 \"b\""),
        (CountedIncludes, "$ci(s,[1,NaN,3],NaN)", "2 true"),
        (CountedIncludes, "$ci(s,'abc','c')", "0 true"),
        (CountedIndexOf, "$cx(s,[1,2,3],2)", "2 1"),
        (CountedIndexOf, "$cx(s,[1,NaN],NaN)", "2 -1"),
        (CountedIndexOf, "$cx(s,'abc','c')", "0 2"),
    ] {
        helper.require(&plan);
        probe.push_str(&format!(
            "n=0;v={call};console.log(n+' '+JSON.stringify(v));"
        ));
        expected.push_str(&format!("{answer}\n"));
    }
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers.definitions(&plan, false, true).unwrap();
    let script = format!("{helpers}let n,v;const s=k=>{{n+=k}};{probe}");
    let said = String::from_utf8(crate::tests::run_js(&script)).unwrap();
    assert_eq!(said, expected);
}

/// The counted calls of an action and of a development page's view keep their values, leave a
/// branch not taken uncounted, stop at the limit and start the next turn with a whole budget.
#[test]
fn counted_calls_stop_at_the_limit_and_start_each_turn_anew() {
    let mut act_scope = Scope::default();
    act_scope.turns = true;
    let multi_src = r#"component App:
  state xs = ["alpha", "beta", "gamma"]
  state flag = false
  state text_v = "a,b,c,d"
  state out = ""
  action run_all:
    let a = xs.includes("alpha") && xs.includes("beta") && xs.includes("gamma")
    let b = xs.slice(0, 2).concat(xs.slice(1, 3))
    let c = text_v.split(",").slice(0, 2).join("-")
    let d = text_v.split(",").indexOf("c")
    let e = flag ? range(70000).slice(0, 1).length : 0
    out = `${a}:${b.length}:${c}:${d}:${e}`
  view:
    column:
      button "Run" press=run_all()
      text `${out}:${xs.includes("alpha")}:${xs.includes("beta")}:${text_v.split(",").length}:${text_v.split(",").slice(0, 2).length}`
"#;
    let mc = contract::compile(multi_src).unwrap();
    let mut prod = Plan::new(&mc);
    prod.facts.development = false;
    let prod_act = crate::expr::lower(&prod, prod.actions[0].body, &act_scope).unwrap();
    let prod_helpers = prod
        .facts
        .expr_helpers
        .get()
        .definitions(&prod, false, true)
        .unwrap();
    let prod_probe = format!(
        "{prod_helpers}\nlet s0=['alpha','beta','gamma'],s1=false,s2='a,b,c,d',s3='';const write=(i,v)=>{{if(i===3)s3=v}};\n\
         function run(){{{prod_act}}}\nrun();console.log(s3);\n\
         s1=true;try{{run();console.log('NO_TRAP')}}catch(e){{console.log(e.message.split(':')[0])}}\n\
         s1=false;run();console.log('FRESH:'+s3);"
    );
    assert_eq!(
        String::from_utf8(crate::tests::run_js(&prod_probe)).unwrap(),
        "true:4:a-b:2:0\nIterationLimit\nFRESH:true:4:a-b:2:0\n"
    );
    let mut dev = Plan::new(&mc);
    dev.facts.development = true;
    let text_expr = dev.bindings.iter().max_by_key(|b| b.expr.len).unwrap().expr;
    let dev_view = crate::expr::lower(&dev, text_expr, &Scope::at_arm(&dev, None)).unwrap();
    let dev_act = crate::expr::lower(&dev, dev.actions[0].body, &act_scope).unwrap();
    let dev_helpers = dev
        .facts
        .expr_helpers
        .get()
        .definitions(&dev, true, true)
        .unwrap();
    let dev_probe = format!(
        "{dev_helpers}\nlet s0=['alpha','beta','gamma'],s1=false,s2='a,b,c,d',s3='';const write=(i,v)=>{{if(i===3)s3=v}};\n\
         function run(){{{dev_act}}}\nrun();console.log({dev_view});\n\
         s1=true;try{{run();console.log('NO_TRAP')}}catch(e){{console.log(e.message.split(':')[0])}}\n\
         s1=false;run();console.log('FRESH:'+{dev_view});"
    );
    assert_eq!(
        String::from_utf8(crate::tests::run_js(&dev_probe)).unwrap(),
        "true:4:a-b:2:0:true:true:4:2\nIterationLimit\nFRESH:true:4:a-b:2:0:true:true:4:2\n"
    );
}

/// Each script of a split release page and of a development page defines the counted helpers that
/// it calls, or the opening document does. A helper that no route calls is in neither.
#[test]
fn split_route_emission_carries_reachable_counted_helpers_without_dangling_calls() {
    let source = r#"routes nav:
  home "/" render=build
  catalog "/catalog" render=build
  notfound render=build
component App:
  state xs = ["alpha", "beta", "gamma"]
  state raw = "a,b,c,d"
  state out = ""
  action follow(url: string):
    nav = go(nav, url)
  action run_catalog:
    let a = xs.includes("alpha")
    let b = xs.slice(0, 2).concat(xs.slice(1, 3))
    let c = raw.split(",").slice(0, 2).join("-")
    out = `${a}:${b.length}:${c}`
  view:
    column navigationKey="main" navigate=follow:
      link href="/catalog":
        text "Catalog"
      if top(nav).name == "home":
        text "PAD"
      elif top(nav).name == "catalog":
        column:
          button "Run" press=run_catalog
          text `${out}:${raw.split(",").slice(0, 2).length}`
      else:
        text "Missing"
"#
    .replace("PAD", &"x".repeat(1400));
    for development in [false, true] {
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = development;
        let site = crate::prepare(&request).unwrap();
        let read = |f: &str| std::str::from_utf8(&site.files[f.trim_start_matches('/')]).unwrap();
        let (boot, pieces): (&str, Vec<(&str, &str)>) = if !development {
            let regions = site
                .regions
                .as_ref()
                .expect("expected split route regions in prod");
            assert_eq!(regions["single_session"], true);
            let boot = read(
                regions["entries"]["index.html"]["boot"]
                    .as_str()
                    .unwrap_or("index.html"),
            );
            let catalog_tpl = read(regions["templates"]["catalog"].as_str().unwrap());
            (boot, vec![("boot", boot), ("catalog_tpl", catalog_tpl)])
        } else {
            let html = read("index.html");
            (html, vec![("index.html", html)])
        };
        let mut saw_counted_call = false;
        for (label, text) in pieces {
            for sym in [
                "$cr", "$cj", "$cm", "$cc", "$cf", "$cp", "$cg", "$cs", "$ci", "$cx",
            ] {
                let call = format!("{sym}(");
                let def = format!("function {sym}(");
                if text.contains(&call) {
                    saw_counted_call = true;
                    assert!(
                        text.contains(&def) || boot.contains(&def),
                        "split {label} (dev={development}) calls {sym}( without {def} in {label} or boot"
                    );
                }
            }
            for unused in ["function $cg(", "function $cm(", "function $cx("] {
                assert!(
                    !text.contains(unused),
                    "unused {unused} leaked into split {label} (dev={development})"
                );
            }
        }
        assert!(
            saw_counted_call,
            "expected counted helper calls in split emission (dev={development})"
        );
    }
}

#[test]
fn rollback_restores_and_retirement_releases_the_cached_step_count() {
    let script = r#"
let routeSeen=scopeNew();
const read=n=>$derive(true,run=>derived('d|0|',[n],()=>{$step(n);return 1},0,run));
read(3);
cacheUndo=[];
read(8);
cacheRefuse();
$each([0],false,()=>{const before=$left;read(3);console.log(before-$left)});
const held=maps.filter(m=>m.size);
scopeRetire(null,routeSeen);
if(!deriveCache.size)throw Error('missing cached row');
scopeRetire(routeSeen,null);
if(held.some(m=>m.size))throw Error('retired key still retained');
"#;
    let journal = crate::tests::form(include_str!("binding-journal.js"), &["journal"]);
    let runtime = cache_runtime(true, true, false, false, true);
    let scopes = crate::tests::form(include_str!("binding-scopes.js"), &[]);
    let retire = crate::tests::form(include_str!("scope-retire.js"), &["derives"]);
    // Count a separate step table too, if one outlives the derive entry.
    let maps =
        "const maps=[];class Map extends globalThis.Map{constructor(){super();maps.push(this)}}";
    let counter = crate::tests::form(crate::expr::Helper::ListSteps.source(), &[]);
    let equality = crate::bindings::EQUALITY;
    let output = crate::tests::run_js(&format!(
        "{maps}{journal}{scopes}{retire}{runtime}{counter}{equality}{script}"
    ));
    assert_eq!(output, b"3\n");
}

#[test]
fn a_cached_reader_charges_the_list_steps_of_its_input() {
    // The view meets both size thresholds even though each arm is too small to split.
    let labels = "      text q\n".repeat(200);
    let conditions = "      if q == \"\":\n        text q\n".repeat(8);
    let source = format!(
        r#"component App:
  state q = ""
  view:
    column:
      if q != "":
        let pieces = q.split("-")
        let title = pieces.length.toString()
        text title
{labels}{conditions}"#
    );
    let compiled = contract::compile(&source).unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.development = true;
    plan.facts.derive_cache.set(true);
    let scope = Scope::at_arm(&plan, plan.derives[1].owner);
    let read = call(&plan, 1, &scope).unwrap();
    let output = crate::tests::run_js(&format!(
        r#"{}{}
        const k='row', s0='x-y-z', $work={{derives:{{}}}};
        for (let i=0;i<2;i++) $derive(false,run=>{{
            const title=run(()=>{read});
            console.log(title,run.steps,$work.derives[1]);
        }});"#,
        super::prelude(&plan),
        for_page(&plan, false, false, false),
    ));
    assert_eq!(String::from_utf8(output).unwrap(), "3 3 1\n3 3 1\n");
}
