use super::*;
use crate::plan::Plan;

#[test]
fn seeded_tx_scalar_leaf_elision_and_cost_soundness() {
    let pad: String = (0..45).map(|i| format!("      text \"P{i}\"\n")).collect();
    let src = format!(
        concat!(
            "type Item = {{\n",
            "  id: string,\n",
            "  title: string,\n",
            "  done: bool,\n",
            "  count: number,\n",
            "  tags: string[],\n",
            "}}\n\n",
            "type Screen = {{ width: number }}\n",
            "component App\n",
            "  resource screen = exactViewport() as shape Screen\n",
            "  state selected: string = \"a\"\n",
            "  state filterText: string = \"\"\n",
            "  state activeTags: string[] = [\"x\"]\n",
            "  derive expensive = selected == \"a\" ? \"Primary\" : \"Other\"\n",
            "  state items: Item[] = [Item(id=\"a\", title=\"Alpha\", done=false, count=1, tags=[\"x\"])]\n",
            "  action pick(id: string)\n",
            "    selected = id\n",
            "  action setFilter(v: string)\n",
            "    filterText = v\n",
            "  action addItem\n",
            "    items = items.concat([Item(id=\"b\", title=\"Beta\", done=true, count=2, tags=[\"y\"])])\n",
            "  view\n",
            "    column\n",
            "{pad}",
            "      text `Width ${{screen.width}}`\n",
            "      input type=\"text\" value=filterText input=setFilter aria-label=\"Filter\"\n",
            "      button press=addItem\n",
            "        text \"Add\"\n",
            "      for item in items key=item.id\n",
            "        column\n",
            "          text item.title\n",
            "          text (item.id == selected ? \"Selected\" : \"Idle\")\n",
            "          text (item.done ? \"Done\" : \"Open\")\n",
            "          text `${{item.count + 1}}`\n",
            "          text expensive\n",
            "          text (item.tags == activeTags ? \"SameTags\" : \"DiffTags\")\n",
            "          if item.done\n",
            "            text \"StructuralDone\"\n",
            "          button press=pick(item.id)\n",
            "            text \"Pick\"\n",
        ),
        pad = pad,
    );
    let compiled = contract::compile(&src).unwrap();
    let mut plan = Plan::new(&compiled);
    crate::bindings::select_graph(&plan);
    let mut scalar_elided = 0usize;
    let mut resource_refused = 0usize;
    let mut derive_refused = 0usize;
    let mut list_eq_refused = 0usize;
    for (index, b) in plan.bindings.iter().enumerate() {
        if b.kind != exact_plan::BindingKind::Prop
            || b.id != exact_kernel_style::PropId::Text as u16
        {
            continue;
        }
        let ops = crate::active::walk(&plan, vec![b.expr]);
        let has_derive = ops.iter().any(|op| op.op == Opcode::LoadDerive);
        let has_eq = ops.iter().any(|op| op.op == Opcode::Eq);
        let is_o1 = elide_value_binding(&plan, b.expr, &Scope::default(), false).unwrap();
        if ops.iter().any(|op| op.op == Opcode::LoadResource) {
            assert!(!is_o1, "the viewport still has its own cache entry");
            resource_refused += 1;
        } else if has_derive {
            assert!(
                !is_o1,
                "LoadDerive binding must NOT be elided as O(1) scalar leaf"
            );
            // The derive already supplies the text while checking the binding's inputs.
            let scope = Scope::default();
            let mut census = crate::census::Census::default();
            let read = census.expression(&plan, b.expr, &scope, "label");
            let id = exact_plan::BindingsId(index as u32);
            let binding = |value, census: &mut crate::census::Census| {
                crate::bindings::value(&plan, b.expr, &scope, id, value, census).unwrap()
            };
            assert_eq!(binding(read.clone(), &mut census), read);
            let formatted = binding(format!("String({read})"), &mut census);
            assert!(formatted.starts_with("kept("), "{formatted}");
            census.development = true;
            let counted = binding(read, &mut census);
            assert!(counted.contains("$work.bindings++"), "{counted}");
            derive_refused += 1;
        } else if has_eq && ops.iter().any(|op| op.op == Opcode::LoadSlot) {
            let is_tags_eq = ops.iter().any(|op| {
                op.op == Opcode::Str
                    && plan
                        .strings
                        .get(op.args[0] as usize)
                        .is_some_and(|s| s == "SameTags")
            });
            if is_tags_eq {
                assert!(
                    !is_o1,
                    "composite list equality (`item.tags == activeTags`) must NOT be elided"
                );
                list_eq_refused += 1;
            } else {
                assert!(
                    is_o1,
                    "scalar equality leaf (`item.id == selected`) must elide"
                );
                scalar_elided += 1;
            }
        } else if !ops.is_empty() && is_o1 {
            scalar_elided += 1;
        }
    }
    assert!(
        scalar_elided >= 4,
        "expected >= 4 O(1) scalar leaves elided, got {scalar_elided}"
    );
    assert_eq!(resource_refused, 1);
    assert_eq!(derive_refused, 1, "expected LoadDerive leaf refused");
    assert_eq!(list_eq_refused, 1, "expected list-equality leaf refused");

    // Looking up a derive owner clones its scope. Keep one copy of the column's input script.
    plan.facts.binding_graph.set(true);
    plan.facts.release_single_session = true;
    let (_, column) = enter_row(&plan, 0, false, &Scope::default(), false).unwrap();
    let column = column.unwrap();
    let owner = column.owner(&plan, None).unwrap();
    assert!(std::ptr::eq(
        column.enclosing_kept.as_deref().unwrap(),
        owner.enclosing_kept.as_deref().unwrap(),
    ));
    // A row with the inputs of the row around it takes no entry of its own.
    let (row, inner) = enter_row(&plan, 0, false, &column, false).unwrap();
    assert!(row.is_none() && inner.is_none());

    // Only the smaller page needs separate entries for the viewport and list comparison.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"name":"Elide","app":{"id":"test.elide","name":"Elide"}}"#,
    )
    .unwrap();
    for (source, count) in [(&src, 0), (&src.replace(&pad, ""), 2)] {
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        let html = crate::tests::publish(dir.path(), &dir.path().join(format!("out{count}")));
        let numeric = html
            .split("kept(")
            .skip(1)
            .filter(|call| call.starts_with(|c: char| c.is_ascii_digit()))
            .count();
        assert_eq!(numeric, count);
    }
}

#[test]
fn shared_arithmetic_counts_toward_the_scalar_leaf_limit() {
    let source = r#"type Row = { x: number }
fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state rows = [Row(x=1)]
  view:
    column:
      for row in rows key=row.x:
        text `${score(row.x, 1)}`
        text `${score(row.x, 1) + score(row.x, 2) + score(row.x, 3)}`
"#;
    let compiled = contract::compile(source).unwrap();
    assert_eq!(compiled.functions.len(), 1);
    let plan = Plan::new(&compiled);
    let leaves: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_kernel_style::PropId::Text as u16
        })
        .map(|b| is_proven_o1_scalar_leaf(&plan, b.expr))
        .collect();
    assert_eq!(leaves, [true, false]);
}

#[test]
fn a_fixed_button_holds_its_literal_caption_in_its_own_entry() {
    // Writing the list gives this small page a binding graph. The page is too small for the
    // release specializations that leave out equal entries by themselves.
    let source = r#"component App
  state count: number = 0
  state busy: bool = false
  state rows: number[] = [1]
  action add
    count = count + 1
    busy = !busy
    rows = rows.concat([2])
  view
    column
      button press=add
        text "Fixed"
      button press=add
        text `Count ${count}`
      button press=add disabled=busy
        text "Busy"
      for row in rows key=row
        text `${row}`
"#;
    let manifest = r#"{"name":"Caption","app":{"id":"test.caption","name":"Caption"}}"#;
    // The column is node 0. Each button is followed by its caption.
    let buttons = [(1, 2), (3, 4), (5, 6)];
    for (development, own_entry) in [(false, [false, true, true]), (true, [true; 3])] {
        let (dir, built) = crate::tests::build_app(manifest, source, development);
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        let page = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        for ((button, caption), own) in buttons.into_iter().zip(own_entry) {
            let case = format!("development {development}, button n{button}");
            assert!(page.contains(&format!("kept('n{button}',")), "{case}");
            assert_eq!(page.contains(&format!("kept('n{caption}',")), own, "{case}");
            let entry = page
                .split("function ")
                .find(|body| body.contains(&format!("key:'n{button}'+k")))
                .unwrap();
            let inside = entry.contains(&format!("key:'n{caption}'+k"));
            assert_eq!(inside, !own, "{case}: {entry}");
        }
    }
}

#[test]
fn a_cached_condition_supplies_literal_choices_and_boolean_text() {
    let compiled = contract::compile(
        r##"type Product = { name: string, price: string }
fn badge(enabled: bool) -> string = enabled ? "On" : "Off"
component App:
  state products = [Product(name="Tea", price="2")]
  state count = 1
  state label = "Ready"
  derive available = count > 0
  derive total = count + 2
  derive title = label.toUpperCase()
  view:
    column width=(available ? 96 : "100%") color=(available ? none : "#123456"):
      text (available ? "Open" : "Closed")
      text badge(available)
      text (available ? label : "Closed")
      text available.toString()
      text total.toString()
      text title
      text (title + "!")
      for product in products key=product.name:
        text (available ? product.name : "Sold")
        text (available ? "" : product.price)
        text (available ? product.price : label)
        let status = badge(product.name == label)
        text status
"##,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.flat = true;
    let elides = |scope: &Scope, development| {
        plan.bindings
            .iter()
            .filter(|b| !exact_plan::bytecode::is_literal(&plan, plan.code(b.expr)))
            .map(|b| elide_value_binding(&plan, b.expr, scope, development).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(elides(&scope, false), [false; 13]);
    plan.facts.derive_cache.set(true);
    assert_eq!(elides(&Scope::default(), false), [false; 13]);
    assert_eq!(elides(&scope, true), [false; 13]);
    assert_eq!(
        elides(&scope, false),
        [true, true, true, true, false, true, true, true, false, true, true, false, false]
    );
    let mut row = Scope::at_arm(&plan, plan.derives.last().unwrap().owner);
    row.flat = true;
    row.enclosing_kept = Some("[s0,s1,items]".into());
    let code = plan.bindings.iter().last().unwrap().expr;
    assert!(elide_value_binding(&plan, code, &row, false).unwrap());
    assert!(!elide_value_binding(&plan, code, &row, true).unwrap());
}

#[test]
fn scalar_work_can_use_one_eager_derive_without_another_cache() {
    let src = r#"component App:
  state count = 1
  state names = ["Moon"]
  state unit = " kg"
  derive selected = count == 1
  derive next = count == 1 ? 2 : count
  derive saved = names
  derive inverse = 1 / count
  derive fixed = 8
  derive long = unit + unit
  view:
    column:
      text `${!selected}`
      text `${next + 2}`
      text `${count == next}`
      text `${selected ? 1 : 0}`
      text `${next + next}`
      text `${saved == names}`
      text `${inverse + 1}`
      text `${count + fixed}`
      text ("Total " + long)
      for name in names key=name:
        let code = name + unit
        text ("Item " + code)
        text (code + " remaining")
        text (code + code)
        Badge(total=names.filter(n => n == name).length)

component Badge(total: number):
  view:
    text `${total + 1}`
"#;
    let compiled = contract::compile(src).unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.release_single_session = true;
    plan.facts.derive_cache.set(true);
    let mut scope = Scope::default();
    scope.flat = true;
    let decisions = |scope: &Scope, development| {
        plan.bindings
            .iter()
            .filter(|b| b.kind == exact_plan::BindingKind::Prop)
            .map(|b| elide_value_binding(&plan, b.expr, scope, development).unwrap())
            .collect::<Vec<_>>()
    };
    // Fixed text can share the row's cached result. An inlined argument would rerun the filter.
    assert_eq!(
        decisions(&scope, false),
        [true, true, true, false, false, false, false, false, false, true, true, false, false]
    );
    assert_eq!(decisions(&scope, true), [false; 13]);
    scope.visit = Some("visit");
    assert_eq!(decisions(&scope, false), [false; 13]);
}

#[test]
fn a_row_keeps_the_record_without_caching_each_label() {
    let compiled = contract::compile(
        r#"type Product = { title: string, price: number, tags: string[] }
component App:
  state selected = ["sale"]
  view:
    column:
      for item in [Product(title="Hat", price=5, tags=["sale"])] key=item.title:
        let product = item
        text product.title
        text product.price.toString()
        text (product.tags == selected ? "Yes" : "No")
        let quote = Product(title=product.title, price=1 / product.price, tags=selected)
        text quote.price.toString()
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.flat = true;
    let fields = |dev| {
        plan.bindings
            .iter()
            .filter(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && b.id == exact_kernel_style::PropId::Text as u16
            })
            .map(|b| elide_value_binding(&plan, b.expr, &scope, dev).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(fields(false), [false; 4]);
    plan.facts.derive_cache.set(true);
    assert_eq!(fields(true), [false; 4]);
    assert_eq!(fields(false), [true, true, false, false]);
}

#[test]
fn a_viewport_elsewhere_does_not_give_a_prefix_label_its_own_cache() {
    let compiled = contract::compile(
        r#"type Screen = { width: number }
component App:
  resource screen = exactViewport() as shape Screen
  state mode = "sale"
  derive label = mode.startsWith("sa") ? "Sale" : "Open"
  action edit(text: string):
    mode = text
  view:
    column:
      text `${screen.width}`
      input aria-label="Mode" input=edit value=mode
      text label
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.enclosing_kept = Some(r#"[s0.startsWith("sa")]"#.into());
    let code = plan.derives[0].body;
    assert!(elide_value_binding(&plan, code, &scope, false).unwrap());
    assert!(!elide_value_binding(&plan, code, &scope, true).unwrap());
}

#[test]
fn row_labels_use_short_predicates_but_cache_list_comparisons() {
    let compiled = contract::compile(
        r#"type Part = { name: string, stock: number, tags: string[] }
component App:
  state show = true
  state tags = ["sale"]
  state parts = [Part(name="Spool", stock=1, tags=["sale"])]
  view:
    column:
      for part in parts key=part.name:
        let available = show && part.stock > 0
        let matched = part.tags == tags
        text (available && part.stock > 1 ? part.name : "Hold")
        text (!matched ? part.name : "Other")
        text (available && available && available ? part.name : "Hold")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.derive_cache.set(true);
    let mut scope = Scope::at_arm(&plan, plan.derives[0].owner);
    scope.flat = true;
    let elided = |development| {
        plan.bindings
            .iter()
            .filter(|b| crate::plan::decode(&plan, b.expr).unwrap()[0].op == Opcode::LoadDerive)
            .map(|b| elide_value_binding(&plan, b.expr, &scope, development).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(elided(true), [false; 3]);
    assert_eq!(elided(false), [true, false, false]);
}

#[test]
fn a_nested_label_can_keep_its_item_when_its_parent_changes() {
    let compiled = contract::compile(
        r#"type Screen = { width: number }
component App:
  resource screen = exactViewport() as shape Screen
  view:
    column:
      for group in ["red", "blue"] key=group:
        let title = group
        for item, i in ["a", "b"] key=item:
          let name = item
          text name width=screen.width
          text `#${i}`
          text title
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.release_single_session = true;
    plan.facts.binding_graph.set(true);
    plan.facts.flat_view.set(true);
    let arm = plan.derives.last().unwrap().owner;
    let mut scope = Scope::at_arm(&plan, arm);
    scope.flat = true;
    let mut census = crate::census::Census::default();
    let mut rows = Vec::new();
    for (id, _) in plan.nodes_at(None, arm) {
        let (row, _) = enter_row(&plan, id, false, &scope, false).unwrap();
        let body = format!("({{text:items[{}]}})", rows.len());
        rows.push(row_with(&plan, id, &scope, row.unwrap(), body, &mut census).unwrap());
    }
    crate::tests::run_js(&format!(
        r#"{}{}{}
const resources=[{{value:[700]}}];
const draw=(items,k='row')=>[{}];
const [name,index,title]=draw(['a',0,'red',0]);
const [same,position,next]=draw(['a',1,'blue',0]);
if(same!==name||next===title||next.text!=='blue')throw Error('parent change');
if(position===index||position.text!==1)throw Error('index change');
if(draw(['a',0,'red',0],'other')[0]===name||draw(['b',1,'blue',0])[0].text!=='b')throw Error('item change');
const old=draw(['a',0,'red',0])[0];
resources[0].value=[300];
if(draw(['a',0,'red',0])[0]===old)throw Error('viewport change');
"#,
        crate::bindings::EQUALITY,
        crate::bindings::cache_runtime(&plan, false, false, false, false),
        census.view_functions.take(),
        rows.join(",")
    ));
}

#[test]
fn a_label_in_a_single_loop_compares_its_row() {
    let compiled = contract::compile(
        r#"component App:
  state show = true
  view:
    column:
      for group in ["red", "blue"] key=group:
        let title = group
        if show:
          text title
        for item in ["a", "b"] key=item:
          let name = item
          text name
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.joined.set(true).unwrap();
    plan.facts.release_single_session = true;
    plan.facts.binding_graph.set(true);
    plan.facts.flat_view.set(true);
    let labels: Vec<_> = (0..plan.nodes.len())
        .filter(|&id| {
            plan.node(exact_plan::NodesId(id as u32)).node_type
                == exact_kernel_style::NodeType::Text as u8
        })
        .map(|id| {
            let mut scope = Scope::at_arm(&plan, plan.node(exact_plan::NodesId(id as u32)).arm);
            scope.flat = true;
            let (row, _) = enter_row(&plan, id, false, &scope, false).unwrap();
            matches!(row, Some(RowPlan::Label(_)))
        })
        .collect();
    assert_eq!(labels, [false, true]);
}
