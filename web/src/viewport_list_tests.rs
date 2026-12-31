use super::*;
fn contained_plan() -> exact_plan::Plan {
    let source = crate::events::replace_once(
        include_str!("../tests/fixtures/viewport/paged.contract"),
        "text item height=40",
        "text item height=40 position=\"relative\" top=0",
    )
    .unwrap();
    contract::compile(&source).unwrap()
}
#[test]
fn seeded_list_hooks_refuse_missing_or_duplicate_anchors() {
    let compiled = contract::compile(
        r#"type Window = { width: number }
component App:
  resource vp = exactViewport() as shape Window
  view:
    column:
      for item in ["a", "b"] key=item:
        for part in [item] key=part:
          input aria-label=part
      text `${vp.width}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    for stable_focus in [false, true] {
        let hooks = crate::control_emission::RowHooks {
            stable_focus,
            ..crate::control_emission::RowHooks::plain()
        };
        let runtime = hooks.runtime("", "", "").unwrap();
        let source = crate::bindings::dom(&runtime, false, "", false, hooks.placement()).unwrap();
        let render = |s| dom(&plan, s, "", "");
        let generated = render(source.clone()).unwrap();
        assert_eq!(generated.contains("!viewportHolds("), stable_focus);
        // Both ends of a range share the focus found while claiming its rows.
        assert!(!generated.contains("...slots.values()"));
        for anchor in DOM_HOOKS.iter().map(|h| h.0).chain(["if(node===cursor||"]) {
            check_anchor(&source, anchor, render);
        }
        for &(anchor, _) in CHANGES_HOOKS {
            check_anchor(&generated, anchor, |mut source| {
                source.patch_all(CHANGES_HOOKS)?;
                Ok(source)
            });
        }
        let cursor = "let cursor=ordered?null:viewportCursor(parent,parent.firstChild)";
        check_anchor(&generated, cursor, |s| preserve(&plan, s, &hooks));
    }
    for source in [include_str!("mutation.js"), include_str!("region-turn.js")] {
        check_anchor(source, "/*control.adoption*/", |s| {
            crate::control_emission::parts(&s, &[("adoption", COLD)])
        });
    }
}

fn check_anchor(source: &str, anchor: &str, render: impl Fn(String) -> Checked<String>) {
    render(source.to_owned()).unwrap();
    for replacement in [String::new(), anchor.repeat(2)] {
        assert!(
            render(source.replace(anchor, &replacement)).is_err(),
            "{anchor}"
        );
    }
}

fn check_edits(source: &str, script: impl Fn(&str) -> String, edits: &[(&str, &str, &str)]) {
    check_script(&script(source), "");
    for &(error, from, to) in edits {
        let changed = source.replace(from, to);
        assert_ne!(changed, source, "missing seed {from}");
        check_script(&script(&changed), error);
    }
}

/// A page without rows, for a script that undoes a turn.
const EMPTY_PAGE: &str = "const r={},document={createNodeIterator:()=>({nextNode(){}})};";

fn check_script(script: &str, expected: &str) {
    let output = crate::tests::bun::run(script);
    let message = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.success(), expected.is_empty(), "{message}");
    assert!(message.contains(expected), "{expected}: {message}");
}

#[test]
fn viewport_copies_only_own_attributes() {
    let check = r#"
const writes=[],removed=[];
const node={firstChild:{},setAttribute:(k,v)=>writes.push([k,v]),removeAttribute:k=>removed.push(k)};
const prior=Object.assign(Object.create({absent:'skip',fresh:'new'}),{old:'remove',kept:'same',changed:'from'});
const attrs=Object.assign(Object.create({ghost:'skip'}),{kept:'same',changed:'to',fresh:'new'});
const row={tag:'div',key:'now',attrs,text:''};
if(!viewportFill(node,row,{...row,attrs:prior},null,{}))throw Error('missed copy');
if(removed.join()!=='old')throw Error('wrong removals');
if(JSON.stringify(writes)!=='[["data-k","now"],["changed","to"],["fresh","new"]]')throw Error('wrong writes');
"#;
    check_edits(
        FILL,
        |fill| format!("{fill}{check}"),
        &[
            ("wrong removals", "&&Object.hasOwn(prior,name)", ""),
            (
                "wrong writes",
                "if(!Object.hasOwn(attrs,name))continue;",
                "",
            ),
            ("wrong writes", "Object.hasOwn(prior,name)&&", ""),
        ],
    );
}
#[test]
fn adopt_dynamic_symbol_and_its_next_sibling() {
    let adoption = adopt_own_site(COLD.to_owned(), false, true).unwrap();
    let check = r#"
const field={localName:'input',dataset:{k:'n4'}};
const art={localName:'svg',dataset:{k:'n3'},nextElementSibling:field};
const photo={localName:'img',dataset:{k:'n3'},nextElementSibling:art};
const other={localName:'svg',dataset:{k:'n30'},nextElementSibling:photo};
adopt({firstElementChild:other},[{tag:'svg',key:'svg:n3:a'},{tag:'input',key:'n4:a'}]);
if(other.dataset.k!=='n30'||photo.dataset.k!=='n3')throw Error('wrong element');
if(art.dataset.k!=='svg:n3:a'||field.dataset.k!=='n4:a')throw Error('lost row');
"#;
    check_script(&format!("{adoption}{check}"), "");
}

#[test]
fn viewport_retains_keys_without_staging_row_arrays() {
    let compiled = contained_plan();
    let cursor = "let cursor=ordered?null:viewportCursor(parent,parent.firstChild);";
    let prune = preserve(
        &Plan::new(&compiled),
        cursor.to_owned(),
        &crate::control_emission::RowHooks::plain(),
    )
    .unwrap();
    let fixture = r#"
const parent={firstChild:null},removed=[],ordered=false;
const old=new Map(['kept','existing','nested','gone'].map(key=>[key,{remove(){removed.push(key)}}]));
const rows=[
  {key:'kept'},
  {key:'existing',group:true,get children(){throw Error('rescanned an existing group')}},
  {key:'fresh',group:true,children:[{key:'inside',group:true,children:[{key:'nested'}]}]},
];
class Set extends globalThis.Set {
  constructor(input){
    if(Array.isArray(input))throw Error('temporary key array');
    super(input);
  }
}
"#;
    let check = "if(removed.join()!=='gone'||old.size!==3)throw Error('wrong survivors');";
    check_edits(
        &prune,
        |code| format!("{RUNTIME}{fixture}{code}{check}"),
        &[
            (
                "temporary key array",
                "new Set()",
                "new Set(rows.map(r=>r.key))",
            ),
            ("wrong survivors", "rowLeaves(item.children)", "[]"),
        ],
    );
}
#[test]
fn retained_list_journals_restore_reused_versions_and_nested_publications() {
    let check = r#"
const assert=Object.assign(value=>{if(!value)throw Error('cache assertion');},{equal:(actual,expected)=>{if(!Object.is(actual,expected))throw Error('cache assertion '+actual+' != '+expected);}});let version=0,value=0,calls=0;
const read=id=>viewportList(id,'k',[version],()=>({value,calls:++calls}));read(0);read(1);
let reads=0;
const inputs=Object.defineProperty([],0,{get(){reads++;return 0;}});
viewportList(0,'k',inputs,()=>{throw Error('lost version')});
assert.equal(reads,1);
viewportBegin();version=1;value=1;read(0);viewportBegin();read(1);viewportEnd();
viewportRollback();cacheRefuse();version=0;value=0;viewportEnd();
const before=calls;assert.equal(read(0).value,0);assert.equal(read(1).value,0);assert.equal(calls,before);
viewportBegin();version=1;value=2;read(0);viewportRollback();cacheRefuse();viewportEnd();
version=0;value=0;viewportBegin();version=1;value=3;assert.equal(read(0).value,3);viewportEnd();
viewportBegin();viewportForget('viewport-list:0|k');viewportRollback();viewportEnd();assert(viewportRegions.has('viewport-list:0|k'));
viewportForget('viewport-list:0|k');viewportForget('viewport-list:1|k');assert.equal(viewportRegions.size,0);
"#;
    check_edits(
        RUNTIME,
        |runtime| {
            format!(
                "{EMPTY_PAGE}{}{}{runtime}{check}",
                crate::bindings::EQUALITY,
                crate::bindings::tests::plain_runtime()
            )
        },
        &[
            (
                "cache assertion 2 != 1",
                "bindingCache.get(identity)!==old&&",
                "",
            ),
            (
                "cache assertion",
                "of viewportJournals.at(-1)??[])",
                "of [])",
            ),
            (
                "cache assertion",
                "of viewportJournals){",
                "of viewportJournals.slice(-1)){",
            ),
        ],
    );
}
#[test]
fn compared_rows_follow_occurrences_and_discard_a_refused_index() {
    let check = r#"
const read=(items,selected)=>viewportList(7,'',[items,selected],()=>({
  compared:viewportEach(7,[selected],items,x=>x,(x,key)=>[{key,on:x===selected}],[''])
})).compared;
const items=[2,1,2],first=read(items,9);
viewportBegin();
const moved=read([2,2,1],9);
if(moved.children[1]!==first.children[2])throw Error('occurrence');
viewportRollback();
cacheRefuse();
viewportEnd();
const restored=read(items,1);
if(restored.keys!==first.keys||restored.children[2]!==first.children[2])throw Error('rollback');
if(!restored.children[1].on)throw Error('selector');
if(first.children[1].on)throw Error('snapshot');
viewportForget('viewport-list:7|');
cacheRefuse();
if(read(items,1).keys===first.keys)throw Error('retirement');
const values=[-0,2,2,3,1];
const pair=(a,b)=>viewportList(8,'',[values,a,b],()=>({
  compared:viewportEach(8,[a,b],values,x=>x,(x,key)=>[{key,on:x===a,open:x===b}],[''])
})).compared;
const before=pair(2,0),after=pair(3,2);
if(after.changes.map(r=>r.key).join()!=='0:0,2:0,2:1,3:0')throw Error('subset');
if(!after.children[2].open||after.children[2].on||!after.children[3].on)throw Error('multiple');
if(before.children[0].open!==true||after.children[0].open)throw Error('snapshot');
if(after.children[4]!==before.children[4])throw Error('untouched');
const group={compared:after,children:after.children};
function patch(parent,rows,changes){
  if(rows!==after.children||changes!==parent.expected)throw Error('predecessor');
}
viewportGroup({_rows:before.children,_slots:new Map(),expected:after.changes},group);
viewportGroup({_rows:before.children.slice(),_slots:new Map()},group);
viewportGroup({_rows:before.children},group);
const describe=(x,key)=>[{key,x}];
const list=items=>viewportEach(9,[1],items,x=>x,describe,['']);
for(const n of [8,128]){
  viewportRegions.clear();
  const items=Array.from({length:n},(_,i)=>i);
  const saved=list(items);
  viewportRegions.set('viewport-list:9|',{value:{compared:saved}});
  const set=Map.prototype.set;
  let writes=0;
  let shifted;
  try{
    Map.prototype.set=function(k,v){writes++;return set.call(this,k,v);};
    shifted=list(items.map(i=>i-1));
  }finally{
    Map.prototype.set=set;
  }
  if(writes!==n)throw Error('index writes '+writes);
  if(shifted.keys[0]!=='-1:0'||shifted.keys[n-1]!==saved.keys[n-2])throw Error('shift');
  if(shifted.children[1]!==saved.children[0])throw Error('reuse');
  const repeated=list([0,0]);
  if(repeated.keys[1]!=='0:1'||repeated.children[1]===saved.children[0])throw Error('insert');
}
viewportRegions.clear();
const mixed=list([1,'1',-0,0,1,1,'1']);
if(mixed.keys.join()!=='1:0,"1":0,0:0,0:1,1:1,1:2,"1":1')throw Error('keys');
viewportRegions.set('viewport-list:9|',{value:{compared:mixed}});
const back=list([0,1,1,1,'1']);
if(!Object.is(back.children[0].x,0)||back.children[3]!==mixed.children[5])throw Error('signed');
"#;
    let ordinary = compared_rows(false).unwrap();
    let script = |src: &str| {
        format!(
            "{EMPTY_PAGE}{}{}{RUNTIME}{src}{check}",
            crate::bindings::EQUALITY,
            crate::bindings::tests::plain_runtime()
        )
    };
    check_edits(
        &ordinary,
        script,
        &[
            (
                "occurrence",
                "index=viewportIndex(prior,part,ordinal)",
                "index=prior?i:undefined",
            ),
            ("rollback", "prior&&prior.values===values", "false"),
            (
                "selector",
                "[prior.selectors[j],selectors[j]]",
                "[prior.selectors[j]]",
            ),
            (
                "subset",
                "for(const i of found)indices.add(i)",
                "indices.add(found[0])",
            ),
            ("subset", ".sort((a,b)=>a-b)", ""),
            (
                "index writes",
                "let ordinal=0;",
                "positions.set(part,i);let ordinal=0;",
            ),
            ("keys", "found.push(i)-1", "found.push(i)"),
            ("insert", "ordinal===0?found:undefined", "found"),
            (
                "signed",
                "Object.is(v,prior.values[index])",
                "v===prior.values[index]",
            ),
            ("snapshot", "before.slice()", "before"),
            ("predecessor", "unit._rows===compared.before&&", ""),
            ("predecessor", "&&unit._slots", ""),
        ],
    );
    check_script(&script(&compared_rows(true).unwrap()), "");
}
#[test]
fn filtered_indexes_follow_the_source_and_release_the_predecessor() {
    let check = r#"
const all=[2,1,2,3],other=all.slice(),identity='viewport-list:5|';
function see(items,selected,source=all){
  const compared=viewportEach(5,[selected],items,x=>x,(x,key)=>[{key,on:x===selected}],[''],source);
  viewportRemember(identity,viewportRegions.get(identity));
  viewportRegions.set(identity,{value:{compared}});
  return compared;
}
see(all,1);
const start=see(all,2);
const narrow=see([3],2);
if(!(narrow.hidden instanceof WeakMap))throw Error('weak');
const saved=narrow.hidden.get(all);
if(saved.before||saved.changes||saved.hidden)throw Error('history');
viewportBegin();
const different=see([2,2],2,other);
if(different.hidden||different.children[1]===start.children[2])throw Error('source');
viewportRollback();
viewportEnd();
const wider=see([2,2,3],2);
if(wider.children[1]!==start.children[2])throw Error('duplicate');
const reset=see(all,1);
if(reset.hidden||reset.positions!==start.positions||reset.children[3]!==start.children[3])throw Error('restore');
if(!reset.children[1].on||reset.children[2].on)throw Error('selector');
see([],1);
viewportForget(identity);
if(see(all,1).children[3]===start.children[3])throw Error('retired');
"#;
    let body = compared_rows(true).unwrap();
    assert!(!compared_rows(false).unwrap().contains("hidden"));
    check_edits(
        &body,
        |source| format!("{EMPTY_PAGE}{RUNTIME}{source}{check}"),
        &[
            ("weak", "new WeakMap(", "new Map("),
            (
                "history",
                "values:source,selectors",
                "...current,values:source,selectors",
            ),
            ("source", "hidden?.get(source)", "hidden?.get(all)"),
            ("duplicate", "if(index===undefined&&full)", "if(false)"),
            (
                "restore",
                "source===values?full:current",
                "false?full:current",
            ),
        ],
    );
}

#[test]
fn seeded_publication_hooks_require_every_anchor() {
    let compiled = contained_plan();
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    let source = crate::mutation::plan_transaction(&plan);
    for anchor in ["const saved=snapshot();", "}schedule();return verdict;"] {
        check_anchor(&source, anchor, |s| {
            crate::resource::sources::wire(&plan, s, &Default::default(), false, false)
        });
    }
}

#[test]
fn viewport_collects_only_stale_and_duplicate_view_rows_for_removal() {
    let check = r#"
const kept={dataset:{k:'row'}},duplicate={dataset:{k:'row'}},stale={dataset:{k:'gone'}};
const host=['input','div','span','script','style','link','template'].map(localName=>({localName,dataset:{}}));
const rail={dataset:{routeSplitRail:''}},handle={dataset:{},_blockHandle:true};
const old=viewportOld({children:[rail,stale,kept,...host,handle,duplicate]});
if(old.get('row')!==kept)throw Error('lost row');
old.delete('row');
const removed=Array.from(old.values());
if(removed.length!==2||removed[0]!==stale||removed[1]!==duplicate)throw Error('wrong removals');
"#;
    check_script(&format!("{RUNTIME}{check}"), "");
}

#[test]
fn navigation_lists_compare_a_shared_version_only_at_the_outer_list() {
    let changed_key = r#"(shown ? t.name : "alternate")"#;
    let single = "[t.stack.at(0) ?? top(nav)]";
    let selected = "(shown ? t.stack : [top(nav)])";
    for (key, visits, extra) in [
        ("t.name", "t.stack", false),
        (changed_key, "t.stack", true),
        ("t.name", single, false),
        (changed_key, single, true),
        ("t.name", selected, false),
    ] {
        let source = r#"type Screen = { width: number }
type Group = { rows: number[] }
routes nav:
  tab home "/" render=client:
    next "/next" render=client
  notfound render=client
component App:
  resource screen = exactViewport() as shape Screen
  state shown = true
  action toggle:
    shown = !shown
  action open:
    nav = push(nav, "/next")
  action close:
    nav = back(nav)
  view:
    main navigationKey=top(nav).url:
      button "Open" press=open
      button "Toggle" press=toggle
      for t in nav.tabs key=KEY:
        for visit in VISITS key=visit.id:
          column navigationKey=visit.url:
            text `${visit.id} ${screen.width}`
        if screen.width > 0:
          for other in t.stack key=other.id:
            text `${top(nav).url} ${other.id} ${screen.width}`
      for i in range(48) key=INDEX:
        button press=toggle:
          text `${i} of ${screen.width}`
      for group in [Group(rows=range(shown ? 2 : 1))] key=0:
        column:
          text `${shown}`
          for i in group.rows key=i:
            button press=toggle:
              text `${i} of ${screen.width}`
      column:
        for j in range(2) key=j:
          column:
            text LABEL
            for i in range(64) key=i:
              button `City ${i}` press=toggle
      button "Close" press=close
"#
        .replace("KEY", key)
        .replace("VISITS", visits)
        .replace(
            "LABEL",
            if extra {
                "`Cities at ${screen.width}`"
            } else {
                r#""Cities""#
            },
        )
        .replace("INDEX", if extra { "(shown ? i : i + 1)" } else { "i" });
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let scripts = site
            .files
            .values()
            .filter_map(|b| std::str::from_utf8(b).ok())
            .find(|s| s.contains("function viewportList("))
            .unwrap();
        assert_eq!(scripts.contains("viewport-list:1"), visits != single);
        assert!(scripts.contains("viewportList(0,"));
        assert_eq!(scripts.contains("viewportList(1,"), extra);
        assert!(scripts.contains("viewport-list:3"));
        // Only the first inner list reads the selection flag.
        assert_eq!(
            scripts.contains("viewportList(3,"),
            extra || visits == selected
        );
        // A change to the key alone can leave each button unchanged.
        assert!(scripts.contains("viewportList(4,"));
        assert_eq!(scripts.contains("kept('n8',"), extra);
        // A group can change size while a surviving button keeps the same inputs.
        assert!(scripts.contains("kept('n12',"));
        assert!(scripts.contains("viewport-list:8"));
        assert_eq!(scripts.contains("viewportList(8,"), extra);
    }
}

#[test]
fn a_single_text_list_can_get_its_own_patch_after_view_selection() {
    let compiled = contract::compile(
        r#"type Window = { width: number }
component App:
  resource vp = exactViewport() as shape Window
  view:
    column:
      for i in range(8) key=i:
        text `${i} of ${vp.width}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    assert!(enabled(&plan));
    plan.facts.binding_graph.set(true);
    plan.facts.flat_view.set(true);
    assert!(!enabled(&plan));
}

#[test]
fn nested_lists_compare_their_own_counters() {
    let page = crate::expr_tests::build(
        r#"type Window = { width: number }
component App:
  state shown = true
  resource vp = exactViewport() as shape Window
  view:
    column:
      text `${vp.width} ${shown}`
      for n in range(48) key=n:
        Counter(start=n)

component Counter(start: number):
  state count = start
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      for part in ["a", "b"] key=part:
        text `${part} ${count}`
"#,
    )
    .unwrap();
    assert!(page.contains("viewportList(0,k,[$bv[1],items]"));
    assert!(page.contains("viewportList(1,k,[(routeLocal(1,k).value),items]"));
    // The inner list already checks the count for both labels.
    assert!(!page.contains("kept('n5',"));
}

#[test]
fn nested_adoption_collects_present_rows_in_one_array() {
    let check = r#"
const a={key:"a"},b={key:"b"},group=children=>({group:true,children});
const rows=[a,,group([group([]),group([,b,a])])];
const out=[];
if(rowLeaves(rows,out)!==out)throw Error("replaced output");
if(out.length!==3||out[0]!==a||out[1]!==b||out[2]!==a)throw Error("wrong order");
if(rowLeaves([]).length)throw Error("shared output");
"#;
    check_script(&format!("{RUNTIME}{check}"), "");
}
