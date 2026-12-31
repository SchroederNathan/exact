//! Which visits are not on screen, for `visitVisible()` (LLP 1212.000 D2).
//!
//! The page keeps them in the slot that the compiler declares, and counts them again before it
//! reads the gates of requests and tasks.
use crate::{
    events::Template,
    plan::Plan,
    routes::{expanded, select_template, split},
};

/// Where a document that opens runs the check, before the tools it registers.
const CHECK: &str = "coverCheck();";

/// The covered slot's variable, in a document that reads it.
fn variable(plan: &Plan) -> Option<String> {
    let slot = plan.covered_slot()?;
    let index = crate::resource::slots(plan).binary_search(&slot.0).ok()?;
    Some(format!("s{index}"))
}

/// Whether the document counts the visits that are not on screen.
pub(crate) fn enabled(plan: &Plan) -> bool {
    variable(plan).is_some()
}

/// Whether only a mounted page tells what it covers, since it can ask for a presentation or a width.
fn late(plan: &Plan) -> bool {
    split::has_route_modal(plan)
        || beside(plan)
        || !plan.route_splits.is_empty() && split::any_asks(plan)
}

/// Whether a page can stay beside the page on top without a declared split.
fn beside(plan: &Plan) -> bool {
    plan.facts.split_navigation && plan.route_splits.is_empty()
}

/// Counts the visits as a view is made, for a document without requests.
pub(crate) fn before_view(plan: &Plan) -> &'static str {
    crate::control_emission::pick(enabled(plan), "coverVisits();")
}

/// What runs once the document is adopted.
pub(crate) fn opened(plan: &Plan) -> &'static str {
    crate::control_emission::pick(enabled(plan) && late(plan), CHECK)
}

/// Adds the count to the page's functions.
///
/// `coveredVisits` counts as `exact_route::covered_visits` does, from what the browser draws. Without
/// a split, it draws a declared sheet as a whole page if the page below was never shown
/// (`routeSheet`), and what a page asks for replaces the declared presentation.
///
/// `coverVisits` writes the slot before a turn reads a gate. If only the commit tells whether a visit
/// shows, one that opens counts as covered until then. `coverCheck` starts a turn after a change that
/// is no navigation, and does not repeat one that failed for the same visits.
pub(crate) fn wire(plan: &Plan, js: &mut String) -> Result<(), String> {
    let Some(variable) = variable(plan) else {
        return Ok(());
    };
    let split = plan.facts.split_navigation && !plan.route_splits.is_empty();
    let late = late(plan);
    let declared = split::has_presentation(plan);
    let mut source = include_str!("route-covered.js").to_owned();
    for (choice, selected) in [
        // A marker MUST expand before one that encloses it.
        ("tabs", expanded(plan)),
        ("leaving", plan.facts.leaving.get().any),
        ("compact", split::compact_sheets(plan)),
        ("sheets", split::declared_sheets(plan)),
        ("split", split),
        ("asks", split::has_route_modal(plan)),
        ("declared", declared),
        ("beside", beside(plan)),
        // A split's first commit tells the width of its host, and any commit which pane a hinge hides.
        ("asking", late),
        ("late", late || split),
        ("panes", late || split || declared),
    ] {
        source = select_template(&source, choice, selected);
    }
    js.push_script(&source.replace("$covered", &variable));
    if js.contains("function gates(){") {
        js.after("function gates(){", "coverVisits();")?;
    }
    if late && !split {
        js.push_str("const coverCommit=commitView;commitView=(...args)=>{coverCommit(...args);coverCheck();};");
    }
    Ok(())
}

#[test]
fn visibility_checks_do_not_rescan_a_stack_of_pushes() {
    let app = include_str!("../tests/routes/split-reader.contract")
        .replace("    book ", "    more \"/more\" modal Book\n    book ")
        .replace(
            "component Shortcuts:",
            r#"component Shortcuts:
  state seconds = 0
  action count:
    seconds = seconds + 1
  task clock when visitVisible():
    every(1000, count)"#,
        );
    let html = crate::expr_tests::build(&app).unwrap();
    let between = |start, end| {
        let code = &html[html.find(start).unwrap()..];
        &code[..code.find(end).unwrap()]
    };
    let covered = between("function coveredVisits(", "const coveredEqual=");
    let under = between("function routeSplitUnder(", "function routeSplitModal(");
    crate::tests::run_js(&format!(
        r#"
{covered}
{under}
const stack=Array.from({{length:32}},(_,i)=>[i,'book']);
const nav={{stack,tabs:[['other',[[99,'book']]]]}};
const routeRows=[{{name:'book'}},{{name:'more',presentation:'sheet'}}];
const routeSplitNodes=new Map(),routeSplitColumns=()=>({{cols:[]}}),routeSplitWidth=()=>800,routeSplitFold=()=>false;
let reads=0,kinds=0;
stack.map=f=>new Proxy(Array.from(stack,f),{{get(a,k){{if(typeof k==='string'&&/^\d+$/.test(k))reads++;return a[k]}}}});
const routeSplitAskedModes=()=>new Map(),routeSplitKind=v=>{{kinds++;return v[2]}};
if(String(coveredVisits())!==String([99,...Array.from({{length:31}},(_,i)=>i)]))throw Error('hidden visits');
if(stack.some(routeSplitUnder))throw Error('push');
if(reads>4*stack.length||kinds!==stack.length-1)throw Error('reads '+reads+' kinds '+kinds);
stack[1][2]='sheet';
if(!routeSplitUnder(stack[0]))throw Error('sheet');
stack[3][2]='fullscreen';
if(routeSplitUnder(stack[0]))throw Error('fullscreen above sheet');
"#
    ));
}

#[test]
fn a_stack_of_plain_pages_covers_all_but_the_top() {
    let html = crate::expr_tests::build(
        r#"routes nav
  reader "/" Reader
    note "/note" Note
component App
  view
    column
      outlet
component Reader
  state seconds = 0
  action count
    seconds = seconds + 1
  task clock when visitVisible()
    every(1000, count)
  view
    column
      text `${seconds}`
      link "Note" href="/note"
component Note
  view
    text "Note"
"#,
    )
    .unwrap();
    let code = &html[html.find("function coveredVisits(").unwrap()..];
    let code = &code[..code.find("const coveredEqual=").unwrap()];
    assert!(!code.contains("kinds") && !html.contains("coverCheck"));
    crate::tests::run_js(&format!(
        "{code}
let nav;
for(const [ids,covered] of [[[],''],[[4],''],[[4,7,9],'4,7']]){{
  nav={{stack:ids.map(id=>[id,'note']),tabs:[]}};
  if(String(coveredVisits())!==covered)throw Error(ids+': '+coveredVisits());
}}"
    ));
}
