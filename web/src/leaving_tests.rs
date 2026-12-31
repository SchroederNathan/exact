#[test]
fn only_a_page_with_state_in_an_element_that_leaves_holds_it() {
    let holds = |source: &str| {
        let html = crate::expr_tests::build(source).unwrap();
        html.contains("let gone;")
    };
    let build = |inside: &str, after: &str| {
        let source = format!(
            "component App:\n  state open = true\n  state draft = \"\"\n  action edit(v: string):\n    draft = v\n  action close:\n    open = false\n  view:\n    column:\n      button \"Close\" press=close\n      if open:\n        {inside}\n      text draft\n{after}"
        );
        holds(&source)
    };
    let field = "input value=draft input=edit aria-label=\"Draft\"";
    assert!(build(field, ""));
    assert!(build(
        "column height=40 overflow-y=\"scroll\":\n          text \"Long\"",
        &format!("      {field}\n")
    ));
    assert!(!build("text \"Open\"", ""));
    assert!(!build("text \"Open\"", &format!("      {field}\n")));
    assert!(build(
        "column popover=\"manual\":\n          text \"Tip\"",
        ""
    ));
    assert!(build(
        "select value=draft change=edit aria-label=\"Draft\":\n          option \"One\" value=\"one\"",
        ""
    ));
    // These rows never change.
    let fixed = format!("      for name in [\"a\", \"b\"] key=name:\n        {field}\n");
    assert!(!build("text \"Open\"", &fixed));
    let window = |row: &str, after: &str| {
        let html = crate::expr_tests::build(&format!(
            "component App:\n  state size = 90\n  state draft = \"\"\n  action edit(v: string):\n    draft = v\n  action close:\n    size = 2\n  view:\n    column:\n      button \"Close\" press=close\n      list virtualized=true estimated-item-height=40 display=\"block\" height=120 overflow-y=\"auto\":\n        for i in range(size) key=i:\n          column height=40:\n            {row}\n{after}"
        ))
        .unwrap();
        (
            html.contains("let gone;"),
            html.contains("function patchSlots("),
        )
    };
    let after = format!("      if size > 2:\n        {field}\n");
    assert_eq!(window("text \"Row\"", ""), (false, false));
    assert_eq!(window("text \"Row\"", &after), (true, false));
    assert_eq!(window(field, ""), (true, true));
}

#[test]
fn a_refused_patch_forgets_rows_only_where_a_patcher_compares_them() {
    let page = |list: &str| {
        let html = crate::expr_tests::build(&format!(
            "component App:\n  state open = true\n  state draft = \"\"\n  action edit(v: string):\n    draft = v\n  action close:\n    open = false\n  view:\n    column:\n      button \"Close\" press=close\n      if open:\n        input value=draft input=edit aria-label=\"Draft\"\n{list}"
        ))
        .unwrap();
        assert!(html.contains("let gone;"));
        let compares = html.contains("._row=") || html.contains("._rows=");
        (
            compares,
            html.contains("catch(error){for(let [node,parent]of gone)"),
        )
    };
    assert_eq!(page(""), (false, false));
    let list = "      list virtualized=true estimated-item-height=40 display=\"block\" height=120 overflow-y=\"auto\":\n        for i in range(90) key=i:\n          column height=40:\n            text \"Row\"\n";
    assert_eq!(page(list), (true, true));
}

#[test]
fn a_field_of_a_shared_component_leaves_with_its_calls() {
    let held = |calls: &str, size: &str, row: &str, note: &str| {
        let raw = contract::compile(&format!(
            "component App:\n  state open = true\n  action close:\n    open = false\n  view:\n    column:\n      button \"Close\" press=close\n{calls}      list virtualized=true listStyle=\"none\" estimated-item-height=40 height=120 overflow-y=\"auto\":\n        for i in range({size}) key=i:\n          row height=40:\n            {row}\n\ncomponent Note(name: string):\n{note}"
        ))
        .unwrap();
        assert_eq!(raw.component_defs.len(), 1);
        let held = super::held(&crate::plan::Plan::new(&raw), false);
        (held.any, held.rows)
    };
    let fixed = "      Note(name=\"a\")\n      Note(name=\"b\")\n";
    let inside = "      if open:\n        Note(name=\"a\")\n      Note(name=\"b\")\n";
    let (sized, text, call) = ("open ? 9 : 2", "text \"Row\"", "Note(name=`${i}`)");
    let field = "  view:\n    column:\n      input aria-label=name\n";
    assert_eq!(held(fixed, sized, text, field), (false, false));
    assert_eq!(held(inside, sized, text, field), (true, false));
    assert_eq!(held(fixed, sized, call, field), (true, true));
    // The arm that closes is in the body, and the list is around a call.
    let own = "  state shown = true\n  action hide:\n    shown = false\n  view:\n    column:\n      button \"Hide\" press=hide\n      if shown:\n        input aria-label=name\n";
    assert_eq!(held(fixed, "2", call, own), (true, true));
}

#[test]
fn an_option_that_leaves_a_viewport_page_retires_first() {
    let source = include_str!("../tests/commit-windows/leaving-viewport/app.contract");
    let html = crate::expr_tests::build(source).unwrap();
    assert!(html.contains("localName==='select'){viewportRetire(node);node.remove();}else "));
}

#[test]
fn a_button_in_a_fixed_arm_can_move_with_its_parent() {
    let guarded = |outer: &str| {
        let raw = contract::compile(&format!(
            "component App:\n  state open = true\n  state fixed = true\n  action close:\n    open = false\n  view:\n    column:\n      if {outer}:\n        if fixed:\n          button \"Close\" press=close\n"
        ))
        .unwrap();
        crate::press_keys::held(&crate::plan::Plan::new(&raw), false).is_some()
    };
    assert!(!guarded("fixed"));
    assert!(guarded("open"));
}

/// A leaf update patches one element through a parent that lists only it.
#[test]
fn a_held_patch_claims_only_the_children_its_parent_lists() {
    let html = crate::expr_tests::build(
        "component App:\n  state open = true\n  state draft = \"\"\n  action edit(v: string):\n    draft = v\n  action close:\n    open = false\n  view:\n    column:\n      button \"Close\" press=close\n      if open:\n        input value=draft input=edit aria-label=\"Draft\"\n      text draft\n",
    )
    .unwrap();
    let start = html.find("const old=new Map;").unwrap();
    let claim = &html[start..start + html[start..].find("let cursor=").unwrap()];
    crate::tests::run_js(&format!(
        "const gone=new Map,claim=(parent,rows)=>{{{claim}return old}};
        const child=k=>({{dataset:{{k}}}}),a=child('a'),b=child('b'),again=child('a');
        a.nextElementSibling=b;b.nextElementSibling=again;
        const rows=[{{key:'a'}}];
        if(claim({{children:[a],firstElementChild:a}},rows).get('a')!==a||gone.size)throw Error('left the listed child');
        if(claim({{children:[a,b,again],firstElementChild:a}},rows).get('a')!==a)throw Error('lost the first of two');
        const [first,second]=gone.keys();
        if(first!==b||second!==again||gone.size!==2)throw Error('kept an element without a row');"
    ));
}

#[test]
fn only_a_departure_needs_the_parent_getter() {
    crate::tests::run_js(&format!(
        r#"let gone, Node;
const stay = null{};
isLeaving({{}});
gone = new Map();
isLeaving({{}});
Node = class {{ get parentNode() {{ return this.parent }} }};
const parent = new Node();
gone.set(parent, null);
if (!isLeaving({{parent, parentNode: null}})) throw Error('hidden getter');"#,
        super::STEPS
    ));
}

#[test]
fn a_refused_patch_forgets_rows_above_a_form_with_a_parent_node_field() {
    let page = crate::expr_tests::build(
        r#"component App:
  state open = true
  state draft = ""
  action edit(v: string):
    draft = v
  action close:
    open = false
  view:
    column:
      if open:
        input value=draft input=edit submit=close aria-label="Draft"
      for i in range(3) key=i:
        text `${i} ${draft}`
"#,
    )
    .unwrap();
    let start = page
        .find("catch(error){for(let [node,parent]of gone)")
        .unwrap();
    let end = page[start..].find("throw error;}").unwrap() + "throw error;}".len();
    crate::tests::run_js(&format!(
        r#"class Node {{get parentNode(){{return this.parent}}}}
const root = new Node(), form = new Node(), field = new Node();
root._row = {{}};
form.parent = root;
field.parent = form;
// Bound the walk if it follows the field back to the form.
let reads = 0;
Object.defineProperty(form, 'parentNode', {{get(){{
  if (++reads > 1) throw Error('cycle');
  return field;
}}}});
const gone = new Map([[new Node(), form]]);
try {{
  try {{ throw 'refused'; }} {}
}} catch (error) {{
  if (error !== 'refused' || root._row !== null) throw Error('lost refusal or kept row');
}}"#,
        &page[start..start + end]
    ));
}
