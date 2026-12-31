mod sources_tests {
    use crate as exact_static_web;
    include!("../tests/sources.rs");
}

mod requests_tests {
    use crate as exact_static_web;
    include!("../tests/sources-requests.rs");
}

mod status_tests {
    use crate as exact_static_web;
    include!("../tests/sources-status.rs");
}

mod item_tests {
    use crate as exact_static_web;
    include!("../tests/source_state.rs");
}

#[test]
fn empty_dynamic_binding_skips_cache_and_work_counter() {
    let compiled =
        contract::compile("component App:\n  state label = \"a\"\n  view:\n    text label\n")
            .unwrap();
    let plan = super::Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    let mut census = crate::census::Census::default();
    census.development = true;
    let value = crate::bindings::value(
        &plan,
        plan.bindings.iter().next().unwrap().expr,
        &super::Scope::default(),
        exact_plan::BindingsId(0),
        String::new(),
        &mut census,
    )
    .unwrap();
    assert_eq!(value, "");
}

#[test]
fn empty_conditional_arms_leave_no_rows() {
    use super::*;
    let compiled = contract::compile("component App:\n  view:\n    text \"a\"\n").unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope::default();
    let mut census = Census::default();
    census.development = true;
    for kind in [exact_plan::RegionKind::When, exact_plan::RegionKind::Match] {
        let row = view_arms::emit(
            &plan,
            &mut census,
            &scope,
            0,
            kind,
            "subject",
            |_| unreachable!(),
            "v",
            None,
            &[(Some("[]".into()), scope.clone()), (None, scope.clone())],
            None,
        )
        .unwrap();
        let view = View {
            plan: &plan,
            parent: None,
            arm: None,
            scope: &scope,
            split: false,
        };
        assert_eq!(
            finish(view, &mut census, vec![(0, row)], false).unwrap(),
            "[]"
        );
    }
}

fn publish_with_fields(count: usize, source: &str) -> String {
    publish_fields_in(count, "App", source)
}

fn publish_fields_in(count: usize, component: &str, source: &str) -> String {
    let mut fields = String::new();
    let mut labels = String::new();
    for i in 0..count {
        fields.push_str(&format!("  state value{i} = {i}\n"));
        labels.push_str(&format!("      text value{i}.toString()\n"));
    }
    let head = format!("component {component}:\n");
    let (before, body) = source.split_once(&head).unwrap();
    let body = body.replacen("    column:\n", &format!("    column:\n{labels}"), 1);
    crate::expr_tests::build(&format!("{before}{head}{fields}{body}")).unwrap()
}

#[test]
fn a_wide_view_initializes_a_row_without_reading_the_whole_session() {
    let source = r#"component App:
  view:
    column:
      for item in [1, 2] key=item:
        Counter()
component Counter:
  state count = 7
  action increment:
    count = count + 1
  view:
    button count.toString() press=increment
"#;
    // The row's own field counts towards the 512 reached slots.
    let wide = publish_with_fields(511, source);
    assert!(wide.contains("routeLocal(511,k,()=>s511)"));
    assert!(wide.contains("init?init():read()[slot]"));
    let narrow = publish_with_fields(510, source);
    assert!(narrow.contains("function routeLocal(slot,key){"));
}

#[test]
fn a_wide_view_with_only_root_fields_needs_no_local_runtime() {
    let html = publish_with_fields(
        512,
        r#"component App:
  action increment:
    value0 = value0 + 1
  view:
    column:
      for item in [1, 2] key=item:
        button `${item}:${value0}` press=increment
"#,
    );
    assert!(html.contains("scopeNew()"));
    assert!(!html.contains("function routeLocal("));
}

#[test]
fn a_wide_view_with_only_a_conditional_mutation_needs_no_initializer() {
    let html = publish_with_fields(
        512,
        r#"source keep(id: number) -> number:
  method "POST"
  url "https://example.test/keep/{id}"
component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button "Show" press=toggle
      if open:
        Editor()
component Editor:
  mutation saved as shape number
  action save:
    send saved = keep(1)
  view:
    column:
      button "Send" press=save
      text `${pending(saved)}`
"#,
    );
    assert!(html.contains("function routeLocal(slot,key){"));
}

#[test]
fn wide_rows_share_defaults_until_a_field_is_written() {
    use std::fmt::Write;
    let mut source = String::from(
        r#"component App:
  view:
    column:
      for item in [1, 2] key=item:
        Shelf()
component Shelf:
"#,
    );
    for i in 0..32 {
        writeln!(source, "  state x{i} = {i}").unwrap();
    }
    for i in 0..32 {
        writeln!(source, "  action add{i}:\n    x{i} = x{i} + 1").unwrap();
    }
    source.push_str("  view:\n    column:\n");
    for i in 0..32 {
        writeln!(source, "      button x{i}.toString() press=add{i}").unwrap();
    }
    let html = publish_with_fields(480, &source);
    let defaults = &html[html.find("let s0=").unwrap()..html.find("const read=").unwrap()];
    let start = html.find("function routeEntry(").expect("row storage");
    let (runtime, _) = html[start..].split_once("const view=").unwrap();
    let (_, save) = html.split_once("instances:").unwrap();
    let (snapshot, _) = save.split_once("};}").unwrap();
    crate::tests::run_js(&format!(
        r#"
        {defaults}
        const routeDepth=Array(512).fill(1);
        const routeSeen={{}},cacheEqual=Object.is,$bv=Array(512).fill(0);
        const editRow=slot=>$bv[slot]++;
        let routeLocals=new Map();
        {runtime}
        const a='[[0,1]]',b='[[0,2]]';
        for(let i=480;i<512;i++)if(routeLocal(i,a)!==routeLocal(i,b))throw Error('copied default');
        routeWrite(480,a,1);
        const saved=new Map({snapshot});
        if(Object.keys(saved.values().next().value).join()!=='480,value')throw Error('eager');
        routeWrite(480,a,3);
        routeWrite(511,a,42);
        if(routeLocal(511,b).value!==31||routeLocal(511,a).value!==42)throw Error('alias');
        if(routeLocals.size!==2||routeSeen.locals.size!==2)throw Error('scope');
        routeLocals=saved;
        if(routeLocal(480,a).value!==1||routeLocal(511,a).value!==31)throw Error('rollback');
        routeWrite(511,b,9);
        routeLocals.clear();
        if(routeLocal(511,b).value!==31)throw Error('retired');
    "#
    ));
}

#[test]
fn a_wide_view_restores_session_values_across_local_defaults() {
    let html = publish_fields_in(
        510,
        "Editor",
        r#"component App:
  state open = true
  state edits = 0
  action toggle:
    open = !open
    edits = edits + 1
  view:
    column:
      button edits.toString() press=toggle
      if open:
        Editor()
component Editor:
  action add:
    value0 = value0 + 1
  view:
    column:
      button "Add" press=add
"#,
    );
    let start = html.find("let s0=").unwrap();
    let end = html.find("const sources=").unwrap();
    crate::tests::run_js(&format!(
        r#"{}
const saved=read();
if(saved.length!==512||Object.keys($setSlot).join()!=="0,1")throw Error("scope");
applyWrite(0,false);
applyWrite(1,7);
if(s0!==false||s1!==7||s511!==509)throw Error("write");
restore(saved);
if(read().some((x,i)=>x!==saved[i]))throw Error("rollback");"#,
        &html[start..end],
    ));
}
