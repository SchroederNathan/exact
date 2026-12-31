use super::build;

const MAPPED_RANGE: &str = r#"routes nav:
  tab home "/"
  tab other "/other"
  notfound

type Row = { cells: number[] }
component App:
  state rows: Row[] = []
  derive visible = rows.slice(0, 10)
  action load(size: number):
    rows = range(size).map(i => Row(cells=range(100).map(j => i * 100 + j)))
  view:
    main:
      button "Small" press=load(10)
      button "Large" press=load(1000)
      for row, i in visible key=i:
        text row.cells.length.toString()
"#;

#[test]
fn seeded_mapped_range_builds_only_the_result() {
    let page = build(MAPPED_RANGE).unwrap();
    let helper = page
        .split_once("const $range=")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    let (_, small) = page.split_once("((p0)=>{").unwrap();
    let (load, _) = small.split_once("(p0);})(10)").unwrap();
    assert!(page.contains(&format!("((p0)=>{{{load}(p0);}})(1000)")));
    let rows = page
        .split_once(&format!("function {load}(p0){{"))
        .unwrap()
        .1
        .split_once("}function ")
        .unwrap()
        .0;
    let script = r#"
let extra = 0;
function counted(n, f) {
    if (!f) extra++;
    return $range(n, f);
}
function check(make, n) {
    extra = 0;
    const rows = make(n);
    if (rows.length !== n) throw Error('length');
    for (let r = 0; r < n; r++) {
        const [cells] = rows[r];
        if (cells.length !== 100) throw Error('columns');
        for (let c = 0; c < 100; c++) if (cells[c] !== r * 100 + c) throw Error('value');
    }
    if (extra) throw Error('intermediate ranges ' + extra);
}
function refuses(run, message) {
    try { run(); } catch (e) { if (e.message === message) return; throw e; }
    throw Error('accepted ' + message);
}
for (const n of [8, 64]) {
    refuses(() => check(size => counted(size).map(r =>
        [counted(100).map(c => r * 100 + c)]), n), 'intermediate ranges ' + (1 + n));
    check(sheet, n);
}
check(sheet, 0);
if ($range(3).join() !== '0,1,2') throw Error('plain range');
let visits = [];
function visit(v, i) {
    if (i !== v) throw Error('index');
    visits.push(i);
    if (i === 3) throw Error('stop');
}
for (const n of [-1, .5, NaN, Infinity]) refuses(() => $range(n, visit), 'RangeCount');
refuses(() => $range(8, visit), 'stop');
if (visits.join() !== '0,1,2,3') throw Error('order');
"#;
    let rows = rows.replace("$range(", "counted(");
    let limit = exact_plan::bytecode::MAX_LIST_STEPS;
    let probe = format!(
        r#"
const $rangeLimit={limit},$range={helper}}};
function sheet(p0) {{
    let s0;
    const write=(id,v)=>{{if(id!==0)throw Error('slot');s0=v;}},finite=v=>v,$finite=finite;
    {rows}
    return s0;
}}
{script}"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn seeded_mapped_range_keeps_limits_and_intervening_filters() {
    use crate::expr::{Helper, Helpers};
    let limited = Helpers::default()
        .with(Helper::Range)
        .with(Helper::RangeLimit);
    let mapped = Helpers::default().with_mapped_range();
    let probe = r#"
function check(build) {
    let visits = 0;
    try {
        build($rangeLimit + 1, () => ++visits);
    } catch (e) {
        if (e.message === 'IterationLimit' && visits === 0) return true;
        throw e;
    }
    return false;
}
if (!check($range)) throw Error('lost iteration limit');
if (check((n, f) => [f(0, 0)])) throw Error('accepted a skipped check');
if ($range(3, (v, i) => v + i).join() !== '0,2,4') throw Error('lost map');
"#;
    for helpers in [limited.union(mapped), mapped.union(limited)] {
        let source = helpers
            .definitions(&crate::plan::Plan::new(&Default::default()), false, false)
            .unwrap();
        crate::tests::run_js(&format!("{source}{probe}"));
    }
    let filtered =
        build(&MAPPED_RANGE.replace("range(size).map", "range(size).filter(x => x > 1).map"))
            .unwrap();
    assert!(filtered.contains("$range(p0)"));
    assert!(filtered.contains(".filter("));
    assert!(!filtered.contains("$range(p0,"));
    assert!(filtered.contains(").map("));
}

#[test]
fn find_stops_at_the_first_match_only_for_an_unmetered_comparison() {
    let lower = |expr, dev| lookup(expr, "(hit ?? -1).toString()", dev);
    assert!(lower("rows.find(x => x == 2)", false).contains(".find("));
    let find = "rows.find(x => x > 1 && (x == 2 || x == 3))";
    let js = lower(find, false);
    let at_zero = "rows.filter(x => x > 1 && (x == 2 || x == 3)).at(0)";
    let indexed = lower(at_zero, false);
    crate::tests::run_js(&format!(
        r#"function lookup(s0) {{ return {js}; }}
        function indexed(s0) {{ return {indexed}; }}
        let visited = 0;
        const rows = [1, 2, 3];
        Object.defineProperty(rows, 2, {{ get() {{ visited++; return 3; }} }});
        for (const f of [lookup, indexed]) {{
            if (f(rows) !== 2 || visited || f([3]) !== 3 || f([1]) !== null || f([]) !== null)
                throw Error("first match");
        }}"#
    ));
    assert!(lower(find, true).contains("$each("));
    assert!(lower(at_zero, true).contains("$each("));
    for other in [
        "rows.filter(x => x == 2).at(1)",
        "rows.filter(x => 10 / x > 1).at(0)",
        "(rows.length == 2 ? rows : rows.filter(x => x == 2)).at(0)",
        "rows.find(x => x == 2 || 10 / x > 1)",
        "first(rows.length == 2 ? rows : rows.filter(x => x == 2))",
    ] {
        assert!(lower(other, false).contains(".filter("));
    }
}

#[test]
fn a_discarded_position_read_does_not_widen_row_frames() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, Opcode};

    let mut builder = PlanBuilder::new(0, 0);
    builder.node(0, None, None, 0, &[], &[], None);
    let mut discarded = Asm::new();
    discarded.load_index(0);
    builder.code(discarded);
    let mut raw = builder.finish().unwrap();
    raw.code_mut().resize(64 * 1024, Opcode::Return as u8);
    let plan =
        exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::ALL_MASK }>(&raw.encode())
            .unwrap();
    assert!(plan.is_code_paged());
    assert!(!crate::expr::indexed(&crate::plan::Plan::new(&plan)));
    assert!(!plan.is_code_materialized());
}

#[test]
fn mapped_finds_visit_each_stock_item_at_most_once() {
    let source = r#"type Row = {
  code: string,
  label: string,
}
component App:
  state stock = [Row(code="a",label="one")]
  state orders = [Row(code="a",label="other")]
  derive labels = orders.map(o => match stock.find(r => r.code == o.code) { case some(r) => r.label, case none => "-" })
  derive missing = orders.filter(o => !stock.some(r => r.code == o.code))
  action pair:
    orders = orders.map(o => stock.find(r => r.code == o.code) ?? o).concat(orders)
  view:
    column:
      button("Pair", press=pair)
      text labels.join("")
      text missing.length.toString()
"#;
    let raw = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let lower = |body| crate::expr::expr(&plan, body).unwrap();
    let labels = lower(plan.derives[0].body);
    let missing = lower(plan.derives[1].body);
    let pair = lower(plan.actions[0].body);
    let limit = exact_plan::bytecode::MAX_LIST_STEPS;
    crate::tests::run_js(&format!(
        r#"{helpers}
function lookup(s0,s1) {{return {labels};}}
function absent(s0,s1) {{return {missing};}}
const stock=[["a","A"],["a","B"],["b","C"]], orders=[["b"],["a"],["c"],["b"]];
let reads=0;
for (const row of stock) {{
    const code=row[0];
    Object.defineProperty(row,0,{{get(){{reads++;return code}}}});
}}
if (lookup(stock,[]).length || reads || lookup(stock,[["a"]])[0]!=="A" || reads!==1)
    throw Error("early");
reads=0;
if (lookup(stock,orders).join("")!=="CA-C" || reads!==3) throw Error("lookup "+reads);
reads=0;
if (absent(stock,orders).join("")!=="c" || reads!==3) throw Error("membership "+reads);
if (lookup([["b","D"]],orders)[0]!=="D") throw Error("stale");
function pair(s0,s1) {{let written; const write=(id,value)=>written=value; {pair} }}
// One outer row, one charge per stock item and two rows for concat.
const items=Array({limit}-3).fill(stock[0]);
pair(items,[["a"]]);
items.push(stock[0]);
try {{pair(items,[["a"]]); throw Error("undercharged");}}
catch(e) {{if(e.message!=="IterationLimit")throw e;}}
"#,
        helpers = plan
            .facts
            .expr_helpers
            .get()
            .definitions(&plan, false, false)
            .unwrap()
    ));
}

#[test]
fn projected_index_stops_at_the_first_key() {
    let lower = |list: &str, development, page| {
        let raw = contract::compile(&format!(
            r#"type Row = {{ key: number }}
component App:
  state rows = [Row(key=2)]
  state selected = Row(key=2)
  derive index = ({list}).indexOf(selected.key)
  view:
    text index.toString()
"#
        ))
        .unwrap();
        let mut plan = crate::plan::Plan::new(&raw);
        plan.facts.development = development;
        let mut scope = crate::expr::Scope::default();
        scope.page = page;
        crate::expr::lower(&plan, plan.derives[0].body, &scope).unwrap()
    };
    let keys = "rows.map(row => row.key)";
    let js = lower(keys, false, false);
    crate::tests::run_js(&format!(
        r#"function lookup(s0,s1) {{return {js}}}
        const rows = [[1], [2], [2]];
        let reads = 0;
        const key = {{get 0() {{ reads++; return 2; }}}};
        if (lookup(rows, [3]) !== -1 || lookup([], key) !== -1) throw Error('missing');
        if (lookup([[NaN]], [NaN]) !== -1 || lookup([[-0]], [0]) !== 0) throw Error('equality');
        Object.defineProperty(rows[2], 0, {{get() {{throw Error('past the match')}}}});
        if (lookup(rows, key) !== 1 || reads !== 2) throw Error('first match');"#
    ));
    assert!(lower(keys, true, false).contains("$each("));
    assert!(lower(keys, false, true).contains("$each("));
    for list in [
        "selected.key == 1 ? [2] : rows.map(row => row.key)",
        "rows.map(row => 2 / row.key)",
        "rows.map(row => selected.key)",
    ] {
        assert!(lower(list, false, false).contains(".map("));
    }
}

#[test]
fn find_compares_one_field_and_skips_the_rest_of_the_rows() {
    let raw = contract::compile(
        r#"enum Phase = Open | Closed
component Lookup:
  state rows = [Phase.Closed, Phase.Open]
  state active = false
  derive hit = rows.find(row => row == Phase.Open)
  derive others = rows.filter(row => row != Phase.Open)
  derive chosen = rows.filter(row => row == (active ? Phase.Open : Phase.Closed))
  view:
    text others.length.toString()
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let read = |i: usize| crate::expr::expr(&plan, plan.derives[i].body).unwrap();
    let (hit, others, chosen) = (read(0), read(1), read(2));
    assert!(!hit.contains("equal(") && !others.contains("equal("));
    assert_eq!(chosen.matches("s1").count(), 1, "test the condition once");
    crate::tests::run_js(&format!(
        r#"{equal}
        const closed = ["Closed"], open = ["Open"], s0 = [closed, open, open];
        for (const s1 of [true, false]) {{
            const selected = {chosen};
            if (selected.length !== (s1 ? 2 : 1) || selected[0] !== (s1 ? open : closed))
                throw Error("conditional record");
        }}
        if ({others}.length !== 1) throw Error("other phases");
        Object.defineProperty(s0, 2, {{ get() {{ throw Error("read past match"); }} }});
        if ({hit} !== open) throw Error("first open");"#,
        equal = crate::derive::equality(),
    ));
}

#[test]
fn filter_presence_skips_only_unobservable_tail_rows() {
    let lower = |expr: &str, development| lookup(expr, "hit.toString()", development);
    let mut probe = String::new();
    for (test, hit) in [
        ("isEmpty()", false),
        ("length == 0", false),
        ("length != 0", true),
        ("length > 0", true),
    ] {
        let expr = format!("rows.filter(x => x == 2).{test}");
        let js = lower(&expr, false);
        probe.push_str(&format!("check(s0 => {js}, {hit});\n"));
    }
    crate::tests::run_js(&format!(
        r#"function check(query, hit) {{
            const rows = [1, 2, 2];
            Object.defineProperty(rows, 2, {{get() {{ throw Error("scanned past match") }} }});
            if (query(rows) !== hit || query([1]) !== !hit || query([]) !== !hit)
                throw Error("presence");
        }}
        {probe}"#
    ));
    assert!(lower("rows.filter(x => x == 2).length > 0", true).contains("$each("));
    for expr in [
        "rows.filter(x => 10 / x > 1).isEmpty()",
        "rows.filter(x => x == 2).length == 1",
        "(rows.length == 2 ? rows : rows.filter(x => x == 2)).length > 0",
        "(rows.length == 2 ? 3 : rows.filter(x => x == 2).length) > 0",
    ] {
        assert!(lower(expr, false).contains(".filter("), "{expr}");
    }
}

#[test]
fn counted_filtered_lookups_keep_the_last_predicate_and_the_projection_budget() {
    use crate::{expr, plan::Plan};
    let source = r#"type Row = { id: number, price: number }
component App:
  state rows: Row[] = []
  state result = 0
  action select:
    let items = rows.concat(rows.slice(0, 0))
    let firstPrice = items.filter(x => x.id > 0).map(x => x.price).at(0) ?? -1
    let lastId = match items.filter(x => x.id > 0).at(-1) { case some(x) => x.id, case none => -1 }
    result = firstPrice + lastId
  view:
    button press=select:
      text result.toString()
"#;
    let page = build(source).unwrap();
    assert_eq!(page.matches("$pick($step,").count(), 2);
    let raw = contract::compile(source).unwrap();
    let plan = Plan::new(&raw);
    let mut scope = expr::Scope::default();
    scope.turns = true;
    let js = expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    assert_eq!(js.matches("$pick(").count(), 2, "{js}");
    let helpers = plan
        .facts
        .expr_helpers
        .get()
        .definitions(&plan, false, true)
        .unwrap();
    crate::tests::run_js(&format!(
        r#"{helpers}
function choose(s0) {{
    let result;
    const finite = v => v, write = (_, n) => result = n;
    {js}
    return result;
}}
if (choose([]) !== -2 || choose([[0, 1], [2, 9], [7, 3]]) !== 16) throw Error("order");
const rows = Array(16384).fill([1, 5]);
if (choose(rows) !== 6) throw Error("limit");
rows.push(rows[0]);
try {{ choose(rows); throw Error("missed projection"); }}
catch(e) {{ if (e.message !== "IterationLimit") throw e; }}
"#
    ));
}

fn lookup(expr: &str, text: &str, development: bool) -> String {
    let source = format!(
        "component Lookup:\n  state rows = [4, 2, 2]\n  derive hit = {expr}\n  view:\n    text {text}\n"
    );
    let raw = contract::compile(&source).unwrap();
    let mut plan = crate::plan::Plan::new(&raw);
    plan.facts.development = development;
    crate::expr::expr(&plan, plan.derives[0].body).unwrap()
}

#[test]
fn filtered_count_stops_after_crossing_a_positive_limit() {
    let lower = |expr, dev| lookup(expr, r#"(hit ? "Yes" : "No")"#, dev);
    let test = "rows.filter(x => x == 2).length > 1";
    let js = lower(test, false);
    let repeated = lower(
        "rows.filter(x => rows.filter(y => y == x).length > 1).length > 1",
        false,
    );
    crate::tests::run_js(&format!(
        r#"{}
        function many(s0) {{ return {js}; }}
        function repeated(s0) {{ return {repeated}; }}
        if (!repeated([2,3,2]) || repeated([1,2,3])) throw Error("nested count");
        const rows = [2, 3, 2, 4];
        Object.defineProperty(rows, 3, {{ get() {{ throw Error("late read") }} }});
        if (!many(rows) || many([2, 4]) || many([]) || !many([2, 2]))
            throw Error("filtered count");"#,
        crate::expr::Helper::Equal.source()
    ));
    assert!(lower(test, true).contains("$each("));
    for other in [
        "rows.filter(x => 10 / x > 1).length > 1",
        "(rows.length == 2 ? rows : rows.filter(x => x == 2)).length > 1",
        "(rows.length == 2 ? 0 : rows.filter(x => x == 2).length) > 1",
        "rows.filter(x => x == 2).length > rows.length",
        "rows.filter(x => x == 2).length == 1",
    ] {
        assert!(lower(other, false).contains(".filter("));
    }
}

#[test]
fn a_filtered_count_in_an_action_declares_the_values_it_keeps() {
    // The build refuses a script that reads an undeclared name.
    let html = crate::expr_tests::build(
        r#"component App:
  state rows = [4, 2, 2]
  state base = 2
  state many = false
  state marks = [0]
  derive target = base == 3 ? 4 : base
  action check:
    many = rows.filter(x => x == target).length > 1
    marks = rows.map(x => x == target ? 1 : 0)
  view:
    column:
      button "Check" press=check
      text `${many} ${marks.length} ${target}`
"#,
    )
    .unwrap();
    assert!(html.contains("(($hits,$d0)=>"), "{html}");
    assert!(html.contains("(($d0)=>"), "{html}");
}
