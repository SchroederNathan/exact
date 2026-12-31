use super::*;

#[test]
fn identical_rows_share_the_reader_and_keep_distinct_keys() {
    let compiled = contract::compile(
        r#"component App:
  state label = "Quantity"
  view:
    column:
      text "Available"
      text "Available"
      text label
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.release_single_session = true;
    plan.facts.flat_view.set(true);
    plan.facts.binding_graph.set(true);
    assert!(!cache_runtime(&plan, false, false, false, false).contains("??id"));
    let mut census = Default::default();
    let view = crate::resource::children(&plan, None, None, &mut census).unwrap();
    let functions = census.view_functions.take();
    assert_eq!(functions.matches("Available").count(), 1, "{functions}");
    for scoped in [false, true] {
        let runtime = cache_runtime(&plan, scoped, false, false, scoped);
        let scopes = if scoped {
            scope_runtime(&plan, "", None)
        } else {
            String::new()
        };
        crate::tests::run_js(&format!(
            r#"import assert from 'node:assert/strict';
{EQUALITY}{scopes}{runtime}{functions}
const s0='Quantity',rows=k=>{view};
const [a,b]=rows(':a')[0].children;
assert.deepEqual([a.key,b.key,rows(':b')[0].children[0].key],['n1:a','n2:a','n1:b']);
assert.strictEqual(a,rows(':a')[0].children[0]);
"#
        ));
    }
}

#[test]
fn a_derived_record_can_keep_its_rows_while_the_caption_changes() {
    let compiled = contract::compile(
        r#"type Report = { rows: string[], label: string }
source read() -> Report:
  url "https://example.org/report"
component App:
  state name = "April"
  resource report = read() as shape Report
  derive display = report with { label: name + " report" }
  action rename:
    name = "May"
  view:
    column:
      button "Rename" press=rename
      text display.label
      for item in display.rows key=item:
        text item
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope::default();
    let rows = vec![plan.regions[0].subject];
    let (both, _) = codes(&plan, None, None);
    let view = inputs(&plan, both, &scope).unwrap();
    assert_eq!(view, ["d0('')"]);
    assert_eq!(
        inputs(&plan, rows.clone(), &scope).unwrap(),
        ["d0('')?.[0]"]
    );
    let members = version_inputs(&plan, rows, &scope, Version::Membership(&view), false).unwrap();
    assert_eq!(members.values, view);
}

#[test]
fn checking_for_none_needs_no_structural_comparison() {
    let compiled = contract::compile(
        r#"type Pick = { name: string }
component App:
  state first: Pick? = none
  state second: Pick? = none
  derive empty = first == none
  derive present = second != none
  derive same = first == second
  action choose:
    first = some(Pick(name="One"))
    second = some(Pick(name="Two"))
  view:
    button `${empty} ${present} ${same}` press=choose
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let read = |i: usize| crate::expr::expr(&plan, plan.derives[i].body).unwrap();
    assert_eq!(read(0), "(s0===null)");
    assert_eq!(read(1), "(s1!==null)");
    assert!(read(2).contains("equal("));
    let keys =
        |i: usize| crate::derive::inputs(&plan, plan.derives[i].body, &Scope::default()).unwrap();
    assert_eq!(keys(0), ["s0===null"]);
    assert_eq!(keys(1), ["s1===null"]);
    assert_eq!(keys(2), ["s0", "s1"]);
    let scope = Scope::default();
    let view = |ids: &[usize]| {
        let reads = ids.iter().map(|&i| plan.derives[i].body).collect();
        inputs(&plan, reads, &scope).unwrap()
    };
    assert_eq!(view(&[0, 1]), ["s0===null", "s1===null"]);
    let both = view(&[0, 2, 1]);
    assert_eq!(both, ["s0", "s1"]);
    let guard = vec![plan.derives[0].body];
    let covered = version_inputs(&plan, guard, &scope, Version::Membership(&both), false).unwrap();
    assert_eq!(covered.values, ["s0"]);
    plan.facts.derive_cache.set(true);
    for id in 0..3 {
        crate::derive::call(&plan, id, &scope).unwrap();
        assert_eq!(
            plan.facts.derive_functions.borrow()[&id]
                .render_raw(id)
                .contains("derived("),
            id == 2
        );
    }
}

#[test]
fn adding_a_track_to_a_selection_keeps_the_other_rows() {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(
        r#"type Track = { id: number }
component App:
  state picked = range(31)
  action add(id: number):
    picked = picked.concat([id])
  view:
    column:
      for track in [Track(id=32), Track(id=1), Track(id=31)] key=track.id:
        let missing = !picked.includes(track.id)
        button press=add(track.id) aria-pressed=!missing:
          text (missing ? "Add" : "Added")
      text `Total ${picked.length}`
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const tracks = buttons(root);
const before = tracks.map(n => n._row);
assert.ok(before.every(Boolean));
tracks[2].onclick(ev());
assert.deepEqual(walk(root), ['Add', 'Added', 'Added', 'Total 32']);
assert.deepEqual(tracks.map((n,i) => n._row === before[i]), [true,true,false]);
const atLimit = tracks.map(n => n._row);
tracks[0].onclick(ev());
assert.deepEqual(walk(root), ['Added', 'Added', 'Added', 'Total 33']);
assert.ok(tracks.every((n,i) => n._row !== atLimit[i]));
"#,
    );
}

#[test]
fn membership_reads_a_local_or_derived_selection_once() {
    let compiled = contract::compile(
        r#"component App:
  state size = 2
  derive selected = range(size)
  action more:
    size = size + 1
  view:
    column:
      button "More" press=more
      for n in [1, 2] key=n:
        Queue(start=n, selected=selected)

component Queue(start: number, selected: number[]):
  state picked = [start]
  action add(id: number):
    picked = picked.concat([id])
  view:
    column:
      for track in [1, 2, 3] key=track:
        let local = picked.includes(track)
        let shared = selected.includes(track)
        button press=add(track):
          text `${local} ${shared}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let arm = plan.regions[1].arms.iter().next().unwrap();
    let mut scope = Scope::at_arm(&plan, arm);
    scope.flat = true;
    scope.instances = true;
    let (codes, _) = codes(&plan, None, Some(arm));
    let deps = inputs(&plan, codes, &scope).unwrap();
    assert_eq!(deps.len(), 2, "{deps:?}");
    let inputs = deps.join(",");
    crate::tests::run_js(&format!(
        r#"import assert from 'node:assert/strict';
let local = 0, shared = 0;
const k = '', v1 = 2;
const routeLocal = () => (local++, {{value:[1]}});
const d0 = () => (shared++, [2]);
assert.deepEqual([{inputs}].sort(), [false, true]);
assert.deepEqual([local, shared], [1, 1]);
"#
    ));
}

#[test]
fn labels_of_one_nested_record_share_their_row() {
    let page = crate::expr_tests::build(
        r#"type Settings = { mode: string, stamp: number }
type Panel = { settings: Settings, caption: string }
component App:
  state panel = Panel(settings=Settings(mode="list", stamp=1), caption="One")
  action rename:
    panel = panel with { caption: panel.caption + "!" }
  view:
    column:
      button "Rename" press=rename
      text panel.caption
      column:
        for n in range(48) key=n:
          row:
            text `Mode ${panel.settings.mode} ${n}`
            text `Stamp ${panel.settings.stamp} ${n}`
"#,
    )
    .unwrap();
    // One entry for each row reads the nested record. Its labels need no entries of their own.
    assert_eq!(page.matches("k,[s0?.[0],v]").count(), 1);
    assert!(!page.contains("k,[s0,v]"));
}

#[test]
fn a_list_can_compare_the_fields_it_reads_from_a_checked_record() {
    let compiled = contract::compile(
        r#"type Report = { title: string, rows: number[], stamp: number, promo: bool }
component App:
  state stamp = 0
  derive report = Report(title="Sale", rows=[1, 2], stamp=stamp + 1, promo=false)
  derive title = report.title
  derive products = report.rows
  derive all = report
  derive newest = report.stamp
  action tick:
    stamp = stamp + 1
  view:
    column:
      for n in products key=n:
        button title press=tick
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let read = |ids: &[usize]| {
        let codes = ids.iter().map(|&i| plan.derives[i].body).collect();
        inputs(&plan, codes, &Scope::default()).unwrap()
    };
    assert_eq!(read(&[1]), ["d0('')?.[0]"]);
    assert_eq!(read(&[1, 2, 1]), ["(v=>[v?.[0],v?.[1]])(d0(''))"]);
    assert_eq!(read(&[4, 2, 1]), ["(v=>[v?.[0],v?.[1],v?.[2]])(d0(''))"]);
    assert_eq!(read(&[1, 2, 3]), ["d0('')"]);
    assert_eq!(read(&[3, 2, 1]), ["d0('')"]);
    for kind in [Version::Text, Version::Visit { text: false }] {
        let codes = vec![plan.derives[1].body, plan.derives[2].body];
        let inputs = version_inputs(&plan, codes, &Scope::default(), kind, false).unwrap();
        assert_eq!(inputs.values, ["d0('')"]);
    }
}

#[test]
fn a_checked_record_can_change_without_changing_a_label() {
    let compiled = contract::compile(
        r#"type Product = { status: string, revision: number, extra: bool }
type Screen = { pointer: string }
component App:
  resource screen = exactViewport() as shape Screen
  state n = 0
  derive product = Product(status=screen.pointer, revision=n+1, extra=true)
  derive touch = product.status == "coarse"
  derive mouse = product.status != "coarse"
  derive fine = product.status == "fine"
  derive revision = product.revision
  derive status = product.status
  derive all = product
  action update:
    n = n+1
  view:
    column:
      button "Update" press=update
      text `${touch} ${mouse} ${fine} ${revision}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope::default();
    let read = |ids: &[usize], kind| {
        let codes = ids.iter().map(|&i| plan.derives[i].body).collect();
        let inputs = version_inputs(&plan, codes, &scope, kind, false).unwrap();
        inputs.values
    };
    for kind in [Version::Full, Version::Text] {
        assert_eq!(read(&[1, 2], kind), [r#"d0('')?.[0]==="coarse""#]);
        for ids in [[1, 4], [4, 1], [1, 6], [6, 1]] {
            assert_eq!(read(&ids, kind), ["d0('')"]);
        }
    }
    for ids in [[1, 3], [3, 1], [1, 5], [5, 1]] {
        assert_eq!(read(&ids, Version::Full), ["d0('')?.[0]"]);
    }
    assert_eq!(read(&[4, 5], Version::Full), ["d0('')"]);
    assert_eq!(read(&[1], Version::Visit { text: false }), ["d0('')?.[0]"]);
    assert_eq!(read(&[1], Version::Visit { text: true }), ["d0('')"]);
    assert_eq!(read(&[1], Version::Resource), ["d0('')", "d0('')?.[0]"]);
}

#[test]
fn a_nested_read_keeps_the_common_path_of_every_use() {
    let raw = contract::compile(
        r#"type Palette = { label: string, colors: string[] }
type Panel = { count: number, palette: Palette }
component App:
  state panel = Panel(count=1, palette=Palette(label="Cool", colors=["Blue"]))
  derive next = Panel(count=panel.count + 1, palette=panel.palette)
  action clear:
    panel = Panel(count=2, palette=Palette(label="Warm", colors=[]))
  view:
    column:
      text `${panel.count} ${next.count}`
      button "Clear" press=clear
      column:
        text panel.palette.label
        text next.palette.label
        column:
          text panel.palette.colors.join(",")
          text next.palette.colors.join(",")
          for color in panel.palette.colors key=color:
            text color
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    let scope = Scope::default();
    let deps = |parent| inputs(&plan, codes(&plan, parent, None).0, &scope).unwrap();
    let list = plan.regions[0].parent.unwrap();
    assert_eq!(deps(Some(list)), ["d0('')?.[1]?.[1]", "s0?.[1]?.[1]"]);
    let view = deps(plan.node(list).parent);
    assert_eq!(view, ["d0('')?.[1]", "s0?.[1]"]);
    assert_eq!(deps(None), ["d0('')", "s0"]);
    let members = version_inputs(
        &plan,
        vec![plan.regions[0].subject],
        &scope,
        Version::Membership(&view),
        false,
    )
    .unwrap();
    assert_eq!(members.values, ["s0?.[1]"]);
}

#[test]
fn position_selection_follows_the_index_after_a_move() {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(
        r#"component App:
  state tracks = ["A", "B", "C"]
  state picked = 0
  state enabled = true
  action toggle():
    enabled = !enabled
  action play(i: number):
    picked = i
  action move():
    tracks = ["C", "A", "B"]
  view:
    column:
      button "Move" press=move
      button "Toggle" press=toggle
      for track, i in tracks key=track:
        let active = enabled && picked == i
        let idle = enabled ? i != picked : true
        button press=play(i) aria-pressed=active:
          text (idle ? track : `Playing ${track}`)
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const [move,toggle,a,b,c] = buttons(root);
const before = c._row;
b.onclick(ev());
assert.deepEqual(walk(root), ['Move','Toggle','A','Playing B','C']);
assert.ok(before && c._row === before);
toggle.onclick(ev());
assert.deepEqual(walk(root), ['Move','Toggle','A','B','C']);
assert.equal(b.getAttribute('aria-pressed'), 'false');
toggle.onclick(ev());
assert.deepEqual(walk(root), ['Move','Toggle','A','Playing B','C']);
move.onclick(ev());
assert.deepEqual(walk(root), ['Move','Toggle','C','Playing A','B']);
c.onclick(ev());
assert.deepEqual(walk(root), ['Move','Toggle','Playing C','A','B']);
"#,
    );
}

#[test]
fn a_local_edit_keeps_unrelated_groups_and_siblings() {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(
        r#"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Catalog" press=toggle
      if open:
        for section in range(48) key=section:
          column:
            for number in [0, 1] key=number:
              Item(start=number)

component Item(start: number):
  state count = start
  action add:
    count = count + 1
  view:
    button press=add:
      text `Count ${count}`
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const [catalog,first,second,third] = buttons(root);
const group = third.parentElement;
const before = [second._row,group._row];
assert.ok(before.every(Boolean));
first.onclick(ev());
assert.deepEqual(walk(root).slice(0,4), ['Catalog','Count 1','Count 1','Count 0']);
assert.strictEqual(second._row,before[0]);
assert.strictEqual(group._row,before[1]);
third.onclick(ev());
first.onclick(ev());
assert.deepEqual(walk(root).slice(0,4), ['Catalog','Count 2','Count 1','Count 1']);
catalog.onclick(ev());
assert.deepEqual(walk(root), ['Catalog']);
catalog.onclick(ev());
assert.deepEqual(walk(root).slice(0,4), ['Catalog','Count 0','Count 1','Count 0']);
"#,
    );
}

#[test]
fn a_row_can_only_skip_the_last_edit_on_a_different_path() {
    let runtime = crate::tests::form(RUNTIME, &["shaped", "row-edits"]);
    crate::tests::run_js(&format!(
        r#"{EQUALITY}{runtime}
const routeDepth=[2], parent='[[0,"a:0"]]', row='[[0,"a:0"],[1,"b:0"]]',
      sibling='[[0,"a:0"],[1,"b:1"]]', child='[[0,"a:0"],[1,"b:0"],[2,"c:0"]]';
const first=new RowEdit(0,0,child), second=new RowEdit(first,0,row);
const same=(key,current,previous)=>shapeSameInputs([current],[previous],key);
if(!same(sibling,first,0)||!same(sibling,second,first))throw Error('lost sibling');
for(const key of ['', '[]', parent, row, child])
    if(same(key,first,0))throw Error('missed edit at '+key);
if(same(sibling,second,0))throw Error('missed two edits');
const retry=new RowEdit(0,0,sibling);
if(same(row,retry,first))throw Error('reused a refused version');
"#
    ));
    // The hint of a long list names the edit that one row could not skip.
    let runtime = crate::tests::form(RUNTIME, &["shaped", "row-edits", "cuts"]);
    crate::tests::run_js(&format!(
        r#"{EQUALITY}{runtime}
const routeDepth=[1], row='[[0,"a"]]', other='[[0,"b"]]', first=new RowEdit(0,0,row);
const inputs=edit=>Array(64).fill(0).with(20,edit);
if(shapeSameInputs(inputs(first),inputs(0),row)||$cuts[0]!==20)throw Error('no hint');
if(!shapeSameInputs(inputs(first),inputs(0),other))throw Error('the hint hid an unrelated edit');
"#
    ));
}

#[test]
fn repeated_readers_recheck_the_field_that_changed() {
    let (_temp, mut request) = crate::regressions_tests::fixture(
        r#"type Screen = { width: number }
type Reading = { id: number, name: string, height: number }
source latest() -> Reading[]:
  url "https://numbers.example/rows"
component App:
  resource screen = exactViewport() as shape Screen
  resource readings = latest() as shape Reading[]
  action update:
    refresh readings
  view:
    column:
      text `${screen.width}`
      button "Refresh" press=update
      text match readings.at(readings.length - 1) { case some(r) => `${r.height}`, case none => "Loading" }
      for i in range(222) key=i:
        column:
          for j in [i] key=j:
            text match readings.at(j) { case some(r) => `${r.name} ${r.height}`, case none => "Waiting" }
"#,
    );
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    let (_, after_equality) = html.split_once("&&shapeSameInputs(a,b));").unwrap();
    let (runtime, _) = after_equality.split_once("const bindingCache=").unwrap();
    let check = r#"
let reads=0;
const cacheEqual=(a,b)=>{reads++;return Object.is(a,b)||Array.isArray(a)&&Array.isArray(b)&&shapeSameInputs(a,b)};
const a=Array.from({length:256},(_,i)=>[i]),b=a.slice();
b[255]=[-0];
for(let i=0;i<20;i++){
  if(cacheEqual([a],[b])||cacheEqual([b],[a]))throw Error('changed');
}
if(reads>=512)throw Error('prefix');
const first=Array(257).fill(0);
if(cacheEqual(first,first.with(0,-0)))throw Error('first field');
const shorter=Array(64).fill(0);
if(cacheEqual(shorter,shorter.with(1,1)))throw Error('collision');
b[255]=[255];
if(!cacheEqual(a,b))throw Error('stale');
b[255]=[-0];
if(cacheEqual(a,b)||!cacheEqual(b,b.slice()))throw Error('different pair');
b[255]=[255];
b[0]=[NaN];
if(cacheEqual(a,b))throw Error('earlier change');
const deep=n=>n?[...Array(63).fill(0),deep(n-1)]:[1];
const x=deep(12),y=deep(12);
if(cacheEqual(shorter,shorter.with(63,1)))throw Error('tail');
reads=0;
if(!cacheEqual(x,y)||reads>2000)throw Error('nested');
"#;
    crate::tests::run_js(&format!("{runtime}{check}"));
}

#[test]
fn a_row_compares_only_the_positions_it_reads() {
    let compiled = contract::compile(
        r#"component App:
  state prices = [1, 2]
  derive head = first(prices) ?? 0
  derive same = prices.at(0) ?? 0
  derive second = prices.at(1) ?? 0
  derive last = prices.at(-1) ?? 0
  derive count = prices.length
  derive dynamic = prices.at(prices.length) ?? 0
  derive nested = first([1].map(i => prices)) ?? []
  derive sliced = first(prices.slice(1, 2)) ?? 0
  derive picked = [1].map(i => prices.at(1) ?? 0)
  derive many = prices.length > 1
  action add:
    prices = prices.concat([3])
  view:
    button `${prices.length}` press=add
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope::default();
    let codes = |ids: &[usize]| {
        ids.iter()
            .map(|&i| plan.derives[i].body)
            .collect::<Vec<_>>()
    };
    let read = |ids: &[usize]| {
        let view = inputs(&plan, codes(ids), &scope).unwrap();
        // The first expression guards the rows while the view is covered.
        let guard = codes(&ids[..1]);
        let members =
            version_inputs(&plan, guard, &scope, Version::Membership(&view), false).unwrap();
        assert!(members.values.iter().all(|input| view.contains(input)));
        view
    };
    assert_eq!(read(&[0, 1]), ["s0?.[0]"]);
    assert_eq!(read(&[2]), ["s0?.[1]"]);
    assert_eq!(read(&[3]), ["s0?.at(-1)"]);
    assert_eq!(read(&[0, 4]), ["s0?.[0]", "s0?.length"]);
    assert_eq!(read(&[9, 0]), ["s0?.[0]", "s0?.length>1"]);
    for whole in [5, 6, 7, 8] {
        assert_eq!(read(&[whole]), ["s0"], "derive {whole}");
        assert_eq!(read(&[0, whole]), ["s0"], "derive {whole}");
    }
}

#[test]
fn appending_a_price_keeps_the_rows_that_read_the_first() {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(
        r#"component App:
  state prices = [2, 3]
  action add:
    prices = prices.concat([prices.length])
  action raise:
    prices = [5].concat(prices.slice(1))
  action clear:
    prices = []
  view:
    column:
      button "Add" press=add
      button "Raise" press=raise
      button "Clear" press=clear
      text `${prices.length}`
      for i in [1, 2] key=i:
        button press=add:
          text `${i * (first(prices) ?? 7)}`
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const [add, raise, clear, ...rows] = buttons(root);
const shown = () => walk(root).slice(3);
let kept = rows.map(n => n._row);
assert.ok(kept.every(Boolean));
const same = () => rows.map((n, i) => n._row === kept[i]);
add.onclick(ev());
assert.deepEqual([shown(), same()], [['3', '2', '4'], [true, true]]);
raise.onclick(ev());
assert.deepEqual([shown(), same()], [['3', '5', '10'], [false, false]]);
clear.onclick(ev());
assert.deepEqual(shown(), ['0', '7', '14']);
kept = rows.map(n => n._row);
add.onclick(ev());
assert.deepEqual([shown(), same()], [['1', '0', '0'], [false, false]]);
"#,
    );
}

#[test]
fn a_nested_local_edit_keeps_other_rows() {
    use crate::component_factories::component_dom;

    let page = crate::expr_tests::build(
        r#"component App:
  state count = 2
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      for n in range(count) key=n:
        column:
          Product(number=n)

component Product(number: number):
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button "Units" press=toggle
      if open:
        Quantity(start=number)

component Quantity(start: number):
  state units = start
  action add:
    units = units + 1
  view:
    button press=add:
      text units.toString()
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const [more, first, second] = buttons(root);
const other = first.parentElement.parentElement;
const before = other._row;
assert.ok(before);
const kept = first._row;
second.onclick(ev());
assert.deepEqual(walk(root), ['More', 'Units', 'Units', '1']);
buttons(root)[3].onclick(ev());
assert.deepEqual(walk(root), ['More', 'Units', 'Units', '2']);
assert.equal(other._row, before);
second.onclick(ev());
assert.deepEqual(walk(root), ['More', 'Units', 'Units']);
second.onclick(ev());
assert.deepEqual(walk(root), ['More', 'Units', 'Units', '1']);
more.onclick(ev());
assert.deepEqual(walk(root), ['More', 'Units', 'Units', '1', 'Units']);
assert.equal(first._row, kept);
"#,
    );
}

/// Runs a catalog whose products keep state of their own. `rows()` returns how many row
/// descriptions the page made since the last call.
fn product_catalog(size: usize, edit: impl Fn(String) -> String, checks: &str) -> String {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(&format!(
        r#"component App:
  state descending = false
  state limit = {size}
  action flip:
    descending = !descending
  action resize:
    limit = limit == {size} ? {size} - 1 : {size}
  view:
    column:
      button "Flip" press=flip
      button "Resize" press=resize
      for i in range(limit) key=descending ? limit - 1 - i : i:
        column:
          Product(number=descending ? limit - 1 - i : i)

component Product(number: number):
  state over = false
  state open = false
  action enter(value: bool):
    over = value
  action toggle:
    open = !open
  view:
    column:
      button press=toggle hover=enter:
        text `Item ${{number}} ${{over ? "here" : "away"}}`
      if open:
        Quantity(start=number)

component Quantity(start: number):
  state units = start
  state share = 1
  action add:
    units = units + 1
  action split:
    units = units + 1
    share = 1 / (start - start)
  view:
    column:
      button press=add:
        text `Units ${{units}}`
      button "Split" press=split
      text `Share ${{share}}`
"#
    ))
    .unwrap();
    let script = component_dom::extract_scripts(&page);
    let miss = "bindingCache.set(identity,{inputs";
    assert_eq!(script.matches(miss).count(), 1);
    let counted = script.replace(
        miss,
        "if(String(id).startsWith('n'))globalThis.made=(globalThis.made||0)+1;bindingCache.set(identity,{inputs",
    );
    let setup = r#"
const assert = require('node:assert/strict');
const [flip, resize] = buttons(root);
const list = flip.parentElement;
const rows = () => { const n = globalThis.made || 0; globalThis.made = 0; return n; };
const item = n => buttons(list).find(b => walk(b)[0]?.startsWith(`Item ${n} `));
const part = (n, name) => buttons(item(n).parentElement).find(b => walk(b)[0]?.startsWith(name));
let at = 0;
const hover = (n, on) => { item(n).emit(on ? 'pointerenter' : 'pointerleave'); frame(at += 16); };
const press = n => n.onclick ? n.onclick(ev()) : n.emit('click');
"#;
    component_dom::run(&edit(counted), &format!("{setup}{checks}"))
}

#[test]
fn an_edit_in_one_product_makes_only_its_rows() {
    let work = |size| {
        product_catalog(
            size,
            |script| script,
            r#"
const work = {}, count = (name, act) => { rows(); act(); work[name] = rows(); };
count('hover', () => { for (let i = 0; i < 6; i++) { hover(i % 2, true); hover(i % 2, false); } });
count('open', () => press(item(1)));
count('add', () => press(part(1, 'Units')));
assert.equal(walk(part(1, 'Units'))[0], 'Units 2');
count('close', () => press(item(1)));
press(item(1));
assert.equal(walk(part(1, 'Units'))[0], 'Units 1');
console.log(JSON.stringify(work));
"#,
        )
    };
    let small = work(48);
    assert_eq!(small, work(192), "a larger catalog makes more rows");
    assert!(small.contains("\"hover\":"), "{small}");
}

/// The page with its row checks must show what the page shows when each edit rechecks all rows.
#[test]
fn products_match_a_full_check_after_moves_refusals_and_reopening() {
    let checks = r#"
let seed = 7;
const pick = n => (seed = (seed * 48271) % 2147483647) % n;
const seen = [];
for (let step = 0; step < 400; step++) {
  const n = pick(4), act = pick(9);
  if (act === 0) press(flip);
  else if (act === 1) press(resize);
  else if (act < 4) hover(n, pick(2) === 1);
  else if (act < 6) press(item(n));
  else { const b = part(n, act === 8 ? 'Split' : 'Units'); if (b) press(b); }
  seen.push(walk(list).join());
}
assert.ok(new Set(seen).size > 100);
console.log(require('node:crypto').createHash('sha256').update(seen.join('|')).digest('hex'));
"#;
    let outside = |result: &'static str| {
        product_catalog(
            48,
            move |script| {
                let method = "outside(key,previous){";
                assert_eq!(script.matches(method).count(), 1);
                script.replace(method, &format!("{method}{result}"))
            },
            checks,
        )
    };
    let full = outside("return false;");
    assert_eq!(outside(""), full);
    // Seed: skip every edit, whichever row it was in.
    let seeded = std::panic::catch_unwind(|| outside("return true;"));
    assert!(seeded.map_or(true, |shown| shown != full));
}
