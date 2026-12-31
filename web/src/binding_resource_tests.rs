use super::*;

#[test]
fn a_list_stays_cached_when_only_its_sibling_resource_field_changes() {
    let compiled = contract::compile(
        r#"type Catalog = { products: string[], status: string }
source load() -> Catalog:
  url "https://catalog.example/all"
component App:
  resource catalog = load() as shape Catalog
  view:
    column:
      text catalog.status
      for product in catalog.products key=product:
        text product
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let subject = plan.regions[0].subject;
    let scope = Scope::default();
    // The parent sees both fields. A visit arm that reads only products must
    // still mark the parent's single resource input as active.
    let parent = inputs(&plan, codes(&plan, None, None).0, &scope).unwrap();
    let active = version_inputs(&plan, vec![subject], &scope, Version::Resource, false).unwrap();
    assert_eq!(parent.len(), 1);
    assert!(active.values.contains(&parent[0]));
    // A scalar leaf shares the parent check instead of adding a cache entry.
    let labels = plan.bindings.iter().map(|binding| binding.expr).collect();
    assert_eq!(inputs(&plan, labels, &scope).unwrap(), parent);
    let deps = inputs(&plan, vec![subject], &scope).unwrap().join(",");
    crate::tests::run_js(&format!(
        "{EQUALITY}{}const resources=[{{value:[['a'],'open']}}];
        let visits=0;
        function list(){{return kept(1,'',[{deps}],()=>{{visits++;return resources[0].value[0]}})}}
        const first=list();
        resources[0].value=[['a'],'closed'];
        if(list()!==first||visits!==1)throw Error('revisited unchanged products');
        resources[0].value=[['b'],'closed'];
        if(list()[0]!=='b'||visits!==2)throw Error('missed a product change');",
        plain_runtime()
    ));
}

#[test]
fn a_covered_view_compares_each_resource_once() {
    let source = r#"routes nav:
  tab home "/"
  tab search "/search"
  tab saved "/saved"
  notfound
type Catalog = { products: string[], status: string, tags: string[] }
source load() -> Catalog:
  url "https://catalog.example/all"
component App:
  resource catalog = load() as shape Catalog
  state first = false
  state second = false
  action pick(name: string):
    nav = select(nav, name)
  action toggle:
    first = !first
    second = !second
  view:
    main navigationKey=`${top(nav).id}`:
      button press=pick("search"):
        text "Search"
      button press=toggle:
        text "Toggle"
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          column navigationKey=`${visit.id}`:
            if visit.name == "home":
              HOME
              for product in catalog.products key=product:
                text product
            if visit.name == "search":
              SEARCH
            if visit.name == "saved":
              SAVED
"#;
    let none = "text (first ? \"On\" : \"Off\")";
    let tags =
        "if first:\n                for tag in catalog.tags key=tag:\n                  text tag";
    let saved = "if second:\n                for product in catalog.products key=product:\n                  text product";
    for (home, search, saved, compact) in [
        (none, none, none, false),
        ("text catalog.status", none, none, false),
        (none, tags, none, false),
        (none, tags, saved, true),
    ] {
        let app = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
        write("app.json", include_str!("../../apps/hello/app.json"));
        let source = source
            .replace("HOME", home)
            .replace("SEARCH", search)
            .replace("SAVED", saved);
        write("app.contract", &source);
        let html = crate::tests::publish(app.path(), &app.path().join("site"));
        let version = html
            .split("function ")
            .find(|part| part.contains("(items,k,m") && part.contains("resources[0].value"))
            .expect("a covered view needs its version reader");
        assert_eq!(version.contains("(items,k,m,w,n,t)"), compact, "{version}");
        let (_, version) = version.split_once('(').unwrap();
        // The covered comparison reads the tail of the visible inputs.
        crate::tests::run_js(&format!(
            "const s0=true,s1=true,reply=[['a'],'open',['b']],resources=[{{value:reply}}];
            const version=function({version};
            for(const name of ['home','search','saved']){{
                const item=[[1,name]],full=version(item,'',false),narrow=version(item,'',true);
                const reads=full.filter(value=>value===reply||reply.includes(value));
                if(reads.length!==1)throw Error(name+' compares the resource '+reads.length+' times');
                if(narrow.some((value,i)=>value!==full[full.length-narrow.length+i]))
                    throw Error(name+' misaligns its covered inputs');
            }}"
        ));
    }
}

#[test]
fn a_count_of_a_reply_is_read_only_by_the_visits_that_show_it() {
    for (read, input) in [
        ("next.length", "?undefined:d0('')?.length"),
        ("next.length > 1", "?undefined:d0('')?.length>1"),
        ("next.isEmpty()", "?undefined:d0('')?.length>0"),
    ] {
        let source = include_str!("../tests/fixtures/reply-visits.contract")
            .replace(
                "  state asked",
                "  derive next = list.rows.map(id => id + 1)\n  state asked",
            )
            .replace(
                "                button press=open",
                &format!("                text `${{{read}}}`\n                button press=open"),
            );
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(
            site.files
                .values()
                .any(|file| String::from_utf8_lossy(file).contains(input)),
            "{read}"
        );
    }
}

#[test]
fn a_label_from_a_reply_is_compared_only_by_the_visits_that_show_it() {
    let source = include_str!("../tests/fixtures/reply-visits.contract")
        .replace("  rows: number[],", "  rows: number[],\n  tag: string,")
        .replace(
            "  state asked",
            "  derive code = list.tag.toLowerCase()\n  state asked",
        )
        .replace(
            "                button press=open",
            "                text (code == \"sale\" ? \"Sale\" : \"Regular\")\n                button press=open",
        );
    let (_dir, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    let site = crate::prepare(&request).unwrap_or_else(|e| panic!("{e:?}"));
    let code: String = site
        .files
        .values()
        .map(|file| String::from_utf8_lossy(file))
        .collect();
    // The detail visit shares the pane. It must not read the reply's label.
    assert!(code.contains("?undefined:d0('')"), "no visit guard");
    assert!(!code.contains(r#",\"sale\"===d0('')"#), "unguarded label");
}

#[test]
fn a_view_compares_one_reply_field_until_another_read_needs_the_record() {
    let compiled = contract::compile(
        r#"type Product = { title: string, price: number }
source lookup(category: string) -> Product:
  url "https://example.org/items/{category}"
component App:
  state category = "fruit"
  resource product = lookup(category) as shape Product
  derive label = product.title
  derive price = product.price
  derive waiting = pending(product)
  derive complete = product
  derive group = category
  derive copied = [1].map(n => product.title)
  action select:
    category = "books"
  view:
    column:
      button "Next" press=select
      for item in [1,2] key=item:
        text label
      text `${price} ${waiting} ${complete.title}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::at_arm(&plan, plan.regions[0].arms.iter().next());
    scope.flat = true;
    let view = |ids: &[usize]| {
        let codes = ids.iter().map(|&i| plan.derives[i].body).collect();
        inputs(&plan, codes, &scope).unwrap()
    };
    assert_eq!(
        view(&[0, 2]),
        ["resources[0].pending", "resources[0].value?.[0]"]
    );
    assert_eq!(view(&[0, 4]), ["resources[0].value?.[0]", "s0"]);
    assert_eq!(view(&[5]), ["resources[0].value"]);
    let both = view(&[0, 1]);
    assert_eq!(both, ["resources[0].value"]);
    let guard = vec![plan.derives[0].body];
    let members = version_inputs(&plan, guard, &scope, Version::Membership(&both), false).unwrap();
    assert_eq!(members.values, ["resources[0].value"]);
    assert_eq!(view(&[3, 0]), ["resources[0].value"]);
}

#[test]
fn keyed_caption_ignores_width_but_the_page_keeps_both_fields() {
    let compiled = contract::compile(
        r#"type Reader = { title: string, width: number }
component App:
  resource reader = exactSurface("reader") as shape Reader
  view:
    column:
      text reader.width.toString()
      for id in ["a","b"] key=id:
        row:
          text id
          text reader.title
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope::default();
    let page = inputs(&plan, codes(&plan, None, None).0, &scope).unwrap();
    let arm = plan.regions[0].arms.iter().next().unwrap();
    let row = codes(&plan, None, Some(arm)).0;
    let visible = inputs(&plan, row.clone(), &scope).unwrap();
    assert_eq!(page, ["resources[0].value"]);
    assert_eq!(visible, ["resources[0].value?.[0]"]);
    let title = plan.bindings.iter().last().unwrap().expr;
    let guard = vec![title];
    assert_eq!(inputs(&plan, guard.clone(), &scope).unwrap(), page);
    for view in [&page, &visible] {
        let members = version_inputs(
            &plan,
            guard.clone(),
            &scope,
            Version::Membership(view),
            false,
        )
        .unwrap();
        assert_eq!(&members.values, view);
    }
    let mask = version_inputs(&plan, guard, &scope, Version::Resource, false).unwrap();
    assert!(mask.values.contains(&page[0]));
    assert!(mask.values.contains(&visible[0]));
}

#[test]
fn a_list_watches_the_combined_request_status() {
    let (_temp, mut request) = crate::regressions_tests::fixture(
        r#"source load(n: number) -> string:
  url "https://example.com/item/{n}"
component App:
  resource left = load(1) as shape string else empty()
  resource right = load(2) as shape string else empty()
  derive busy = pending(left) || pending(right)
  state names = ["Apple", "Berry", "Carrot"]
  action add:
    names = names.concat(["Date"])
  view:
    column:
      button "Add" press=add
      for name in names key=name:
        column:
          text name
          text (busy ? "Checking" : "Ready")
      text (pending(right) ? "Two" : "Second done")
"#,
    );
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    let key = |site: &str| html.split_once(site).unwrap().1.split_once("],").unwrap().0;
    let (row, label) = (key("kept('n3',k,["), key("kept('n6',k,["));
    let busy = html
        .split("function ")
        .find(|body| body.starts_with("d0("))
        .unwrap();
    let counts = crate::tests::run_js(&format!(
        r#"{EQUALITY}{}
function {busy}
const v = "Apple", resources = [{{pending:true}}, {{pending:true}}];
let rows = 0, labels = 0;
const update = () => [kept('rows', '', [{row}], () => ++rows),
                      kept('labels', '', [{label}], () => ++labels)];
console.log(...update());
resources[1].pending = false;
console.log(...update());
resources[0].pending = false;
console.log(...update());
"#,
        plain_runtime()
    ));
    assert_eq!(counts, b"1 1\n1 2\n2 2\n");
}
