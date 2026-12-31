use crate::expr_tests::{build, days::BUILD_ROUTE, engine};

// Halves on both sides of zero, where rounding rules differ, before and after
// the press.
pub(crate) const MATH_BUTTON: &str = r#"fn price(cents: number) -> string:
  let dollars = floor(cents / 100)
  let rest = cents % 100
  `$${dollars}.${rest < 10 ? "0" : ""}${rest}`

component App:
  state cents = 1250
  action spend:
    cents = cents - 1500
  view:
    column:
      text price(cents) testId="price"
      text `${ceil(cents / 100)} ${round(cents / 100)} ${round(-cents / 100)}` testId="rounded"
      text `${max(cents, 0)} ${min(cents, 0)}` testId="bounds"
      button "Spend" press=spend testId="run"
"#;

#[test]
fn live_number_math_publishes_with_the_runners_labels() {
    let ids = ["price", "rounded", "bounds"].map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!("{route}{MATH_BUTTON}");
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["price"], "$12.50");
        assert_eq!(labels["rounded"], "13 13 -12");
        for id in &ids {
            assert!(html.contains(&format!(">{}<", labels[id])), "{id}: {html}");
        }
        for call in [
            "Math.floor(",
            "Math.ceil(",
            "Math.round(",
            "Math.max(",
            "Math.min(",
        ] {
            assert!(html.contains(call), "{call} missing for {source}");
        }
    }
}

// A number that rounds by its binary value, letters with special case mappings, a `$&`
// replacement, an empty search over a surrogate pair, and reserved characters.
pub(crate) const TEXT_CALLS: &str = r#"component App:
  state n = 1.005
  state name = "Straße 😀, Σίσυφος"
  derive slug = name.toLowerCase().replaceAll(" ", "-")
  action edit:
    n = n * -1000.5
    name = `${name.toUpperCase()} & ${encodeURIComponent(name)}`.replaceAll(",", ";")
  view:
    column:
      text n.toFixed(2) testId="fixed"
      text formatDecimal(round(n * 1000), 2) testId="units"
      text name.toUpperCase() testId="upper"
      text slug testId="slug"
      text name.replaceAll("t", "[$&]") testId="marked"
      text name.replaceAll("", "|") testId="split"
      text encodeURIComponent(name) testId="encoded"
      button "Edit" press=edit testId="run"
"#;

pub(crate) const TEXT_CALL_LABELS: [&str; 7] = [
    "fixed", "units", "upper", "slug", "marked", "split", "encoded",
];

#[test]
fn live_text_calls_publish_with_the_runners_labels() {
    let ids = TEXT_CALL_LABELS.map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!("{route}{TEXT_CALLS}");
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["fixed"], "1.00");
        assert_eq!(labels["units"], "10.05");
        assert_eq!(labels["upper"], "STRASSE 😀, ΣΊΣΥΦΟΣ");
        assert_eq!(labels["slug"], "straße-😀,-σίσυφος");
        for id in &ids {
            assert!(html.contains(&format!(">{}<", labels[id])), "{id}: {html}");
        }
        assert_eq!(html.matches("const $fixed=").count(), 1, "{html}");
    }
    let plain = build(&TEXT_CALLS.replace("n.toFixed(2)", "n.toString()")).unwrap();
    assert!(!plain.contains("$fixed"), "{plain}");
}

/// The general script is about three times as long.
#[test]
fn a_decimal_leaves_a_page_in_the_small_script() {
    let page = |text| {
        let source = format!(
            "component App:\n  state n = 1\n  action add:\n    n = n + 1\n  view:\n    column:\n      text {text}\n      button \"Add\" press=add\n"
        );
        build(&source).unwrap().len()
    };
    assert!(page("formatDecimal(n, 2)") < page("n.toFixed(2)") + 200);
}

/// A page keeps the script it had when one of these calls sits beside something the small
/// script cannot print, and a routed page keeps its length check.
#[test]
fn text_calls_leave_the_scripts_of_other_pages_alone() {
    let count = |body: &str| {
        format!(
            "component App:\n  state word = \"a b\"\n  state n = 0\n{body}      text `${{n}}`\n"
        )
    };
    let add = "  action add(v: string):\n    n = n + 1\n    word = v\n";
    let only_n = "  action add:\n    n = n + 1\n";
    let fixed = count(&format!("{only_n}  view:\n    column:\n      button \"Add\" press=add aria-label=word.toUpperCase()\n"));
    assert!(build(&fixed).unwrap().contains("aria-label=\"A B\""));
    let derive = "  derive caption = word.toUpperCase() + word\n";
    let field = "  view:\n    column:\n      input value=word input=add aria-label=\"Word\"\n      text caption\n";
    let split = "      text word.split(\" \").length.toString()\n";
    for source in [
        count(&format!("{derive}{add}{field}{split}")),
        format!("{BUILD_ROUTE}{}", count(&format!("{derive}{add}{field}"))),
    ] {
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        assert_eq!(html.matches("67108864").count(), 1, "{html}");
    }
}

/// A derive whose text can grow refuses it at the native limit, in the turn that made it.
#[test]
fn a_derive_that_can_lengthen_text_carries_the_size_check() {
    for (call, measured) in [
        ("word.toUpperCase()", true),
        ("word.normalize(\"NFKC\")", true),
        ("foldAccents(word)", true),
        ("foldLatinAccents(word)", true),
        ("word.trim()", false),
    ] {
        for route in ["", BUILD_ROUTE] {
            let source = format!(
                "{route}component App:\n  state word = \"a b\"\n  derive caption = {call}\n  action edit(v: string):\n    word = v\n  view:\n    column:\n      input value=word input=edit aria-label=\"Word\"\n      text `Preview of your item description: ${{caption}}`\n"
            );
            let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
            assert_eq!(html.contains("limit=67108864"), measured, "{call}: {html}");
            if call == "word.trim()" {
                assert_eq!(html.matches(".trim(").count(), 1, "{html}");
            }
        }
    }
}

// Stored text can feed its own growth on the next turn. A label cannot.
#[test]
fn only_stored_text_carries_the_size_check() {
    let source = r#"component App:
  state name = "a"
  action add:
    name = "b"
  view:
    column:
      text name.toUpperCase()
      button "Add" press=add
"#;
    let label = build(source).unwrap();
    assert!(!label.contains("$concat"), "{label}");
    for (call, measured) in [
        ("name.toLowerCase()", true),
        ("name.toUpperCase()", true),
        (r#"name.replaceAll("a", "aa")"#, true),
        ("encodeURIComponent(name)", true),
        ("name.length.toFixed(2)", false),
    ] {
        let stored = build(&source.replace("\"b\"", call)).unwrap();
        let check = stored.contains("=$concat(") && stored.contains(r#","");"#);
        assert_eq!(check, measured, "{call}: {stored}");
    }
}

pub(crate) const CONSTANT_BUTTON: &str = r#"data ROWS: number = 6

component App:
  view:
    Picker(start=-1)

component Picker(start: number):
  state gap = 0.1
  state picked = start
  state left = ROWS * 2 + gap
  state label = "row".toUpperCase() + "</script>"
  state open = !true
  action pick:
    label = `${label}${picked}`
    picked = picked - 1
    left = left - 1
    open = !open
  view:
    column:
      text `${picked} ${left}` testId="math"
      text `${label} ${open ? "open" : "closed"}` testId="text"
      button "Pick" press=pick testId="run"
"#;

#[test]
fn live_state_starts_from_a_constant_expression() {
    let ids = ["math", "text"].map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!("{route}{CONSTANT_BUTTON}");
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["math"], "-1 12.1");
        assert_eq!(labels["text"], "ROW</script> closed");
        for label in labels.values() {
            let label = label.replace('<', "&lt;");
            assert!(
                html.replace("&gt;", ">").contains(&format!(">{label}<")),
                "{label}: {html}"
            );
        }
    }
}

#[test]
fn a_localized_constant_call_starts_live_state() {
    let source = r#"component App:
  state stamp = 0
  state label = `${formatNumber(1234, "decimal")} ${formatNumber(-1234, "decimal")} ${formatDay(stamp, 0, 0, "section")} ${formatDate(stamp, 0, "iso")} ${formatTime(stamp, 0, "short")}`
  action pick:
    label = "x"
  view:
    button press=pick:
      text label testId="label"
"#;
    let html = build(source).unwrap();
    let label = &engine(source, &["label".into()])["label"];
    assert!(label.starts_with("1,234 -1,234 "));
    assert!(html.contains(&format!(">{label}<")));
    use crate::expr::Helper;
    for helper in [Helper::Decimal, Helper::Day, Helper::Date, Helper::Time] {
        assert!(!html.contains(helper.source()));
    }
    let units = source.replace(
        r#"formatNumber(-1234, "decimal")"#,
        "formatDecimal(-1234, 2)",
    );
    assert!(build(&units).unwrap().contains(">1,234 -12.34 "));
}

#[test]
fn seeded_live_state_from_an_unknown_value_is_refused() {
    let from = |initial: &str| {
        build(&format!(
            r#"component App:
  state base = 4
  state n = {initial}
  action add:
    base = base + 1
    n = n + 1
  view:
    button `${{base}} ${{n}}` press=add
"#
        ))
        .unwrap_err()
    };
    for (initial, reason) in [
        ("base * 2", "needs a constant scalar initializer"),
        ("1 / 0", "needs a constant scalar initializer"),
        ("performanceNow()", "Call lowering (PerformanceNow)"),
    ] {
        let error = from(initial);
        assert!(error.contains(reason), "{initial}: {error}");
    }
}

#[test]
fn unwritten_record_and_enum_state_render_beside_live_state() {
    let source = r#"type Ticket = { title: string, done: bool }
enum Size = Small | Medium

component App:
  state ticket = Ticket(title="Fix login", done=false)
  state size = Size.Medium
  state n = 0
  derive closed = ticket with { done: true }
  action add:
    n = n + 1
  view:
    column:
      text ticket.title testId="title"
      text(closed != ticket ? "Closing changes it" : "Already closed", testId="closed")
      text(size == Size.Medium ? "Medium" : "Other", testId="size")
      button `Count ${n}` press=add testId="add"
"#;
    let html = build(source).unwrap_or_else(|e| panic!("{e}"));
    for text in ["Fix login", "Closing changes it", "Medium", "Count 0"] {
        assert!(html.contains(&format!(">{text}<")), "{text}: {html}");
    }
}

#[test]
fn matching_an_unwritten_enum_needs_no_script() {
    let html = build(
        r#"enum Size = Small | Medium
fn label(s: Size) -> string = match s { case Small => "S", case Medium => "M" }
component App:
  state size = Size.Medium
  view:
    text(label(size))
"#,
    )
    .unwrap();
    assert!(html.contains(">M<"), "{html}");
    assert!(!html.contains("<script"), "{html}");
}

#[test]
fn web_input_supplies_automatic_affinity_only_to_readers() {
    use crate::events::{admit, parameters};
    let source = r#"component App:
  state last = ""
  action moved(e: InputEvent):
    last = e.selectionAffinity
  action edit(value: string, e: InputEvent):
    last = e.selectionAffinity
  view:
    column:
      textarea aria-label="Direct" selectionchange=moved input=edit
      Editor(label="Child", onSelect=moved, onEdit=edit)
      Editor(label="Other", onSelect=moved, onEdit=edit)
      text last
component Editor(label: string, onSelect: action(InputEvent), onEdit: action(string, InputEvent)):
  view:
    column:
      input aria-label=label selectionchange=onSelect input=onEdit
"#;
    for field in ["selectionDirection", "selectionAffinity"] {
        let plan = contract::compile_at_tier(
            &source.replace("selectionAffinity", field),
            contract::ComponentTier::Frames,
        )
        .unwrap();
        assert_eq!(plan.component_use_frames.len(), 2);
        assert_eq!(plan.handlers.len(), 4);
        for handler in plan.handlers.iter() {
            let row = admit(handler.event).unwrap();
            let (args, _) = parameters(&plan, &handler, row, false, None).unwrap();
            assert_eq!(
                args.contains(",'automatic']"),
                field == "selectionAffinity",
                "{handler:?} {args}"
            );
        }
    }
}

#[test]
fn a_managed_input_adopts_the_rendered_record_field() {
    let html = build(
        r#"type Ticket = { title: string }
component App:
  state ticket = Ticket(title="Fix login")
  state edits = 0
  action edit(value: string):
    edits = edits + 1
  view:
    column:
      input(value=ticket.title, input=edit, aria-label="Title")
      text(`Edits ${edits}`)
"#,
    )
    .unwrap();
    let (markup, script) = html.split_once("<script>").unwrap();
    assert!(markup.contains(r#"value="Fix login""#), "{markup}");
    assert!(script.contains(r#""Fix login""#), "{script}");
}

#[test]
fn seeded_fixed_record_cannot_hide_a_changing_derive() {
    use crate::component_factories::component_dom;
    let html = build(
        r#"type Ticket = { title: string }
component App:
  state ticket = Ticket(title="Fix login")
  state n = 0
  derive count = n + 1
  action add:
    n = n + 1
  view:
    button(`${ticket.title} ${count}`, press=add)
"#,
    )
    .unwrap();
    assert!(html.contains(">Fix login 1<"));
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
buttons(root)[0].onclick(ev());
if (!walk(root).includes('Fix login 2')) throw Error(walk(root));
"#,
    );
}

#[test]
fn fixed_child_props_supply_markdown_and_opacity() {
    let source = format!(
        r#"{BUILD_ROUTE}component App:
  view:
    Card(label="**Row" + " A**", alpha=1 / 2)

component Card(label: string, alpha: number):
  state body = label
  state fade = alpha
  state count = 0
  action next:
    count = count + 1
  view:
    column opacity=fade:
      text body markup="markdown"
      button `Next ${{count}}` press=next
"#
    );
    let html = build(&source).unwrap();
    assert!(
        html.contains(">Row A<") && html.contains("opacity:0.5;"),
        "{html}"
    );
}

#[test]
fn checks_and_writes_before_a_choice_run_once_outside_its_arms() {
    use super::{lower, parameters, Expr, Stage};
    use crate::plan::Plan;

    let source = r#"component App:
  state a = 0
  state b = 1
  state t = ""
  derive note = t + "!" + (b > 1 ? t + "?" : "")
  action save:
    a = 12 / b
    b = (b > 1 ? (b > 5 ? 100 / b : 20 / b) : b - 3) + 30 / b
  view:
    button note press=save
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let checks = lower(&plan, plan.derives[0].body).unwrap().checks;
    assert!(matches!(
        checks.iter().map(|c| c.as_ref()).collect::<Vec<_>>()[..],
        [Expr::Fits(_), Expr::Choose(..), Expr::Fits(_)]
    ));
    let body = parameters(&plan, plan.actions[0].body, &[]).unwrap();
    assert!(matches!(
        &body.staging[..],
        [Stage::Value(..), Stage::Write(0), Stage::Branch(_, yes, no), Stage::Value(..), Stage::Write(1)]
            if matches!(&yes[..], [Stage::Branch(..), Stage::Value(..)])
                && matches!(&no[..], [Stage::Value(..)])
    ));
}

#[test]
fn only_the_default_slice_end_is_omitted() {
    let ids = ["rest", "after", "before"].map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!(
            r#"{route}component App:
  state words = "one two three"
  state from = 4
  action next:
    from = from + 4
  view:
    column:
      text words.slice(from) testId="rest"
      text words.slice(from + 1) testId="after"
      text words.slice(0, from) testId="before"
      button "Next" press=next
"#
        );
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["rest"], "two three");
        assert_eq!(labels["before"], "one ");
        for id in &ids {
            assert!(html.contains(&format!(">{}<", labels[id])), "{id}: {html}");
        }
        for call in ["$slice(s0,s1)", "$slice(s0,(s1+1))", "$slice(s0,0,s1)"] {
            assert!(html.contains(call), "{call}: {html}");
        }
    }
}

#[test]
fn a_live_literal_takes_an_exponent_where_javascript_does() {
    let html = build(
        r#"component App:
  state n = 1
  action next:
    n = n * 1e300 + 0.000000001
  view:
    button `Next ${n}` press=next
"#,
    )
    .unwrap();
    assert!(html.contains("(s0*1e+300)+1e-9"), "{html}");
}

#[test]
fn short_circuit_analysis_visits_each_operand_once() {
    use super::{lower, Expr};
    use crate::plan::Plan;

    let source = r#"component App:
  state n = 0
  state label = ""
  derive hit = (label + "!" == "!" || n == 3 || n == 5) && n > 1 && n < 5
  view:
    text (hit ? "Yes" : "No")
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let value = lower(&plan, plan.derives[0].body).unwrap().value;
    let mut reads = 0;
    value.visit(&mut |expr| reads += usize::from(matches!(expr, Expr::Slot(_))));
    assert_eq!(reads, 5);
    assert!(matches!(&*value.extent_check(None).unwrap(), Expr::Fits(_)));
    crate::tests::run_js(&format!(
        r#"for (const s1 of ["", "x"]) for (let s0 = 0; s0 <= 6; s0++)
            if (({}) !== (s0 === 3 || (s1 === "" && (s0 === 2 || s0 === 4)))) throw Error(s0);"#,
        value.js()
    ));
}

#[test]
fn witness_reuses_a_refused_input_only_at_the_same_depth() {
    let raw = contract::compile(
        r#"component App:
  derive readings = [1, 2]
  derive count = readings.length
  derive other = readings.length + 1
  view:
    text `${count} ${other}`
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let mut ctx = super::Lowering::default();
    let first = super::lower_at(&plan, plan.derives[1].body, None, 0, &mut ctx)
        .err()
        .unwrap();
    let cached = ctx.memo.get_mut(&(0, 0)).unwrap();
    assert_eq!(cached.as_ref().err(), Some(&first));
    *cached = Err("cached refusal".into());
    let other = plan.derives[2].body;
    assert_eq!(
        super::lower_at(&plan, other, None, 0, &mut ctx)
            .err()
            .as_deref(),
        Some("cached refusal")
    );
    assert_eq!(
        super::lower_at(&plan, other, None, 1, &mut ctx).err(),
        Some(first)
    );
}

#[test]
fn scroll_binding_cannot_fold_a_component_argument() {
    use exact_kernel_style::PropId;
    let raw = contract::compile_at_tier(
        r#"component App:
  view:
    column:
      Pane(offset=10)
      Pane(offset=20)
component Pane(offset: number):
  view:
    scroll height=80 scrollTop=offset:
      view height=200
"#,
        contract::ComponentTier::Frames,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let binding = plan
        .view_bindings()
        .find(|b| crate::grouped::is_prop(b, PropId::ScrollTop))
        .unwrap();
    assert!(super::lower(&plan, binding.expr).is_err());
}

#[test]
fn scroll_binding_omits_empty_offsets_and_keeps_zero() {
    use exact_kernel_style::PropId;
    let raw =
        contract::compile("component App:\n  view:\n    scroll height=80 scrollTop=0\n").unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let code = plan
        .view_bindings()
        .find(|b| crate::grouped::is_prop(b, PropId::ScrollTop))
        .unwrap()
        .expr;
    for prop in [PropId::ScrollTop, PropId::ScrollLeft] {
        let emit = |value, kept: &str| {
            crate::projection::props::expression_scoped(
                &plan,
                0,
                prop,
                code,
                value,
                "div",
                crate::projection::nodes::HTML,
                &Default::default(),
                &mut Default::default(),
                |_, _| Ok(kept.into()),
            )
            .unwrap()
        };
        assert_eq!(emit("", "wrapped()"), "...{}");
        assert_eq!(emit("0", ""), "...{}");
        assert_eq!(emit("0", "0"), format!("'{}':0", prop.name()));
    }
}

#[test]
fn labels_share_the_same_derive_only_in_the_same_script() {
    use super::{live, lower, Expr};
    let compiled = contract::compile(
        r#"component App:
  state word = "rose"
  derive name = word.toUpperCase()
  derive first = name
  derive second = name
  view:
    column:
      text first
      text second
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let [first, second] = [1, 2].map(|i| plan.derives[i].body);
    let label = |code| {
        let Expr::Function(_, inputs) = live(&plan, code, None).unwrap().value else {
            panic!("expected the uppercase call")
        };
        inputs[0].clone()
    };
    assert!(std::rc::Rc::ptr_eq(&label(first), &label(second)));
    assert!(lower(&plan, second).is_err());
}

#[test]
fn a_derive_that_prints_a_function_stays_with_its_caller() {
    let compiled = contract::compile(
        r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 1
  derive total = score(n, 5)
  derive label = total + 1
  view:
    text `${label} ${score(n, 6)} ${score(n, 7)}`
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    assert_eq!(plan.functions.len(), 1);
    super::lower(&plan, plan.derives[1].body).unwrap();
    assert!(plan.facts.scalar_derives[0].take().is_empty());
}
