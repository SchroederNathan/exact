use super::*;

#[path = "derive_label_tests.rs"]
mod labels;
#[path = "list_steps_tests.rs"]
mod list_steps;
#[path = "derive_read_tests.rs"]
mod reads;

fn prelude(plan: &Plan) -> String {
    let definitions = emit_definitions(plan);
    // A development page's derives count their list steps.
    let helpers = plan.facts.expr_helpers.get();
    let helpers = helpers
        .definitions(plan, plan.facts.development, true)
        .unwrap();
    format!(
        "{}{}{}{helpers}{definitions}",
        crate::bindings::EQUALITY,
        equality(),
        include_str!("finite.js")
    )
}

fn execute(script: &str) -> bool {
    crate::tests::bun::run(script).status.success()
}

fn run(source: &str, seed: bool) -> bool {
    let plain = runtime(false, false, false);
    let compiled = contract::compile(source).unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.development = true;
    plan.facts.derive_cache.set(true);
    let call = call(&plan, 1, &Scope::default()).unwrap();
    let prelude = prelude(&plan);
    let runtime = if seed {
        assert_eq!(plain.matches("if(old&&").count(), 1);
        plain.replace("if(old&&", "if(false&&old&&")
    } else {
        plain
    };
    let script=format!("{prelude}const $work={{derives:{{}}}};let s0=0;{runtime}{call};{call};s0=2;{call};if($work.derives[0]!==2||$work.derives[1]!==1)process.exit(1);");
    execute(&script)
}
#[test]
#[ignore = "hourly: derives pull once and equal values cut off their readers"]
fn derives_pull_once_and_equal_values_cut_off_their_readers() {
    let source="component App\n  state n = 0\n  derive parity = n % 2\n  derive label = `${parity}`\n  action change\n    n = n + 2\n  view\n    text label\n";
    assert!(run(source, false));
    assert!(
        !run(source, true),
        "seeded repeated derive work must fail the same count check"
    );
}
#[test]
#[ignore = "hourly: conditional dependencies do not pull an unread trap"]
fn conditional_dependencies_do_not_pull_an_unread_trap() {
    let plain = runtime(false, false, false);
    let source="component App\n  state show = false\n  state zero = 0\n  derive unused = zero\n  derive value = show ? 1 / zero : 1\n  view\n    text `${value}`\n";
    let compiled = contract::compile(source).unwrap();
    let mut engine =
        exact_core_engine::CoreEngine::new(compiled.clone(), 1, crate::tests::host()).unwrap();
    assert!(
        exact_engine_api::Engine::open(&mut engine, "/").is_ok(),
        "CoreEngine decides when an unread derive traps"
    );
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let expr = call(&plan, 1, &Scope::default()).unwrap();
    let prelude = prelude(&plan);
    let script=format!("{prelude}let s0=false,s1=0;{plain}if({expr}!==1)process.exit(1);s0=true;let trapped=false;try{{{expr}}}catch{{trapped=true}}if(!trapped)process.exit(1);");
    assert!(execute(&script));
}
#[test]
fn unread_root_refusals_keep_the_copied_runners_turn_boundary() {
    let plain = runtime(false, false, false);
    let source="component App\n  state zero = 1\n  derive bad = 1 / zero\n  action change\n    zero = 0\n  view\n    button press=change\n      text \"safe\"\n";
    let compiled = contract::compile(source).unwrap();
    let mut engine =
        exact_core_engine::CoreEngine::new(compiled.clone(), 1, crate::tests::host()).unwrap();
    exact_engine_api::Engine::open(&mut engine, "/").unwrap();
    assert!(engine.act_by_name("change", &[]).is_err());
    assert_eq!(engine.slot_by_name("zero").unwrap().as_number(), Some(1.));
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let (_, checks, _) = validation(&plan).unwrap();
    let prelude = prelude(&plan);
    for (seed, check) in [(false, checks.as_str()), (true, "")] {
        let script=format!("{prelude}let s0=1;{plain}{checks}s0=0;let trapped=false;try{{{check}}}catch{{trapped=true;s0=1}}if(!trapped||s0!==1)process.exit(1);");
        assert_eq!(execute(&script), !seed);
    }
}

#[test]
#[ignore = "hourly: cache leaves distinguish signed zero and retain nan"]
fn cache_leaves_distinguish_signed_zero_and_retain_nan() {
    let plain = runtime(false, false, false);
    let accepts = |comparison: &str| {
        let script = format!("{comparison}{plain}if(cacheEqual(-0,0)||cacheEqual([-0],[0])||cacheEqual([[-0]],[[0]])||!cacheEqual(NaN,NaN))process.exit(1);let calls=0;derived('d|0|',[NaN],()=>{{calls++;return NaN}});derived('d|0|',[NaN],()=>{{calls++;return NaN}});if(calls!==1)process.exit(2);");
        execute(&script)
    };
    assert!(accepts(crate::bindings::EQUALITY));
    assert!(!accepts(
        &crate::bindings::EQUALITY.replace("Object.is(a,b)", "(a===b)")
    ));
}

#[test]
fn a_replacement_list_is_compared_by_content_only_once() {
    let plain = runtime(false, false, false);
    let bindings = crate::bindings::tests::plain_runtime();
    let equality = crate::bindings::EQUALITY;
    assert!(execute(&format!(
        r#"{equality}{plain}{bindings}
for(const cache of [derived.bind(null,'d|0|'),kept.bind(null,0,'')]){{
let reads=0, calls=0;
const read=list=>cache([list],()=>{{calls++;return list}});
const first=read([1]), copy=[1];
Object.defineProperty(copy,0,{{get(){{reads++;return 1;}}}});
if(read(copy)!==first||read(copy)!==first||reads!==1||calls!==1)process.exit(1);
if(read([2])[0]!==2||calls!==2)process.exit(2);
}}"#
    )));
}

#[test]
fn a_refused_dependency_leaves_its_caller_uncached() {
    let compiled = contract::compile(
        r#"component App:
  derive clock = performanceNow()
  derive seconds = clock / 1000
  view:
    text seconds.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    for _ in 0..2 {
        assert_eq!(
            call(&plan, 1, &Scope::default()).unwrap_err(),
            "resource standard function:PerformanceNow"
        );
    }
}

#[test]
fn a_cached_derive_reads_a_visit_draft_once() {
    let source = include_str!("../tests/fixtures/reply-visits.contract")
        .replace("action edit", "derive echo = draft + draft\n  action edit")
        .replace("value=draft", "value=echo");
    let compiled = contract::compile(&source).unwrap();
    let plan = Plan::new(&compiled);
    define(&plan, 0).unwrap();
    assert_eq!(prelude(&plan).matches("routeLocal(").count(), 1);
}

#[test]
fn forwarding_a_derived_row_field_reads_its_draft_once() {
    let source = include_str!("../tests/fixtures/reply-visits.contract")
        .replace(
            "action edit",
            "derive row = Detail(labels=[draft])\n  derive echo = row.labels\n  action edit",
        )
        .replace("value=draft", "value=(echo.at(0) ?? \"\")");
    let compiled = contract::compile(&source).unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    define(&plan, 1).unwrap();
    assert_eq!(prelude(&plan).matches("routeLocal(").count(), 1);
}

#[test]
fn only_arguments_independent_of_the_row_share_a_cache_entry() {
    let compiled = contract::compile(
        r#"source read(part: string) -> string:
  url "https://feed.example/{part}"
component App:
  resource labels = read(part) for part in ["a", "b"] key=part as shape string
  state prefix = "new"
  state fresh = "new"
  state one = "a"
  action change:
    prefix = "used"
  view:
    column:
      button("Change", press=change)
      for item in ["a", "b"] key=item:
        Entry(title=(prefix==fresh ? "n" : "u"), code=(item==one ? "1" : "2"), busy=(pending(labels) && prefix == "used"))
component Entry(title: string, code: string, busy: bool):
  view:
    Label(title=title, code=code, busy=busy)
component Label(title: string, code: string, busy: bool):
  view:
    text `${title} ${code} ${busy}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let scope = Scope::at_arm(&plan, plan.derives[2].owner.unwrap());
    let title = call(&plan, 1, &scope).unwrap();
    let code = call(&plan, 3, &scope).unwrap();
    let busy = call(&plan, 5, &scope).unwrap();
    let script = format!(
        r#"{}{}
let s0="new";
const s1="new",s2="a";
const resources=[{{pending:true}}];
function read(k){{const items=[k];return {title}+{code};}}
if(read('a')!=='n1'||read('b')!=='n2')throw Error('initial');
s0='used';
if(read('b')!=='u2'||read('a')!=='u1')throw Error('changed');
if(deriveCache.size!==3)throw Error('expected two codes and one title across both components');
function pending(k){{const items=[k];return {busy};}}
if(!pending('a')||!pending('b'))throw Error('pending');
resources[0].pending=false;
if(pending('b')||pending('a'))throw Error('response');
if(deriveCache.size!==5)throw Error('the two busy readers should each share one entry');
"#,
        runtime(false, false, false),
        prelude(&plan),
    );
    crate::tests::run_js(&script);
}

#[test]
fn an_instance_slot_needs_the_row_key_but_no_frame_arrays() {
    let compiled = contract::compile(
        r#"component App:
  view:
    column:
      for row, i in [1, 2] key=row:
        Entry(seed=row + i)
component Entry(seed: number):
  state saved = seed
  derive doubled = saved + saved
  view:
    text doubled.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let id = plan
        .derives
        .iter()
        .position(|d| plan.str(d.name).starts_with("doubled"))
        .unwrap();
    let scope = Scope::at_arm(&plan, plan.derives[id].owner.unwrap());
    let rollback = || crate::bindings::cache_runtime(&plan, false, false, false, false);
    assert!(rollback().contains("typeof deriveCache"));
    let value = call(&plan, id as u32, &scope).unwrap();
    let bindings = rollback();
    assert!(!bindings.contains("typeof deriveCache"));
    crate::tests::run_js(&format!(
        r#"{}{}{bindings}
const slots={{a:{{value:1}},b:{{value:2}}}};
function routeLocal(_,k){{return slots[k]}}
function read(k){{return {value}}}
if(read('a')!==2 || read('b')!==4) throw Error('wrong instance');
slots.a.value=3;
if(read('a')!==6 || read('b')!==4 || deriveCache.size!==2) throw Error('stale slot');
cacheRefuse();
if(deriveCache.size)throw Error('stale cache');"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn moving_a_row_preserves_its_field_and_forwarded_argument() {
    let plain = runtime(true, false, false);
    let source = "type Row = {\n  id: number,\n  label: string,\n}\ncomponent App:\n  state rows = [Row(id=1, label=\"one\"), Row(id=2, label=\"two\")]\n  view:\n    column:\n      for row in rows key=row.id:\n        Label(value=row.label)\ncomponent Label(value: string):\n  view:\n    Caption(label=value)\ncomponent Caption(label: string):\n  derive caption = label + \"!\"\n  view:\n    text caption\n";
    let compiled = contract::compile(source).unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.development = true;
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    plan.facts.indexed.set(true).unwrap();
    let mut scope = Scope::at_arm(&plan, plan.derives[2].owner.unwrap());
    scope.turns = true;
    let expr = call(&plan, 2, &scope).unwrap();
    let script = format!(
        r#"{}{plain}
const $work={{derives:{{}}}};
function read(k,label,index){{const items=[[1,label],index];return {expr};}}
if([read('x','A',0),read('x','A',1),read('x','B',1),read('y','B',1)].join('')!=='A!A!B!B!')process.exit(1);
if([0,1,2].some(id=>$work.derives[id]!==3))process.exit(1);
if(deriveCache.get('d|0|x').inputs!=='B')process.exit(2);
if(deriveCache.size!==6||![...deriveCache.keys()].every(k=>routeSeen.entries.has(k)))throw Error('owners');
scopeRetire(null,routeSeen);
scopeRetire(routeSeen,null);
if(deriveCache.size)throw Error('retired');
"#,
        prelude(&plan) + &crate::bindings::scope_runtime(&plan, "", None)
    );
    crate::tests::run_js(&script);
}

#[test]
fn a_route_summary_tracks_only_the_first_visit_and_the_stack_length() {
    let compiled = contract::compile(
        r#"routes nav:
  home "/" render=build
component App:
  derive summary = (stack(nav).at(0) ?? top(nav)).name
  derive count = stack(nav).length
  view:
    text summary
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let deps = |id: usize| inputs(&plan, plan.derives[id].body, &Scope::default()).unwrap();
    assert_eq!(deps(0), ["nav.stack?.[0]", "routeTop()?.[1]"]);
    assert_eq!(deps(1), ["nav.stack?.length"]);
}

#[test]
#[ignore = "hourly: field paths and conservative reads keep their outcomes"]
fn field_paths_and_conservative_reads_keep_their_outcomes() {
    let plain = runtime(false, false, false);
    let prefix = "type Inner = {\n  value: number,\n}\ntype Box = {\n  inner: Inner,\n  other: number,\n  items: number[],\n  show: bool,\n}\ncomponent App:\n  state box = Box(inner=Inner(value=1), other=9, items=[3, 4], show=true)\n  state selected = true\n  state index = 0\n";
    for (body, expected, calls) in [
        ("box.inner.value", vec![1, 1, 2], 2),
        ("[1, 2].filter(n => box.show).length", vec![2, 0, 0], 2),
        ("box.items.length", vec![2, 2, 3], 2),
        (
            "box.items.length + [1, 2].filter(n => n > 1).length",
            vec![3, 3, 4],
            2,
        ),
        (
            "[1, 2].filter(n => [n].map(m => m).length > 0 && box.show).length",
            vec![2, 0, 0],
            2,
        ),
        ("box.items.isEmpty() ? 1 : 0", vec![0, 0, 0], 1),
        ("box.items.length > 0 ? 1 : 0", vec![1, 1, 1], 1),
        ("box.items.length > 1 ? 1 : 0", vec![1, 1, 1], 1),
        ("box.items.length != 1 ? 1 : 0", vec![1, 1, 1], 1),
        ("box.items.length >= 3 ? 1 : 0", vec![0, 0, 1], 2),
        ("box.items.length == 2 ? 1 : 0", vec![1, 1, 0], 2),
        ("box.items.length > 2 ? 1 : 0", vec![0, 0, 1], 2),
        ("box.items.at(1.7) ?? 0", vec![4, 5, 4], 3),
        ("box.items.at(-1) ?? 0", vec![4, 5, 1], 3),
        (
            "(box.items.at(0) ?? 0) + sum(box.items)",
            vec![10, 11, 19],
            3,
        ),
        (
            "sum([0].map(i => box.items).at(0) ?? [0])",
            vec![7, 8, 12],
            3,
        ),
        (
            "match first(box.items) { case some(n) => n, case none => 0 }",
            vec![3, 3, 7],
            2,
        ),
        (
            "sum([1, 2].map(n => [n].filter(m => m < box.items.length).length))",
            vec![1, 1, 2],
            2,
        ),
        (
            "match first([1].map(n => box.items)) { case some(xs) => xs.at(1) ?? 0, case none => 0 }",
            vec![4, 5, 4],
            3,
        ),
        (
            "[3, 5].filter(n => n == (first(box.items) ?? 0)).length",
            vec![1, 1, 0],
            2,
        ),
        ("box.items.at(0) ?? 0", vec![3, 3, 7], 2),
        ("box.items.at(2) ?? 0", vec![0, 0, 1], 2),
        ("box.items.at(-2) ?? 0", vec![3, 3, 4], 2),
        ("box.items.at(-3) ?? 0", vec![0, 0, 7], 2),
        ("selected ? box.inner.value : box.other", vec![1, 1, 2], 3),
        (
            "match box.items.at(index) { case some(n) => n, case none => 0 }",
            vec![3, 3, 7],
            2,
        ),
        (
            "(match box.items.at(index) { case some(n) => n, case none => 0 }) + box.inner.value",
            vec![4, 4, 9],
            2,
        ),
    ] {
        let compiled = contract::compile(&format!(
            "{prefix}  derive value = {body}\n  view\n    text `${{value}}`\n"
        ))
        .unwrap();
        // Cover the signed literal that the release publisher produces.
        let compiled = if body == "box.items.at(-3) ?? 0" {
            crate::known_values::settle(compiled, &Default::default())
                .unwrap()
                .plan
        } else {
            compiled
        };
        let mut plan = Plan::new(&compiled);
        plan.facts.development = true;
        plan.facts.derive_cache.set(true);
        let expr = call(&plan, 0, &Scope::default()).unwrap();
        let prelude = prelude(&plan);
        let initial = slots(&plan)
            .iter()
            .enumerate()
            .map(|(at, id)| {
                format!(
                    "let s{at}={};",
                    ["[[1],9,[3,4],true]", "true", "0"][*id as usize]
                )
            })
            .collect::<String>();
        let mut script = format!("{prelude}{initial}const $work={{derives:{{}}}};{plain}const values=[{expr}];s0=[[1],10,[3,5],false];values.push({expr});s0=[[2],10,[7,4,1],false];values.push({expr});if(JSON.stringify(values)!=={:?}||$work.derives[0]!=={calls})process.exit(1);", serde_json::to_string(&expected).unwrap());
        if body.starts_with("match box.items.at(index)") {
            let slot = slots(&plan).binary_search(&2).unwrap();
            // Move the selection, then change only the newly selected entry.
            script.push_str(&format!(
                "s{slot}=-1.5;
                 if({expr}!==1)process.exit(1);
                 s0=[[2],10,[7,4,6],false];
                 if({expr}!==6)process.exit(1);"
            ));
        }
        assert!(execute(&script), "{body}: {script}");
        if body == "box.items.at(1.7) ?? 0" {
            let reuse = format!(
                "{script}s0=[[2],10,[8,4,1],false];if({expr}!==4||$work.derives[0]!==3)process.exit(1);"
            );
            assert!(execute(&reuse));
            assert!(!execute(&reuse.replace("s0?.[2]?.at(1.7)", "s0?.[2]")));
        }
        if body == "box.items.at(-1) ?? 0" {
            let seed = script.replace("s0?.[2]?.at(-1)", "s0?.[2]?.[0]");
            assert_ne!(script, seed);
            assert!(!execute(&seed));
        }
        if body == "box.inner.value" {
            let seed = script.replace("derived('d|0|',s0?.[0]?.[0],", "derived('d|0|',0,");
            assert_ne!(script, seed);
            assert!(!execute(&seed));
        }
    }
}

#[test]
fn literal_membership_only_depends_on_the_selection() {
    let compiled = contract::compile(
        r#"component App:
  state choice = 1
  derive sizes = [1, 2, 4, 8]
  derive offered = sizes.includes(choice)
  action choose:
    choice = 3
  view:
    button press=choose:
      text (offered ? "Yes" : "No")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let inputs = inputs(&plan, plan.derives[1].body, &Scope::default()).unwrap();
    assert_eq!(inputs, ["s0"]);
}

#[test]
fn page_dependencies_and_lengths_leave_the_prefix_lazy() {
    let compiled = contract::compile(
        r#"type Page = { items: string[3], token: string? }
component App:
  resource feed = read(cursor) pages cursor: string next page => page.token limit 3 as shape Page
  derive rows = feed.map(page => page.items).flat()
  derive count = feed.length + rows.length
  derive recent = feed.at(-1)
  view:
    text count.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    assert!(!share_checked_read(&plan, 0));
    let scope = Scope::default();
    let code = plan.derives[1].body;
    let deps = inputs(&plan, code, &scope).unwrap();
    assert_eq!(deps, inputs(&plan, plan.derives[2].body, &scope).unwrap());
    let body = crate::expr::lower(&plan, code, &scope).unwrap();
    let script = format!(
        r#"
const row={{version:{{}},get value(){{throw Error('eager pages')}}}},resources=[row];
const pageView=(r,field)=>({{length:field===-1?2:5,get value(){{throw Error('eager rows')}}}});
const versions=[{}];
if(versions.length!==1||versions[0]!==row.version||({body})!==7)throw Error('page dependencies');
"#,
        deps.join(",")
    );
    crate::tests::run_js(&script);
}

#[test]
fn seeded_callback_read_is_lazy_and_local_to_one_evaluation() {
    let source = r#"component App
  state items = [0, 1, 2, 3]
  state wanted = 2
  derive picked = wanted + 0
  derive offset = wanted > 1 ? none : some(1 - wanted)
  derive found = items.filter(x => x > 0 && x == picked + (offset ?? 0))
  view
    text found.length.toString()
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let read = call(&plan, 2, &Scope::default()).unwrap();
    let functions = plan.facts.derive_functions.borrow();
    let body = functions[&2].render_raw(2);
    let check = r#"
function verify(items, wanted, expected, n) {
    s0=items;
    s1=wanted;
    visits=offsets=0;
    const values=read();
    if (values.join()!==expected) throw Error('value');
    if (offsets!==n) throw Error('offsets '+offsets+' instead of '+n);
    if (visits!==n) throw Error('reads '+visits+' instead of '+n);
}
verify([],2,'',0);
verify([0,0],3,'',0);
verify([0,1,2,3],2,'2',1);
verify([0,1,2,3],1,'1',1);
verify([0,1,2,3],1,'1',0);
verify([0,1,2,3],0,'1',1);
"#;
    let plain = runtime(false, false, false);
    let runtime = format!(
        "{}{}{}{plain}let s0,s1,visits,offsets;
function d0(){{visits++;return s1;}}
function d1(){{offsets++;return s1>1?null:1-s1;}}
const read=()=>{read};",
        crate::bindings::EQUALITY,
        equality(),
        include_str!("finite.js")
    );
    for (fault, code) in [
        ("", body.to_owned()),
        (
            "offsets 3",
            body.replace("($d1??=[d1('')])[0]", "($d1??=d1(''))"),
        ),
        ("reads 3", body.replace("($d0??=d0(''))", "d0('')")),
        ("reads 1", body.replace("let $d0;", "let $d0=d0('');")),
        ("value", format!("let $d0;{}", body.replace("let $d0;", ""))),
    ] {
        let script = format!("{runtime}{code}{check}");
        let output = crate::tests::bun::run(&script);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), fault.is_empty(), "{body}\n{error}");
        assert!(error.contains(fault), "{fault}: {error}");
    }
}

#[test]
fn a_filter_reads_its_rows_threshold_once_when_needed() {
    let compiled = contract::compile(
        r#"component App:
  state readings = [0, 1, 2, 3]
  state offset = 0
  view:
    column:
      for bin in [1, 2] key=bin:
        let threshold = bin + offset
        let found = readings.filter(x => x > 0 && x >= threshold)
        text found.length.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let scope = Scope::at_arm(&plan, plan.derives[1].owner);
    let read = call(&plan, 1, &scope).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
let s0 = [0, 0], s1 = 0, calls = 0;
const threshold = d0;
d0 = (...args) => {{ calls++; return threshold(...args) }};
function check(k, bin, expected, count) {{
    const items = [bin];
    calls = 0;
    if ({read}.join() !== expected || calls !== count) throw Error('reads ' + calls);
}}
check('a', 1, '', 0);
s0 = [0, 1, 2, 3];
check('a', 1, '1,2,3', 1);
check('a', 1, '1,2,3', 0);
check('b', 2, '2,3', 1);
s1 = 2;
check('a', 1, '3', 1);
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn only_direct_root_traps_validate_before_the_view() {
    let plain = runtime(false, false, false);
    let source = r#"component App:
  state denom = 1
  derive ratio = 10 / denom
  derive label = ratio == 5 ? "five" : "other"
  derive caption = label == "five" ? "small" : "large"
  derive inverse = 1 / (ratio - 5)
  action halve:
    denom = 2
  view:
    column:
      button "Halve" press=halve
      text caption
"#;
    let mut compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let (_, checks, _) = validation(&plan).unwrap();
    assert_eq!(checks, "d0('');d3('');");
    assert_eq!(route_validators(&plan), [0, 3]);
    let script = format!(
        r#"{}{plain}
let s0=1;
{checks}
s0=2;
try {{
    {checks}
    throw Error("accepted division by zero");
}} catch (error) {{
    if (!error.message.includes("inverse")) throw error;
}}"#,
        prelude(&plan)
    );
    assert!(execute(&script));

    // If ratio runs at its use, label becomes the first settled reader.
    compiled.derives[0].unsettled = true;
    assert_eq!(route_validators(&Plan::new(&compiled)), [1, 3]);
}

#[test]
fn range_validation_indexes_only_the_root_that_builds_the_range() {
    let compiled = contract::compile(
        r#"component App:
  state count = 1
  derive rows = range(count)
  derive empty = rows.length == 0
  action edit:
    count = -1
  view:
    button (empty ? "Empty" : "Edit") press=edit
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let (lookup, checks, _) = validation(&plan).unwrap();
    assert_eq!(checks, "validateRanges();");
    assert!(lookup.contains(":d0"), "{lookup}");
    assert!(!lookup.contains(":d1"), "{lookup}");
}

#[test]
fn numeric_fields_and_list_items_still_check_their_own_finiteness() {
    let compiled = contract::compile(
        r#"type Quote = { price: number }
component App:
  state denom = 1
  derive quote = Quote(price=10 / denom)
  derive price = quote.price
  derive prices = [10 / denom]
  derive firstPrice = first(prices)
  derive lastPrice = prices.at(-1)
  derive count = prices.length
  action zero:
    denom = 0
  view:
    button "Zero" press=zero
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    assert!(validates(&plan, 1));
    assert!(validates(&plan, 3));
    assert!(validates(&plan, 4));
    assert!(!validates(&plan, 5));

    // Without a cache, the field and length reads inline the record and list.
    for (reader, name) in [(1, "quote"), (5, "prices")] {
        let body = crate::expr::expr(&plan, plan.derives[reader].body).unwrap();
        assert!(execute(&format!(
            r#"{}{}
let s0=0;
try {{ {body}; throw Error("accepted"); }}
catch(error) {{ if(!error.message.includes('NonFiniteValue') || !error.message.includes('{name}')) throw error; }}"#,
            prelude(&plan),
            crate::expr::Helper::FiniteParts.source(),
        )));
    }
    plan.facts.derive_cache.set(true);
    let price = call(&plan, 1, &Scope::default()).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
let s0=1;
if({price}!==10)throw Error("initial");
s0=2;
if({price}!==5||deriveCache.size!==1)throw Error("expected only the quote cache");
s0=0;
try {{ {price}; throw Error("accepted"); }}
catch(error) {{ if(!error.message.includes("NonFiniteValue"))throw error; }}"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn seeded_release_forwarders_keep_independent_refusals() {
    let plain = runtime(false, false, false);
    let mut compiled = contract::compile(
        r#"component App:
  state n = 1
  derive ratio = 10 / n
  derive firstRead = ratio
  derive secondRead = firstRead
  derive inverse = 1 / (secondRead - 5)
  derive directly = n
  action advance:
    n = n + 1
  view:
    button `${secondRead}` press=advance
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let (_, checks, _) = validation(&plan).unwrap();
    assert_eq!(checks, "d0('');d3('');");
    assert_eq!(call(&plan, 4, &Scope::default()).unwrap(), "s0");
    assert_eq!(call(&plan, 2, &Scope::default()).unwrap(), "d0('')");
    assert!(!prelude(&plan).contains("function d1("));
    assert!(execute(&format!(
        r#"{}{plain}
let s0=1;
{checks}
for(const [n,name] of [[0,"ratio"],[2,"inverse"]]){{
    s0=n;
    try {{ {checks} throw Error("accepted"); }}
    catch(error) {{ if(!error.message.includes(name)) throw error; }}
}}"#,
        prelude(&plan)
    )));
    compiled.derives[0].unsettled = true;
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    assert_eq!(call(&plan, 1, &Scope::default()).unwrap(), "d1('')");
}

#[test]
fn repeated_values_share_a_reader_only_without_a_row() {
    let source = r#"type Flag = { value: bool }
routes nav:
  tab home "/"
  tab items "/items"
  notfound
component App:
  state active = false
  action flip:
    active = !active
  view:
    column:
      button "Switch" press=flip
      for row in ["A", "B"] key=row:
        let first = active ? "On" : "Off"
        let second = active ? "On" : "Off"
        let third = active ? "On" : "Muted"
        let left = row
        let right = row
        let matches = ["A", "B"].filter(x => active)
        let others = ["A", "B"].filter(x => active)
        let one = Flag(value=active)
        let two = Flag(value=active)
        let here = [row]
        let there = [row]
        let fruits = ["Apple", "Pear"]
        let copy = ["Apple", "Pear"]
        text `${fruits.length} ${copy.length}`
        text (first + second + third + left + right)
        text `${matches.length} ${others.length} ${one.value} ${two.value} ${here.length} ${there.length}`
"#;
    let compiled = contract::compile(source).unwrap();
    for (dev, hooks) in [(true, false), (false, true), (false, false)] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = dev;
        plan.facts.test_hooks = hooks;
        plan.facts.derive_cache.set(true);
        let reads = (0..13)
            .map(|id| {
                let scope = Scope::at_arm(&plan, plan.derives[id].owner);
                call(&plan, id as u32, &scope).unwrap()
            })
            .collect::<Vec<_>>();
        assert_ne!(reads[3], reads[4]);
        assert_ne!(reads[0], reads[2]);
        assert_ne!(reads[9], reads[10]);
        for id in [0, 5, 7, 11] {
            assert_eq!(reads[id] == reads[id + 1], !dev && !hooks, "{reads:?}");
        }
    }
}

#[test]
fn row_scalars_read_current_fields_without_comparing_the_list() {
    let compiled = contract::compile(
        r#"type Product = { id: number, count: number, hidden: bool, label: string, code: string }
type Display = { enabled: bool, fallback: string }
component App:
  state display = Display(enabled=true, fallback="Offline")
  resource settings = load() as shape Display
  state products = [Product(id=1, count=2, hidden=false, label="Apple", code="P")]
  view:
    column:
      for p in products key=p.id:
        let available = !p.hidden && p.count > 0
        let first = p.label < p.code
        let label = available ? "Available" : "Sold out"
        let title = p.hidden ? "Hidden" : (display.enabled && settings.enabled ? p.label : display.fallback)
        let hidden = !available && p.count > 0
        let showCode = !hidden
        let choose = first && available
        let pair = available && available
        let four = pair && pair
        let eight = four && four
        let order = first ? "First" : "Last"
        let check = `${p.label}${p.code}` == "AppleP"
        let checked = check ? "Yes" : "No"
        let caption = p.code != "" ? p.code : p.label
        let matchCode = p.code == (p.hidden ? p.label : "") ? "yes" : "no"
        let packed = p.count * 3
        let remainder = packed - 2
        let stock = `${p.count}`
        if available:
          for n, i in range(2) key=n:
            let nested = `${stock}-${i}`
            text nested
        text remainder.toString()
        text caption
        text matchCode
        text order
        text checked
        text title
        text label
        text (first ? p.label : p.code)
        text (showCode && choose && eight ? "Code" : "Price")
"#,
    )
    .unwrap();
    for development in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        plan.facts.joined.set(true).unwrap();
        plan.facts.derive_cache.set(true);
        for i in 0..17 {
            define(&plan, i).unwrap();
        }
        let nested = Scope::at_arm(&plan, plan.derives[18].owner);
        let stock = call(&plan, 17, &nested).unwrap();
        let script = format!(
            r#"{}{}
const $work={{derives:{{}}}};
let s0=[true,"Offline"];
const resources=[{{value:[true,""]}}];
const item=(count,hidden,code="P")=>[[1,count,hidden,"Apple",code]];
const read=(count,hidden)=>d2('p',item(count,hidden));
if(read(1,false)!=='Available'||read(0,false)!=='Sold out'||read(1,true)!=='Sold out') process.exit(1);
if(deriveCache.size!=={expected}) process.exit(2);
if(!d1('p',item(1,false))||deriveCache.size!=={expected}+1) process.exit(3);
if(d3('p',item(1,false))!=="Apple"||d3('p',item(1,true))!=="Hidden") process.exit(4);
resources[0].value=[false,""];
if(d3('p',item(1,false))!=="Offline") process.exit(17);
resources[0].value=[true,""];
s0=[false,"Closed"];
if(d3('p',item(1,false))!=="Closed"||deriveCache.size!=={expected}+1+{extra}) process.exit(5);
if(!d5('p',item(1,false))||d5('p',item(1,true))) process.exit(6);
if(!d6('p',item(1,false))||d6('p',item(0,false))) process.exit(7);
if(!d9('p',item(1,false))||d9('p',item(1,true))) process.exit(8);
if(deriveCache.size!=={extra}*7+3) process.exit(9);
const before=deriveCache.size;
if(d10('p',item(1,false))!=="First"||deriveCache.size!==before+{extra}) process.exit(10);
if(d12('p',item(1,false))!=="Yes"||deriveCache.size!==before+{extra}+2) process.exit(11);
const earlier=deriveCache.size;
if(d13('p',item(2,false))!=="P"||d13('p',item(2,false,""))!=="Apple") throw Error("wrong fallback");
if(deriveCache.size!==earlier+{extra}) throw Error("cached fallback");
if(d14('p',item(2,false,""))!=="yes"||d14('p',item(2,true,""))!=="no") process.exit(12);
if(deriveCache.size!==earlier+{extra}+1) process.exit(13);
const total=count=>d16('p',item(count,false));
if(total(2)!==4||total(0)!==-2) process.exit(14);
let failure;
try {{ total(Number.MAX_VALUE); }} catch (e) {{ failure=e; }}
if(!failure?.message.includes("NonFiniteValue")||total(1)!==1) process.exit(15);
if(deriveCache.size!==earlier+3*{extra}+1) process.exit(16);
const prior=deriveCache.size;
function stock(count){{const k='p',items=[1,1,...item(count,false)];return {stock};}}
if(stock(4)!=='4'||stock(31)!=='31'||deriveCache.size!==prior+{extra}) process.exit(18);
"#,
            prelude(&plan),
            runtime(false, false, false),
            expected = 2 * usize::from(development),
            extra = usize::from(development),
        );
        assert!(execute(&script), "{script}");
    }
}

#[test]
fn changing_a_group_keeps_its_equal_rows() {
    let compiled = contract::compile(
        r#"type Group = { cards: number[], stamp: number }
component App:
  state stamp = 0
  state ids = [0, 1]
  derive groups = ids.map(g => Group(cards=[g, g * stamp], stamp=stamp))
  action tick:
    stamp = stamp + 1
  view:
    button `${groups.length}` press=tick
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    let expr = call(&plan, 0, &Scope::default()).unwrap();
    let prelude = prelude(&plan);
    let check = |cache| {
        execute(&format!(
            r#"{prelude}{cache}
let s0=0,s1=[0,1];
const before={expr};
s0++;
const after={expr};
if(before[0][1]!==0||after[0][1]!==1||before[0][0]!==after[0][0])process.exit(1);
if(before[1][0][1]!==0||after[1][0][1]!==1)process.exit(2);
s1=[0,2,1];
const inserted={expr};
if(inserted[0]!==after[0]||inserted[1][0][0]!==2||inserted[2]!==after[1])process.exit(3);
s1=[2,1];
const removed={expr};
if(removed.length!==2||removed[0]!==inserted[1]||removed[1]!==inserted[2])process.exit(4);
s1=[];
if({expr}.length)process.exit(5);
const old=[[[[1],[2],[3]]]], next=[[[[1],[4],[3]]]];
const cards=shareFields(old,next,2)[0][0];
if(cards[0]!==old[0][0][0]||cards[2]!==old[0][0][2]||cards[1][0]!==4)process.exit(6);
if(old[0][0][1][0]!==2||next[0][0][0]===cards[0])process.exit(7);
const groups=[[0,[1],0],[1,[2],0]];
const moved=shareFields(groups,[[1,[2],0],[0,[1],1]],2);
if(moved[0]!==groups[1]||moved[1][1]!==groups[0][1]||moved[1][2]!==1)process.exit(8);
const repeated=shareFields(moved,[[-0,[1],1],[0,[3],1]],2);
if(!Object.is(repeated[0][0],-0)||repeated[1][1][0]!==3)process.exit(9);"#
        ))
    };
    assert!(check(for_page(&plan, false, false, false)));
    assert!(!check(runtime(false, false, false)));
}

#[test]
fn sibling_rows_share_their_parents_prices() {
    let compiled = contract::compile(
        r#"component App:
  view:
    column:
      for group, zone in [2, 3] key=group:
        let prices = [group * 2 + zone, group * 3]
        let count = prices.filter(price => price > 5).length
        for row in [0, 1] key=row:
          let price = prices.at(row) ?? 0
          text (count + price).toString()
          match [1].at(row):
            some(extra):
              let total = (prices.at(row) ?? 0) + extra
              text total.toString()
            none:
              if row > 0:
                let offer = prices.at(row) ?? 0
                text (count + offer).toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    let [(plain, count), (bound, _), (empty, total)] = [2, 3, 4].map(|id| {
        let mut scope = Scope::at_arm(&plan, plan.derives[id].owner);
        scope.qualified_keys = true;
        (
            call(&plan, 0, &scope).unwrap(),
            call(&plan, 1, &scope).unwrap(),
        )
    });
    crate::tests::run_js(&format!(
        r#"{}{}
function read(k, row, group, zone=0) {{
    const items = [row, 0, group, zone];
    items.parent = String(zone);
    const prices = row === 0 ? {plain} : {empty};
    if ((row ? {total} : {count}) !== prices.filter(p => p > 5).length) throw Error('stale count');
    return prices;
}}
function matchPrice(k) {{
    const items = [1, undefined, 0, 0, 2, 0];
    items.parent = '0';
    return {bound};
}}
const first = read('a', 0, 2);
if (first[0] !== 4 || read('b', 1, 2) !== first) throw Error('computed twice');
if (deriveCache.size !== 2) throw Error('counted twice');
if (matchPrice('a') === first) throw Error('shared through a bound value');
if (read('c', 1, 3, 1)[0] !== 7 || read('a', 0, 2) !== first) throw Error('lost group');
if (read('b', 1, 4)[1] !== 12 || read('a', 0, 2)[0] !== 4) throw Error('stale group');
"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}

#[test]
fn nested_readers_compare_the_fields_they_display() {
    let compiled = contract::compile(
        r#"type Product = { name: string, stock: number }
component App:
  state products = [Product(name="Ball", stock=1)]
  view:
    column:
      for item, i in products key=item.name:
        if item.stock > 0:
          match first(products):
            some(extra):
              Show(name=item.name + extra.name, first=i == 0)
            none:
              text "empty"
component Show(name: string, first: bool):
  derive label = first ? name : "more"
  view:
    text label
"#,
    )
    .unwrap();
    for joined in [true, false] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = true;
        plan.facts.derive_cache.set(true);
        plan.facts.joined.set(joined).unwrap();
        plan.facts.indexed.set(true).unwrap();
        define(&plan, 2).unwrap();
        let args = if joined {
            "[extra,,item,i]"
        } else {
            "item,i,extra"
        };
        let script = format!(
            r#"{}{}
const $work={{derives:{{}}}};
function read(name,stock,i){{const item=[name,stock],extra=[stock===4?"?":"!",stock];return d2('p',{args});}}
const seen=[read("A",1,0),read("A",2,0),read("B",2,0),read("B",2,1),read("B",4,0),read("B",2,0)];
if(seen.join()!=="A!,A!,B!,more,B?,B!")throw Error(seen);
if($work.derives[2]!==5)throw Error(JSON.stringify($work));
"#,
            prelude(&plan),
            runtime(false, false, false),
        );
        crate::tests::run_js(&script);
    }
}

#[test]
fn a_nested_reader_tracks_the_outer_index_across_a_condition() {
    let compiled = contract::compile(
        r#"type Rate = { unit: number, fee: number }
type Group = { id: number, rate: Rate, title: string }
component App:
  state groups = [Group(id=1, rate=Rate(unit=2, fee=0), title="Goods")]
  state discounts = [0, 0]
  view:
    column:
      for group, position in groups key=group.id:
        let price = (group.rate.unit + position) / group.rate.unit + group.rate.fee - (discounts.at(position) ?? 0)
        if group.id >= 0:
          match groups.at(position):
            some(extra):
              for item, line in [1, 2] key=item:
                let amount = item > 1 ? price + extra.rate.unit : 0
                text `${line}: ${amount}`
            none:
              text "Missing"
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.development = true;
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let scope = Scope::at_arm(&plan, plan.derives[1].owner);
    let body = plan.derives[1].body;
    let mut reader = scope.clone();
    reader.pending_derives = Some(Pending::default());
    let frame = inputs(&plan, body, &scope).unwrap();
    let fields = inputs(&plan, body, &reader).unwrap();
    assert!(frame.contains(&"items[4]".into()));
    assert!(fields.contains(&"items[4]?.[1]?.[0]".into()));
    // Both callers expand price without walking it first to classify its effects.
    assert!(!plan
        .facts
        .effects
        .borrow()
        .contains_key(&plan.derives[0].body));
    // Both callers decode amount. They share the projections of price.
    assert_eq!(plan.facts.publication_work.input_body_decodes.get(), 3);
    let read = call(&plan, 1, &scope).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
const $work={{derives:{{}}}};
let s1=[0,0];
function check(item,line,extra,group,position,expected,other=0,fee=0) {{
    const items=[item,line,[1,[extra,other],"Goods"],undefined,[1,[group,fee],String(other)],position];
    const k='row';
    if ({read} !== expected) throw Error("stale amount");
}}
check(1,0,2,0,1,0);
check(2,0,2,2,0,3);
check(2,1,2,2,0,3);
s1=[0,2];
check(2,1,2,2,0,3,7);
s1=[0,0];
check(2,1,2,2,1,3.5);
check(2,1,2,4,1,3.25);
check(2,1,3,4,1,4.25);
check(2,1,3,4,1,5.25,0,1);
if ($work.derives[1]!==6) throw Error("an unused input invalidated amount");
s1=[0,2];
check(2,0,3,4,1,3.25,0,1);
s1=[0];
check(2,0,3,4,1,5.25,0,1);
try {{
    check(2,1,3,0,1,0);
    throw Error("expected division by zero");
}} catch (error) {{
    if (!error.message.includes("NonFiniteValue")) throw error;
}}
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn a_row_tracks_the_count_and_first_item_separately() {
    let compiled = contract::compile(
        r#"type Order = { id: number, prices: number[] }
component App:
  state orders = [Order(id=1, prices=[2, 3])]
  view:
    column:
      for order in orders key=order.id:
        let count = order.prices.length
        text count.toString()
      match first(orders):
        some(order):
          let price = first(order.prices) ?? 0
          text price.toString()
        none:
          text "Empty"
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.development = true;
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    define(&plan, 0).unwrap();
    define(&plan, 1).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
const $work={{derives:{{}}}};
function check(prices,count,price){{
    const items=[[1,prices]];
    if(d0('row',items)!==count||d1('arm',items)!==price)throw Error(prices);
}}
check([2,3],2,2);
check([2,4],2,2);
check([5,4],2,5);
check([],0,0);
if($work.derives[0]!==2||$work.derives[1]!==3)throw Error(JSON.stringify($work));
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn a_published_constant_needs_no_cache_entry() {
    let compiled = contract::compile(
        r#"component App:
  state n = 1
  derive limit = 5
  derive title = "Total"
  derive over = n > limit
  view:
    text (over ? title : `${limit}`)
"#,
    )
    .unwrap();
    for development in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        for id in 0..3 {
            define(&plan, id).unwrap();
        }
        let functions = plan.facts.derive_functions.borrow();
        let cached = [0, 1, 2].map(|id| functions[&id].render_raw(id).contains("derived("));
        assert_eq!(cached, [development, development, true], "{functions:?}");
        if !development {
            assert_eq!(functions[&0].render_raw(0), "function d0(k){return 5;}");
            assert_eq!(
                functions[&1].render_raw(1),
                r#"function d1(k){return "Total";}"#
            );
        }
    }
}

#[test]
fn shared_tables_keep_each_frame_and_follow_only_reachable_calls() {
    let compiled = exact_plan::Plan::default();
    let plan = Plan::new(&compiled);
    let mut entries = plan.facts.derive_functions.borrow_mut();
    for id in 0..16 {
        entries.insert(
            id,
            DeriveEntry::Structured(std::sync::Arc::new(StructuredDerive {
                params: "items".into(),
                guard: "".into(),
                owned: true,
                direct: false,
                unsettled: false,
                list_steps: false,
                nested: false,
                development: true,
                check_fn: Some("check"),
                label: format!("\"field#{id}\"").into(),
                deps_template: "[items[0],\x010\x01,\x001\x00]".into(),
                body_template: "\x000\x00(k)+items[0]+\x010\x01".into(),
                // The second column mixes a tabled function with a named one.
                callees: Box::new([id + 20, if id == 0 { 1 } else { 20 }]),
                route_slots: Box::new([id as usize]),
                route_slot_decls: Box::new([0]),
            })),
        );
        entries.insert(
            id + 20,
            DeriveEntry::Raw(format!("function d{}(k){{return {id}}}", id + 20).into()),
        );
    }
    let raw: String = entries
        .iter()
        .map(|(&id, entry)| entry.render_raw(id))
        .collect();
    drop(entries);
    let roots: String = (0..16).map(|id| format!("verify({id},d{id});")).collect();
    let js = emit_reachable_definitions_checked(&plan, &[&roots], false).unwrap();
    assert!(js.contains("$dt1_4") && js.len() < raw.len(), "{js}");
    let script = format!(
        r#"
        const $work={{derives:{{}}}}, routeLocal=i=>({{value:i*10}});
        function derived(key,deps,f){{
            if(!key.endsWith('|row') || deps[2] !== (key==='d|0|row' ? d1 : d20))throw Error(key);
            return f();
        }}
        function check(value,label){{return [value,label]}}
        function verify(i,f){{
            const [v,label]=f('row',[3]);
            if(v!==11*i+3||label!=='field#'+i||$work.derives[i]!==1)throw Error(i);
        }}
        {}{js}{roots}"#,
        crate::expr::Helper::DeriveWork.source()
    );
    assert!(execute(&script));
    let one =
        emit_reachable_definitions_checked(&plan, &["d1('',[3]);obj.d2();$d3();"], false).unwrap();
    assert!(one.contains("function d20(") && one.contains("function d21("));
    let cached =
        emit_reachable_definitions_checked(&plan, &["deriveCache.get('d|1|');"], false).unwrap();
    assert_eq!(cached, one);
    assert_eq!(one.matches("function d").count(), 3);
}

#[test]
fn development_counts_a_refused_derive_before_its_check() {
    let compiled = contract::compile(
        r#"component App:
  state n = 1
  derive inverse = 1 / n
  derive result = inverse + 1
  action reset:
    n = 0
  view:
    text result.toString()
"#,
    )
    .unwrap();
    for cached in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = true;
        plan.facts.derive_cache.set(cached);
        let read = crate::expr::lower(&plan, plan.derives[1].body, &Scope::default()).unwrap();
        crate::tests::run_js(&format!(
            r#"{}
            const $work={{derives:{{}}}};
            let s0=1;
            {}
            if ({read}!==2 || $work.derives[0]!==1) throw Error("first read");
            s0=0;
            let failure;
            try {{ {read} }} catch (e) {{ failure=e }}
            if (!failure?.message.includes("NonFiniteValue")) throw Error("missing refusal");
            if ($work.derives[0]!==2) throw Error("missed evaluation");
            "#,
            prelude(&plan),
            runtime(false, false, false)
        ));
    }
}

#[test]
fn pending_derives_follow_references_in_code_only() {
    let compiled = contract::compile(
        r#"component App:
  state x = 1
  derive a = x + 1
  derive b = x + 2
  view:
    text `${a}:${b}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let pending = Pending::default();
    pending.borrow_mut().extend([0, 1]);
    flush_pending_in_js(&plan, &pending, "defer(d1, 'd0()')").unwrap();
    assert_eq!(
        plan.facts
            .derive_functions
            .borrow()
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [1]
    );
    pending.borrow_mut().push_back(0);
    let js = "const r=cond?d0:d1;";
    flush_pending_in_js(&plan, &pending, js).unwrap();
    let emitted = emit_reachable_definitions_checked(&plan, &[js], false).unwrap();
    assert!(emitted.contains("function d0(") && emitted.contains("function d1("));
}

#[test]
fn derive_names_respect_js_token_boundaries() {
    let js = r#"
        const s='d0', t="d0", u=`d0 ${`d1 ${d2}`}`, r=/['"d3]/; // d4
        /* d5 */ obj.d6; obj . d7; obj?./*x*/d8;
        const o={d9:1,d10 /*x*/:2, d11, [d12]:3};
        let πd13=d14π; d015; [...d16()]; cond ? d17 : d18;
    "#;
    let mut refs = BTreeSet::new();
    emit::collect_derive_ident_refs(js, &mut refs, None);
    assert_eq!(refs, BTreeSet::from([2, 11, 12, 16, 17, 18]));
}

#[test]
fn cache_lookups_only_retain_derives_in_code() {
    let compiled = exact_plan::Plan::default();
    let plan = Plan::new(&compiled);
    plan.facts
        .derive_functions
        .borrow_mut()
        .insert(0, DeriveEntry::Raw("function d0(){}".into()));
    let emit = |js: &str| emit_reachable_definitions_checked(&plan, &[js], false).unwrap();
    let read = "deriveCache.get('d|0|')";
    assert!(emit(&format!("\"{read}\";/*{read}*/`{read}`")).is_empty());
    assert!(emit(read).contains("function d0("));
}

#[test]
fn split_derives_check_all_emitted_bodies() {
    let compiled = contract::compile(
        r#"component App:
  state x = 1
  derive a = x + 1
  derive b = a + 2
  view:
    text `${b}`
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    for (tx, regions) in [(false, false), (true, false), (false, true)] {
        plan.facts.tx_split = tx;
        let refs = &["const r=cond?d0:d1;"];
        let safe = &["const s='d0'; `d1`; obj.d0; ({d0:1,d1:2});"];
        let missing =
            |js: &[&str]| emit_reachable_definitions_checked(&plan, js, regions).unwrap_err();
        let error = missing(refs);
        assert!(error.contains("d0") && error.contains("d1"), "{error}");
        assert!(missing(&["`a${d0}b`"]).contains("d0"));
        assert!(emit_reachable_definitions_checked(&plan, safe, regions)
            .unwrap()
            .is_empty());
        define(&plan, 1).unwrap();
        let functions = emit_reachable_definitions_checked(&plan, safe, regions).unwrap();
        assert_eq!(functions.contains("function d1("), tx || regions);
        plan.facts.derive_functions.borrow_mut().remove(&0);
        assert!(missing(&["d1('')"]).contains("d0"));
        if tx || regions {
            assert!(missing(safe).contains("d0"));
        } else {
            assert!(emit_reachable_definitions_checked(&plan, safe, regions)
                .unwrap()
                .is_empty());
        }
        plan.facts.derive_functions.borrow_mut().clear();
    }
}
