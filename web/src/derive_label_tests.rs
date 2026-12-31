use super::*;

#[test]
fn a_forwarded_label_ignores_unread_row_fields() {
    let compiled = contract::compile(
        r#"type Row = { id: number, title: string, count: number }
component App:
  state rows = [Row(id=1, title="one", count=0)]
  view:
    column:
      for row, i in rows key=row.id:
        Caption(title=i == 0 ? row.title : "-")
component Caption(title: string):
  view:
    text (title == "" ? "Untitled" : title)
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let (id, mut scope) = plan
        .view_nodes()
        .find_map(|(_, node)| {
            node.bindings
                .iter()
                .find(|&id| {
                    let b = plan.binding(id);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_kernel_style::PropId::Text as u16
                })
                .map(|id| (id, Scope::at_arm(&plan, node.arm)))
        })
        .unwrap();
    scope.flat = true;
    scope.turns = true;
    let code = plan.binding(id).expr;
    let text = crate::expr::lower(&plan, code, &scope).unwrap();
    let mut census = crate::census::Census::default();
    let read = crate::bindings::value(
        &plan,
        code,
        &scope,
        id,
        format!("(++calls,{text})"),
        &mut census,
    )
    .unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}{}{}
let calls=0;
function caption(title,count,i) {{
    const k='same',items=[[1,title,count],i];
    return {read};
}}
const values=[caption('A',0,0),caption('A',1,0),caption('B',1,0),caption('B',1,1),caption('',1,0)];
if (values.join() !== 'A,A,B,-,Untitled' || calls !== 4) throw Error([values,calls]);
"#,
        prelude(&plan),
        runtime(false, false, false),
        crate::tests::form(crate::bindings::RUNTIME, &["shaped"]),
        census.view_functions.take(),
    ));
}

#[test]
fn joined_rows_share_field_readers_without_sharing_values() {
    let compiled = contract::compile(
        r#"type Card = { title: string, detail: string }
component App:
  state cards = [Card(title="One", detail="A")]
  view:
    column:
      for a in cards key=a.title:
        let first = a.title
        text first
      for b in cards key=b.detail:
        let second = b.title
        let other = b.detail
        text (second + other)
"#,
    )
    .unwrap();
    for (dev, hooks, joined) in [
        (true, false, true),
        (false, true, true),
        (false, false, false),
        (false, false, true),
    ] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = dev;
        plan.facts.test_hooks = hooks;
        plan.facts.derive_cache.set(true);
        plan.facts.joined.set(joined).unwrap();
        let [first, second, other] = [0, 1, 2].map(|id| {
            let scope = Scope::at_arm(&plan, plan.derives[id].owner);
            call(&plan, id as u32, &scope).unwrap()
        });
        if dev || hooks || !joined {
            assert_ne!(first, second);
            continue;
        }
        assert_eq!(first, second);
        assert_ne!(first, other);
        crate::tests::run_js(&format!(
            r#"{}
const k = 'row', items = [['One','A']];
if ({first} !== 'One') throw Error('first row');
items[0] = ['Two','B'];
if ({second} !== 'Two' || {other} !== 'B') throw Error('replacement row');
"#,
            prelude(&plan)
        ));
    }
}

#[test]
fn joined_rows_check_the_selected_number_and_cache_only_the_sources() {
    let compiled = contract::compile(
        r#"type Details = { code: string, score: number, enabled: bool }
type Row = { title: string, details: Details }
component App:
  state factor = 1
  action scale:
    factor = factor + 1
  view:
    column:
      button "Scale" press=scale
      for row in ["A", "B"] key=row:
        Card(row=Row(title="Label " + row, details=Details(code=row, score=1 / factor, enabled=row == "A")))
component Card(row: Row):
  view:
    column:
      let title = row.title
      let score = row.details.score
      let first = row.details.code == "A"
      let named = row.title != "Label B"
      let pick = first ? some(row.details) : none
      let selected = pick != none
      let full = row.details.score >= 1
      let partial = score < 1
      text (first && named ? title : row.details.code)
      let prefix = row.details.enabled ? "Main" : "More"
      let rank = row.details.code != "B" ? 1 : 2
      text (prefix + rank.toString() + score.toString())
      text (selected && full && !partial ? title : "-")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    for id in 1..=10 {
        define(&plan, id).unwrap();
    }
    let script = format!(
        r#"{}{}
let s0 = 1;
function check(row) {{
    const items = [row];
    if (d1("key", items) !== "Label " + row || d2("key", items) !== 1/s0)
        throw Error("stale projection");
    if (d3("key", items) !== (row === "A") || d4("key", items) !== (row !== "B"))
        throw Error("stale comparison");
    if (d6("key", items) !== (row === "A")) throw Error("stale presence");
    if (d7("key", items) !== (1/s0 >= 1) || d8("key", items) !== (1/s0 < 1))
        throw Error("stale selection");
    if (d9("key", items) !== (row === "A" ? "Main" : "More") || d10("key", items) !== (row === "B" ? 2 : 1))
        throw Error("stale choice");
}}
check("A");
s0 = 2;
check("B");
if (deriveCache.size !== 2) throw Error("cached each field");
s0 = 0;
if (d1("key", ["A"]) !== "Label A" || !d3("key", ["A"])) throw Error("unread field");
for (const read of [d2, d8]) {{
    let failure;
    try {{ read("key", ["A"]); }} catch (e) {{ failure = e; }}
    if (!failure?.message.includes("NonFiniteValue")) throw Error("missing numeric check");
}}
s0 = 4;
check("A");
"#,
        prelude(&plan),
        runtime(false, false, false)
    );
    crate::tests::run_js(&script);
}

#[test]
fn a_nested_row_reads_its_negated_flag_once() {
    let compiled = contract::compile(
        r#"component App:
  view:
    column:
      for flag in [true, false] key=flag:
        let enabled = flag
        for n in [1, 2] key=n:
          let muted = !enabled
          text (muted ? "off" : "on")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.derive_cache.set(true);
    plan.facts.joined.set(true).unwrap();
    let read = call(&plan, 1, &Scope::at_arm(&plan, plan.derives[1].owner)).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
const source = d0;
let reads = 0;
d0 = (...args) => {{ reads++; return source(...args) }};
function check(n, flag) {{
    const k = "row", items = [n, flag];
    if ({read} !== !flag) throw Error("stale flag");
}}
check(1, true);
check(2, true);
check(2, false);
if (reads !== 3) throw Error("source reads " + reads);
if (deriveCache.size) throw Error("cached a direct flag");
"#,
        prelude(&plan),
        runtime(false, false, false)
    ));
}

#[test]
fn row_fields_share_by_position_even_across_branches() {
    let compiled = contract::compile(
        r#"type Card = { label: string, active: bool }
component App:
  state cards = [Card(label="A",active=true)]
  view:
    column:
      for card in cards key=card.label:
        let name = card.label
        text name
        if card.active:
          let same = card.label
          text same
        for nested in cards key=nested.label:
          let outer = card.label
          let inner = nested.label
          text (outer + inner)
          if nested.active:
            let outerAgain = card.label
            text outerAgain
"#,
    )
    .unwrap();
    for (indexed, dev, hooks) in [
        (true, false, false),
        (false, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = dev;
        plan.facts.test_hooks = hooks;
        plan.facts.joined.set(true).unwrap();
        plan.facts.indexed.set(indexed).unwrap();
        plan.facts.flat_view.set(true);
        let [name, same, outer, inner, again] = [0, 1, 2, 3, 4].map(|id| {
            let scope = Scope::at_arm(&plan, plan.derives[id].owner);
            call(&plan, id as u32, &scope).unwrap()
        });
        let share = !dev && !hooks;
        assert_eq!(name == same, share);
        assert_eq!(name == inner, share);
        assert_eq!(outer == again, share);
        assert_ne!(same, outer);
        let scope = Scope::at_arm(&plan, plan.derives[4].owner);
        let parent = scope.frame_region(2).unwrap();
        let branch = scope.frame_region(0).unwrap();
        assert_eq!(
            plan.facts.outer_item_reads.borrow()[&(parent, branch)],
            BTreeSet::from([Some(0)])
        );
    }
}

#[test]
fn row_labels_use_their_local_slots_without_storing_the_result() {
    let compiled = contract::compile(
        r#"type Info = { text: string }
component App:
  view:
    column:
      for n in [1, 2] key=n:
        Card()
component Card:
  state selected = 0
  state pending = 1
  derive label = selected==0 || pending==0 ? "Open" : "Closed"
  derive open = label == "Open"
  derive info = Info(text=selected==0 ? "Open" : "Closed")
  derive closed = info.text != "Open"
  view:
    text label
    text (open && !closed ? "Selected" : "Other")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    define(&plan, 1).unwrap();
    define(&plan, 3).unwrap();
    crate::tests::run_js(&format!(
        r#"{}{}
const values={{a:[0,1],b:[1,1]}},seen=[];
function routeLocal(i,k){{seen.push(k+i);return {{value:values[k][i]}};}}
if(d0("a")!=="Open"||d0("b")!=="Closed")throw Error("wrong row");
values.b[1]=0;
if(d0("b")!=="Open")throw Error("stale label");
if(seen.join()!=="a0,a1,b0,b1,b0,b1")throw Error("lost local");
if(deriveCache.size)throw Error("cached label");
seen.length=0;
if(!d1("a")||d3("a")||!d1("b")||!d3("b"))throw Error("wrong comparison");
values.b[0]=0;
if(d3("b"))throw Error("stale field");
if(seen.join()!=="a0,a1,a0,b0,b1,b0,b0")throw Error("extra reads: "+seen);
if(deriveCache.size!==2)throw Error("only records need entries");"#,
        runtime(false, false, false),
        prelude(&plan),
    ));
}
