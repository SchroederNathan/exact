use super::*;

#[test]
fn covered_rows_without_locals_share_one_set_of_removed_paths() {
    let compiled = contract::compile(include_str!(
        "../../apps/web-fixture/navigation-shell/app.contract"
    ))
    .unwrap();
    let runtime = scope_runtime(&Plan::new(&compiled), "", None);
    assert!(!runtime.contains("deriveCache"));
    let checks = r#"
const gone='[[1,2]]',nested='[[1,2],[3,4]]',sibling='[[1,20]]';
const scope={entries:new Set(['b|n0|'+nested,'r|1|'+sibling,'d|2|'+nested]),
             children:new Map([['n1|'+gone,{}],['n2|'+sibling,{}]])};
sets=0;
const kept=scopePrune(scope,['p|'+gone]);
if(reads!==1)throw Error('nested row checked '+reads+' times');
if(sets!==2)throw Error('expected one path set and one retained entry set, got '+sets);
if(kept.entries.size!==1||!kept.entries.has('r|1|'+sibling))throw Error('wrong entries');
if(kept.children.size!==1||!kept.children.has('n2|'+sibling))throw Error('wrong children');
"#;
    crate::tests::run_js(&format!(
        "let sets=0,reads=0;
class Set extends globalThis.Set {{
  constructor(...a){{super(...a);sets++;}}
  has(k){{if(k===nested)reads++;return super.has(k);}}
}}
{runtime}{checks}"
    ));
}

#[test]
fn seeded_scopes_allocate_only_for_the_first_owner_of_each_kind() {
    let compiled =
        contract::compile(include_str!("../../apps/web-fixture/tabs/app.contract")).unwrap();
    let mut plan = Plan::new(&compiled);
    let source = include_str!("route-instances.js");
    let instances = crate::tests::form(source, &["graph", "route-locals", "ordinary-local"]);
    let counters = r#"
let sets=0,maps=0,writes=0;
class Set extends globalThis.Set { constructor(...args){ super(...args); sets++; } }
class Map extends globalThis.Map {
  constructor(...args){ super(...args); maps++; }
  set(k,v){ if(k==='b|row')writes++; return super.set(k,v); }
}
const routeDepth=[1],read=()=>[0],bindingCache=new Map([['row',1]]);
function check(s,m) {
  if(sets!==s||maps!==m)throw Error('scope collections: '+sets+' sets, '+maps+' maps');
}
"#;
    let checks = r#"
sets=maps=0;
routeSeen=scopeNew();
check(0,0);
const empty=scopeCapture('empty',()=>0).scope;
scopeKeep('again',empty);
check(0,1);
for(let i=0;i<2;i++)scopeCapture('child'+i,()=>{
  scopeUse('b|row');
  scopeUse('b|row');
  routeLocal(0,'[[0,1]]');
  routeLocal(0,'[[0,1]]');
});
check(4,1);
const first=routeSeen;
scopeRetire(null,first);
const more={children:new Map(first.children)};
more.children.set('third',first.children.get('child0'));
writes=0;
scopeRetire(first,more);
if(cacheRefs.get('b|row')!==3||writes!==(fast?1:2))throw Error('new owner writes: '+writes);
routeSeen=scopeNew();
scopeKeep('child0',first.children.get('child0'));
scopeRetire(more,routeSeen);
if(routeLocals.size!==1||bindingCache.size!==1)throw Error('lost shared owner');
scopeRetire(routeSeen,empty);
if(routeLocals.size||bindingCache.size||scopeRefs.size||cacheRefs.size)throw Error('leaked owner');
"#;
    for fast in [false, true] {
        plan.facts.release_single_session = fast;
        let runtime = scope_runtime(&plan, &instances, Some(1));
        assert_eq!(runtime.contains("function addAll("), fast);
        let run = |source: &str| {
            crate::tests::bun::run(&format!("const fast={fast};{counters}{source}{checks}"))
        };
        let result = run(&runtime);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let mut eager = runtime;
        eager
            .patch("scopeNew=()=>({", "scopeNew=()=>({unused:new Set(),")
            .unwrap();
        let refused = run(&eager);
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("scope collections: 1 sets, 0 maps")
        );
    }
}

#[test]
fn seeded_scope_hooks_refuse_missing_and_duplicate_anchors() {
    let source = SCOPE_COMMIT_HOOKS
        .iter()
        .map(|(from, _)| *from)
        .collect::<Vec<_>>()
        .join(";");
    assert!(hooks(&source, SCOPE_COMMIT_HOOKS).is_ok());
    for (from, _) in SCOPE_COMMIT_HOOKS {
        for to in [String::new(), from.repeat(2)] {
            assert!(hooks(&source.replace(from, &to), SCOPE_COMMIT_HOOKS).is_err());
        }
    }
}

#[test]
fn every_choice_in_the_cache_scripts_has_a_selection() {
    let compiled = contract::compile(include_str!(
        "../../apps/web-fixture/navigation-shell/app.contract"
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    for on in [false, true] {
        plan.facts.cache_journal.set(on);
        plan.facts.route_blur.set(on);
        plan.facts.flat_view.set(on);
        for script in [
            cache_runtime(&plan, on, false, true, on),
            scope_runtime(&plan, "", on.then_some(1)),
            crate::derive::runtime(on, on, false),
        ] {
            assert!(!script.contains("{*/"), "{script}");
        }
    }
}

#[test]
fn cold_region_turns_have_no_instance_scope() {
    let compiled = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    plan.facts.cold_region = Some(crate::plan::ColdRegion {
        prelude: String::new(),
        module_url: false,
        has_url: true,
        slots: Vec::new(),
    });
    for journal in [false, true] {
        plan.facts.cache_journal.set(journal);
        let turn = cache_turn(&plan, include_str!("region-turn.js"), true, false).unwrap();
        assert!(!turn.contains("scopeNew()"));
        assert!(!turn.contains("routeSeen"));
    }
}

#[test]
fn cache_turn_hooks_are_selected_and_each_has_one_anchor() {
    let compiled = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    let plan = Plan::new(&compiled);
    for template in [include_str!("mutation.js"), include_str!("region-turn.js")] {
        plan.facts.cache_journal.set(false);
        assert!(!cache_turn(&plan, template, false, false)
            .unwrap()
            .contains("cacheUndo"));
        plan.facts.cache_journal.set(true);
        let journal = cache_turn(&plan, template, false, false).unwrap();
        assert_eq!(journal.matches("cacheUndo=[];").count(), 1);
        assert_eq!(journal.matches("cacheUndo=null;").count(), 1);
        // Synchronous focus and blur on the changing tree must queue a new turn.
        assert!(
            journal.contains("commitView();cacheUndo=null;")
                || journal.contains("patch(r,prepared);cacheUndo=null;")
        );
        for marker in ["/*cache.entry*/", "/*cache.begin*/", "/*cache.accept*/"] {
            for replacement in [String::new(), marker.repeat(2)] {
                assert!(
                    cache_turn(&plan, &template.replace(marker, &replacement), false, false)
                        .is_err()
                );
            }
        }
    }
}

#[test]
fn covered_text_guards_keep_refusals_without_building_frames() {
    let compiled = contract::compile(
        r#"type Labels = { names: string[] }
component App:
  state labels = Labels(names=["Example"])
  state visible = true
  state limit = 1
  state note: string? = none
  state query = ""
  derive current = labels
  derive selected = current.names.length > 0 && visible
  derive threshold = range(limit).length > 0
  view:
    column:
      if visible && labels.names.length > 0:
        text "Label"
      if visible:
        text "Title"
      if query.trim().startsWith("a") && query.endsWith("z"):
        text "Match"
      match note:
        some(_value):
          text "Note"
        none:
          text "Empty"
      if selected:
        text "Selected"
      if threshold:
        text "Threshold"
      if range(limit).length > 0:
        text "Details"
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    let mut membership = members::Membership::default();
    let rows = members::tree(&plan, None, None, &Scope::default(), &mut membership).unwrap();
    let code = rows.join(",");
    assert!(!code.contains("items") && !code.contains("s0"), "{code}");
    assert_eq!(code.matches("$range(").count(), 2, "{code}");
    assert_eq!(membership.codes.len(), 2, "{code}");
}

#[test]
fn a_covered_guard_keeps_the_number_check_of_a_derive() {
    let compiled = contract::compile(
        r#"component App:
  state on = true
  state limit = 4
  derive level = on ? limit : 2
  view:
    column:
      if level > 2:
        text `${limit / 2}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut membership = members::Membership::default();
    let rows = members::tree(&plan, None, None, &Scope::default(), &mut membership).unwrap();
    assert!(rows.join(",").contains("finite("), "{rows:?}");
}

#[test]
fn covered_rows_extend_the_encoded_owner_path() {
    let html =
        crate::expr_tests::build(include_str!("../tests/fixtures/turn-covered.contract")).unwrap();
    let reader = html
        .split("function ")
        .find(|f| f.contains("'p|'+k"))
        .unwrap();
    assert!(!reader.contains("JSON.parse("), "{reader}");
    assert!(!reader.contains("...[]"), "{reader}");
}

#[test]
fn covered_keys_use_row_arguments_and_keep_the_parent_index() {
    let compiled = contract::compile(
        r#"type Facts = { arrangementAvailable: bool, width: number }
component App:
  resource viewport = exactViewport() as shape Facts
  state open = true
  view:
    column:
      for title, i in ["a", "b"] key=title:
        if viewport.arrangementAvailable:
          for label in ["unused"] key=label:
            text label
        else:
          if true:
            if open:
              for name, j in ["x", "y"] key=`${i}:${name}:${j}`:
                text name
        if false:
          text "Unused"
"#,
    )
    .unwrap();
    let settled = crate::known_values::settle(compiled, &Default::default()).unwrap();
    let plan = Plan::new(&settled.plan);
    plan.facts.joined.set(true).unwrap();
    let mut membership = members::Membership::default();
    let rows = members::tree(&plan, None, None, &Scope::default(), &mut membership).unwrap();
    let code = rows.join(",");
    assert!(!code.contains("((items)=>"), "{code}");
    // Width changes must not invalidate the list through a fixed viewport choice.
    assert_eq!(membership.codes.len(), 5, "{code}");
    assert!(!code.contains("false") && !code.contains("true"), "{code}");
    crate::tests::run_js(&format!(
        "let s0=true;
         const items=[],k='[]',keys=[];
         function each(rows,key,emit){{return rows.flatMap(row=>{{
            const id=key(row);keys.push(id);return emit(row,id)
         }})}}
         const read=()=>[{code}],rows=read();
         if(rows.length!==6||!rows[2].includes('0:y:1')||!rows[3].includes('b'))throw Error(rows);
         if(keys.join()!=='a,0:x:0,0:y:1,b,1:x:0,1:y:1')throw Error(keys);
         s0=false;
         keys.length=0;
         if(read().length!==2||keys.join()!=='a,b')throw Error(keys);"
    ));
}

#[test]
fn a_row_follows_a_selection_that_names_a_field_of_the_outer_row() {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(
        r#"type Album = { id: number, tracks: number[] }
component App:
  state picked = 1
  action pick(id: number):
    picked = id
  view:
    column:
      for album in [Album(id=1, tracks=[7, 8]), Album(id=2, tracks=[9])] key=album.id:
        let albumId = album.id
        button "Pick" press=pick(album.id)
        for track in album.tracks key=track:
          let active = picked == albumId
          text (active ? "On" : "Off")
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Pick', 'On', 'On', 'Pick', 'Off']);
buttons(root)[1].onclick(ev());
assert.deepEqual(walk(root), ['Pick', 'Off', 'Off', 'Pick', 'On']);
"#,
    );
}

#[test]
fn covered_rows_take_the_key_and_position_from_the_traversal() {
    let compiled = contract::compile(
        r#"type Group = { id: number, values: number[] }
routes nav:
  tab home "/"
  tab away "/away"
  notfound
component App:
  state groups = [Group(id=5, values=[9, 9])]
  view:
    column:
      for group, outer in groups key=group.id:
        for value, inner in group.values key=inner:
          text (value + outer).toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    let mut scope = Scope::default();
    scope.flat = true;
    let mut membership = members::Membership::default();
    let rows = members::tree(&plan, None, None, &scope, &mut membership).unwrap();
    let code = rows.join(",");
    assert!(
        code.contains("v=>v[0]") && !code.contains(".map("),
        "{code}"
    );
    crate::tests::run_js(&format!(
        r#"const k="",items=[],s0=[[5,[9,9]]];
function each(rows,key,emit){{return rows.flatMap((v,i)=>emit(v,key(v,null,i)+':0',null,i))}}
const paths=[{code}].map(s=>JSON.parse(s.slice(2)).map(pair=>pair[1]).join('/'));
if(paths.join()!=="5:0,5:0/0:0,5:0/1:0")throw Error(paths);"#
    ));
}

#[test]
fn a_local_write_reuses_the_other_keyed_rows() {
    use crate::component_factories::component_dom;

    let page = crate::expr_tests::build(
        r#"component App:
  view:
    column:
      for n in range(3) key=n:
        Counter(start=n)

component Counter(start: number):
  state count = start
  action add:
    count = count + 1
  view:
    button press=add:
      text count.toString()
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const [a,b,c] = buttons(root);
const first=a._row, last=c._row;
assert.ok(first && last);
b.onclick(ev());
assert.deepEqual(walk(root), ['0','2','2']);
const after = buttons(root);
assert.equal(after[0]._row, first);
assert.equal(after[2]._row, last);
"#,
    );
}

#[test]
fn covered_rows_share_only_taken_page_reads_within_one_walk() {
    let source = include_str!("../tests/fixtures/turn-covered.contract")
        .replace(
            "  action remove:",
            "  derive enabled = !shown\n  action remove:",
        )
        .replace(
            "                Editor(id=id)",
            "                if id == 3 || enabled:\n                  Editor(id=id)",
        );
    let html = crate::expr_tests::build(&source).unwrap();
    let reader = html
        .split("function ")
        .find(|s| s.contains("'p|'+k"))
        .unwrap();
    let checks = r#"
let input=[];
const s0=true,each=(_,key,emit)=>input.flatMap(v=>emit(v,key(v)));
let reads=0;
const d0=()=>++reads>1;
function check(page, expected, calls) {
  const members=walk([[0,page]],'[[2,0]]');
  if(reads!==calls||members.length!==expected)throw Error([page,reads,...members]);
}
check('home',0,0);
input=[3];
check('home',2,0);
input=[0,1];
check('other',0,0);
check('home',2,1);
check('home',4,2);
"#;
    crate::tests::run_js(&format!("const walk=function {reader};{checks}"));
}
