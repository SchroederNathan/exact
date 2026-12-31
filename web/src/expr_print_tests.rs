use super::*;

#[test]
fn short_circuit_chains_print_each_operand_once() {
    assert_eq!(conditional("ready", "true", "false"), "ready");
    assert_eq!(conditional("ready", "allow", "false"), "(ready&&allow)");
    assert_eq!(conditional("ready", "true", "allow"), "(ready||allow)");
    let mut js = "(start)".to_owned();
    for _ in 0..6 {
        js = conditional(&js, "ready", &js);
        js = conditional(&format!("(!{js})"), "allow", &js);
    }
    assert_eq!(js.matches("start").count(), 1);
    assert_eq!(js.matches("||").count(), 6);
    assert_eq!(js.matches("&&").count(), 6);
    assert_eq!(conditional("check()", &js, &js), format!("(check(),{js})"));
}

#[test]
fn mutation_pages_compare_scalars_directly_and_lists_by_value() {
    let source = include_str!("../../apps/web-fixture/requests/scalar.contract").replace(
        "  action save:",
        r#"  state query = ""
  derive unchanged = answers == [Answer(title="First")]
  derive ready = answers.length != 0
  derive trimmed = query.trim()
  derive hits = answers.filter(a => a.title == query).length
  derive rest = answers.filter(a => a.title != trimmed).length
  action save:"#,
    );
    let compiled = contract::compile(&source).unwrap();
    let plan = Plan::new(&compiled);
    let read = |i: usize| crate::expr::expr(&plan, plan.derives[i].body).unwrap();
    assert!(read(0).contains("equal("));
    assert!(read(1).contains("!=="));
    plan.facts.derive_cache.set(true);
    assert!(read(3).contains("==="));
    assert!(read(4).contains("!=="));
}

#[test]
fn badge_ink_tests_presence_without_structural_equality() {
    let html = crate::expr_tests::build(
        r#"component App:
  state ink: string? = none
  action change:
    ink = some("low.ink")
  view:
    column:
      button "Change" press=change
      text "Fixed" color-scheme=(match some("low.ink") { case some(_) => none, case none => "dark" })
      text "Live" color-scheme=(match ink { case some(_) => none, case none => "light" })
"#,
    )
    .unwrap();
    assert!(html.contains("color-scheme:light;"));
    assert!(!html.contains("color-scheme:dark;"));
    assert!(!html.contains("const equal="));
}

#[test]
fn bounded_lists_count_each_occurrence_in_utf8_bytes() {
    let chunk = Value::str(&"é".repeat(32_768));
    let mut list = vec![
        Entry {
            value: Some(chunk),
            ..Default::default()
        };
        (MAX_VALUE_BYTES / 65_536) as usize
    ];
    assert!(bounded_list(&list));
    list.push(known(Value::str("x")).unwrap());
    assert!(!bounded_list(&list));
    list[0].value = None;
    assert!(!bounded_list(&list));
    list[0].value = Some(Value::Option(None));
    assert!(!bounded_list(&list));
}

#[test]
fn joining_a_literal_list_checks_the_result_and_keeps_dynamic_list_checks() {
    let compiled = contract::compile(
        r#"component App:
  state result = ""
  action update(v: string):
    let label = ["茶", "柿"].join(v)
    result = [label, v].join("/")
  view:
    main:
      input input=update aria-label="Separator"
      text result
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope {
        turns: true,
        ..Scope::default()
    };
    let js = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    assert!(js.contains(r#"$checkedJoin(["茶","柿"],"#), "{js}");
    assert_eq!(js.matches("$checkedJoin(").count(), 2, "{js}");
    assert_eq!(js.matches("$checkedList(").count(), 1, "{js}");
}

#[test]
fn seeded_option_matches_read_each_subject_once() {
    let compiled = contract::compile(
        r#"fn part(s: string) -> string = match s.split("/").at(0) { case some(x) => x, case none => "missing" }
component App:
  state raw = "a/b"
  derive chain = part(part(part(part(part(raw)))))
  derive nested = match raw.split("/").at(1) {
    case some(x) => match x.split(":").at(1) { case some(y) => x + y + y, case none => x },
    case none => "missing"
  }
  derive label = match raw.split("/").at(1) {
    case some(x) => x == "b" ? "short" : "long",
    case none => "missing"
  }
  action pick:
    match raw.split("/").at(1):
      some(x):
        raw = x
      none:
        raw = "missing"
  view:
    button press=pick:
      text (chain + nested + label)
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let chain = crate::expr::expr(&plan, plan.derives[0].body).unwrap();
    let nested = crate::expr::expr(&plan, plan.derives[1].body).unwrap();
    let mut scope = Scope::default();
    scope.turns = true;
    let action = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    scope.string_choices = true;
    let (label, _) = crate::expr::finite(&plan, plan.derives[2].body, &scope, &mut |v| {
        Ok(quote(v.as_str().unwrap()))
    })
    .unwrap();
    assert_eq!(chain.matches(".split(").count(), 5);
    assert_eq!(nested.matches(".split(").count(), 2);
    let probe = format!(
        r#"let reads = 0;
const at = Array.prototype.at;
Array.prototype.at = function(i) {{ reads++; return at.call(this, i); }};
for (const [s0, first, rest, count, label, picked] of [
    ["", "", "missing", 1, "missing", "missing"],
    ["a/b", "a", "b", 2, "short", "b"],
    ["a/b:c", "a", "b:ccc", 2, "long", "b:c"]
]) {{
    reads = 0;
    if ({chain} !== first || reads !== 5) throw Error("chain " + s0);
    reads = 0;
    if ({nested} !== rest || reads !== count) throw Error("nested " + s0);
    reads = 0;
    if ({label} !== label || reads !== 1) throw Error("label " + s0);
    let result;
    const write = (slot, value) => result = value;
    reads = 0;
    {action}
    if (result !== picked || reads !== 1) throw Error("pick " + s0);
}}"#
    );
    crate::tests::run_js(&probe);
}

#[test]
fn large_statement_arms_keep_the_turn_and_the_join() {
    let text = "x".repeat(16 * 1024);
    let compiled = contract::compile(&format!(
        r#"component App:
  state take = false
  state label = ""
  state end = ""
  state count = 0
  action pick:
    let first = label
    count = count + 1
    if take:
      if take:
        label = first + "{text}"
    else:
      label = "skip"
    end = take ? "yes" : first + "{text}"
  view:
    button press=pick:
      text `${{label}}${{end}}${{count}}`
"#
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let action = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    assert_eq!(action.matches("const $arm=").count(), 1);
    assert!(!action.contains("else{}"));
    crate::tests::run_js(&format!(
        r#"const finite = n => n, s1 = "first", s3 = 4, text = s1 + "x".repeat(16384);
for (const s0 of [false, true]) {{
    const writes = [], write = (slot, value) => writes.push([slot, value]);
    const run = $concat => {{ {action} }};
    try {{
        run(() => {{ throw Error("refused"); }});
        throw Error("missing refusal");
    }} catch (e) {{
        if (e.message !== "refused" || writes.length) throw e;
    }}
    run((a, b) => a + b);
    const expected = [[3, 5], [1, s0 ? text : "skip"], [2, s0 ? "yes" : text]];
    if (JSON.stringify(writes) !== JSON.stringify(expected)) throw Error("wrong writes");
}}"#
    ));
}

#[test]
fn an_actions_arguments_are_bound_in_one_declaration() {
    let html = crate::expr_tests::build(
        r#"source save() -> string:
  url "https://expr.example/save"
  method "POST"
component App:
  state first = "a"
  state seen = ""
  derive joined = first + "!"
  mutation saved as shape string
  action edit(value: string):
    first = value
  action pick(left: string, right: string):
    seen = left + right
  action submit:
    send saved = save()
  view:
    column:
      input value=first input=edit aria-label="First"
      button "Pick" press=pick(first, joined)
      button "Save" press=submit
      text seen
"#,
    )
    .unwrap();
    let values = html
        .split("const p0=")
        .skip(1)
        .filter_map(|rest| rest.split_once(';'))
        .map(|(values, _)| values)
        .find(|values| values.contains(",p1="))
        .expect("both arguments in one declaration");
    assert!(!values.contains("=>"), "{values}");
}

#[test]
fn a_checked_choice_runs_only_the_selected_initializer_before_writing() {
    let compiled = contract::compile(
        r#"component App:
  state name = "item"
  state first = true
  state names: string[] = []
  action tag:
    names = first ? names.map(w => w + "!") : names.map(w => w + "?")
  action choose:
    name = (names.at(0) ?? (name + "!")).trim()
  action pick:
    name = first ? name + "!" + "é" : (name + "?").trim()
  action repeat:
    name = first ? (name + name) + "!" : (name + name) + "?"
  view:
    column:
      button "Repeat" press=repeat
      button "Choose" press=choose
      button press=pick:
        text name
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let [tag, choose, pick, repeat] =
        [0, 1, 2, 3].map(|i| crate::expr::lower(&plan, plan.actions[i].body, &scope).unwrap());
    assert!(tag.contains("?s2.map("), "{tag}");
    assert!(choose.contains("??$concat("), "{choose}");
    assert_eq!(pick.matches("var ").count(), 1, "{pick}");
    assert_eq!(repeat.matches("$concat(").count(), 3, "{repeat}");
    crate::tests::run_js(&format!(
        r#"for (const first of [true, false]) {{
    let s1 = first;
    const s0 = " item", trace = [];
    let $concat = (a,b) => {{ trace.push(b); return a+b; }};
    const write = (id, value) => trace.push(value);
    let s2 = s1 ? [""] : [];
    {choose}
    if (JSON.stringify(trace) !== JSON.stringify(s1 ? [""] : ["!", "item!"])) throw Error(trace);
    trace.length = 0;
    {pick}
    if (trace.join() !== (s1 ? "!,é, item!é" : "?,item?")) throw Error(trace);
    if (first) {{
        const join = $concat;
        for (const stop of ["!", "é"]) {{
            trace.length = 0;
            $concat = (a,b) => {{ if (b === stop) throw Error(b); return a+b; }};
            let refusal;
            try {{ {pick} }} catch (error) {{ refusal = error.message; }}
            if (refusal !== stop || trace.length) throw Error("wrote before both checks");
        }}
        $concat = join;
    }}
    trace.length = 0;
    s2 = ["a", "b"];
    {tag}
    if (trace.join() !== (s1 ? "!,!,a!,b!" : "?,?,a?,b?")) throw Error(trace);
    trace.length = 0;
    $concat = (a,b) => {{ s1 = !s1; trace.push(b); return a+b; }};
    {{ {repeat} }}
    if (trace.join() !== (first ? " item,!, item item!" : " item,?, item item?")) throw Error(trace);
}}"#
    ));
}

#[test]
fn nested_choices_keep_their_results_until_the_writes_run() {
    let compiled = contract::compile(
        r#"component App:
  state price = 12
  state total = 0
  state first = true
  state second = false
  state label = ""
  action adjust:
    let old = price
    price = first ? (second ? old / 3 + 1 : old / 6 + 1) : old / 2
    total = second ? old / 4 : (first ? old / 3 : old / 6)
    label = label + "!"
  view:
    button press=adjust:
      text `${price}:${total}:${label}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let mut scope = Scope::default();
    scope.turns = true;
    let body = crate::expr::lower(&plan, plan.actions[0].body, &scope).unwrap();
    assert!(!body.contains("$stores"), "{body}");
    // One declaration per outer choice, plus one for the label.
    assert_eq!(body.matches("var ").count(), 3, "{body}");
    crate::tests::run_js(&format!(
        r#""use strict";
const s0 = 12, s4 = "", finite = x => x;
for (const s2 of [true, false]) for (const s3 of [true, false]) {{
    const writes = [], write = (slot, value) => writes.push([slot, value]);
    const run = $concat => {{ {body} }};
    try {{
        run(() => {{ throw Error("stop"); }});
        throw Error("missing refusal");
    }} catch (e) {{
        if (e.message !== "stop" || writes.length) throw e;
    }}
    run((a,b) => a+b);
    const expected = [[0, s2 ? (s3 ? 5 : 3) : 6], [1, s3 ? 3 : (s2 ? 4 : 2)], [4, "!"]];
    if (JSON.stringify(writes) !== JSON.stringify(expected)) throw Error(writes);
}}"#
    ));
}

#[test]
fn record_projection_copies_only_the_result_fields() {
    let fields = |n: usize, value: &dyn Fn(usize) -> String| {
        (0..n).map(value).collect::<Vec<_>>().join(", ")
    };
    let ty = |n| fields(n, &|i| format!("f{i}: number"));
    let values = fields(25, &|i| format!("f{i}={i}"));
    // The result has one field less than its source.
    for (changed, copy) in [(true, "$ru(s1,24,0,"), (false, "s1.slice(0,24)")] {
        let source = format!(
            "type Wide = {{ {} }}
type Narrow = {{ {} }}
component App:
  state other = Wide({values})
  state w = Wide({values})
  derive a = Narrow({})
  view:
    text `${{a.f2}} ${{other.f1}}`
",
            ty(25),
            ty(24),
            fields(24, &|i| match i {
                0 if changed => "f0=other.f0".into(),
                2 if changed => "f2=99".into(),
                _ => format!("f{i}=w.f{i}"),
            })
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let scope = Scope {
            shares_fns: true,
            ..Scope::default()
        };
        let js = crate::expr::lower(&plan, plan.derives[0].body, &scope).unwrap();
        assert!(js.starts_with(copy), "{js}");
        assert_eq!(Helper::RecordUpdate.needed(&plan), changed);
        let helper = Helper::RecordUpdate.source();
        let (first, third) = if changed { (42, 99) } else { (0, 2) };
        crate::tests::run_js(&format!(
            "{helper}
const s0=[42],s1=Object.freeze(Array.from({{length:25}},(_,i)=>i)),result={js};
if(result.length!==24 || result.some((v,i)=>v!==(i===0?{first}:i===2?{third}:i))) throw Error(result);"
        ));
    }
}

#[test]
fn a_fixed_boolean_outcome_still_evaluates_its_guard() {
    let compiled = contract::compile(
        r#"component App:
  state ready = false
  derive first = (ready && false) ? "hidden" : "closed"
  derive second = (ready || true) ? "open" : "hidden"
  derive nested = (ready ? (ready && false) : false) ? "hidden" : "closed"
  derive live = ready ? "open" : "closed"
  view:
    text (first + second + nested + live)
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let read = |i: usize| crate::expr::expr(&plan, plan.derives[i].body).unwrap();
    for (i, label, reads) in [(0, "closed", 1), (1, "open", 1), (2, "closed", 2)] {
        let js = read(i);
        assert!(js.contains(label) && !js.contains("hidden"), "{js}");
        assert_eq!(js.matches("s0").count(), reads, "{js}");
    }
    let js = read(3);
    assert!(js.contains("open") && js.contains("closed"), "{js}");
}

thread_local! {
    pub(super) static PRINTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn inline_reads_share_printing_and_keep_every_use() {
    let compiled = contract::compile(
        r#"component App:
  state n = 1
  derive base = n > 3
  derive left = base ? 1 : 0
  derive right = base ? 4 : 3
  derive total = left < right
  derive visible = !total
  view:
    text (visible ? "Current" : "Past")
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let code = plan.derives[4].body;
    PRINTS.set(0);
    let js = crate::expr::expr(&plan, code).unwrap();
    assert_eq!(PRINTS.get(), 4);
    assert_eq!(js.matches("s0").count(), 2, "{js}");
    PRINTS.set(0);
    let (expanded, errors) = crate::expr::collect(&plan, code, &Scope::default());
    assert_eq!(PRINTS.get(), 5);
    assert!(errors.is_empty());
    assert_eq!(expanded, js);
}

#[test]
fn menu_target_lookup_leaves_unrelated_row_conditions_shared() {
    let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_mounted_references":true}"#;
    // Each step reads the previous step twice. The prefix rules out a
    // reserved ID but leaves "sort" possible until the condition is checked.
    let depth = 8;
    let mut source = String::from(
        "component App:
  state active = true
  state reverse = false
  derive g0 = active && !reverse
",
    );
    for i in 1..=depth {
        source += &format!(
            "  derive g{i} = reverse ? (g{0} && active) : (g{0} || !active)\n",
            i - 1
        );
    }
    source += &format!(
        r#"  action handle(key: string):
    reverse = key == "x"
  action flip:
    active = !active
  view:
    column:
      button "Sort" popovertarget="sort" keyup=handle
      column id="sort" role="menu" popover="auto":
        button "Name" role="menuitem" press=flip
        button "Date" role="menuitem" press=flip
      for item in ["a", "b"] key=item:
        text "Choice" id=("s" + (g{depth} ? "ale-" : "tock-") + item)
"#
    );
    PRINTS.set(0);
    let (dir, result) = crate::tests::build_app(manifest, &source, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
    assert!(html.contains(r#" data-exact-keyup="""#));
    let prints = PRINTS.get();
    eprintln!("{prints} inline expansions");
    assert!(prints <= 2 * (depth + 1), "{prints} inline expansions");
}
