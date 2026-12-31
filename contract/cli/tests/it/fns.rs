//! Contract functions share repeated arithmetic and otherwise expand inline (LLP 1017 P5).

use crate::exact_runner::Kernel;
use crate::exact_runner::{DataError, DataSource, Runner};
use exact_core_plan::BindingKey;
use exact_kernel_style::PropValue;
use exact_plan::{Opcode, Value};
use std::path::Path;

#[derive(Default)]
struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

fn corpus(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../corpus")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_fn_is_a_pure_expression_over_its_parameters_expanded_where_called() {
    let plan = contract::compile(&corpus("fn.contract")).unwrap();
    let plan = contract::bake(plan, NoData).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.derive("price"), Some(&Value::str("$12")));
    assert_eq!(r.derive("label"), Some(&Value::str("yes")));
    r.act("flip", vec![]).unwrap();
    assert_eq!(r.derive("label"), Some(&Value::str("no")));
    r.act("bump", vec![]).unwrap();
    assert_eq!(r.slot("cents"), Some(&Value::Number(5000.0)));
    assert_eq!(r.derive("price"), Some(&Value::str("$50")));
    let k = r.kernel();
    let key = k.find_by_test_id("quad")[0];
    let text = k
        .node_by_key(key)
        .unwrap()
        .props
        .iter()
        .find_map(|(id, v)| match v {
            PropValue::Str(s) if id.name() == "text" => Some(s.to_string()),
            _ => None,
        });
    assert_eq!(text.as_deref(), Some("12"));
}

#[test]
fn a_fn_sees_only_its_parameters_and_is_typed_like_a_roster_call() {
    let src = "fn f(n: number) -> number = n + cents\ncomponent A:\n  state cents = 1\n  view:\n    text `${f(1)}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-unknown-name", "{e}");
    let src = "fn f(n: number) -> number = n\ncomponent A:\n  view:\n    text `${f(\"a\")}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-argument", "{e}");
    let src = "fn f(n: number) -> number = n\ncomponent A:\n  view:\n    text `${f(1, 2)}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-arity", "{e}");
}

#[test]
fn scoped_actions_and_action_props_keep_their_names_when_the_roster_grows() {
    // @ref LLP 1038 D3 — `open` already names actions in the shipped readers.
    let plan = contract::compile(
        r#"component App
  state selected = ""
  action open(value: string)
    selected = value
  view
    column
      button "Direct" testId="direct" press=open("direct")
      Row(open=open)
component Row
  props
    open: action
  view
    button "Prop" testId="prop" press=open("prop")
"#,
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for id in ["direct", "prop"] {
        let key = r.kernel().find_by_test_id(id)[0];
        let view = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(view, crate::exact_runner::Event::Press).unwrap();
        assert_eq!(r.slot("selected"), Some(&Value::str(id)));
    }
}

/// A call that fails to type against an action or `fn` named like a
/// standard function says the name is the app's (an action `sortBy(key)`
/// beside a `derive` calling the standard `sortBy`).
#[test]
fn a_refused_call_of_a_name_that_shadows_a_standard_function_says_so() {
    let shadowed = |src: &str, id: &str, line: u32, kind: &str| {
        let e = contract::compile(src).unwrap_err();
        assert_eq!(e.id, id, "{e}");
        let note = format!(
            "`sortBy` here is your {kind} at line {line}, which shadows the standard function `sortBy`"
        );
        assert!(e.message.contains(&note), "{e}");
    };
    let rows = "type Row = {\n  n: number,\n}\n";
    let action = format!(
        "{rows}component App\n  state rows = [Row(n=1)]\n  state key = \"\"\n  derive sorted = sortBy(rows, r => r.n, \"desc\")\n  action sortBy(k: string)\n    key = k\n  view\n    text `${{sorted.length}}`\n"
    );
    shadowed(&action, "type-arity", 8, "action");
    let action = action.replace("sortBy(rows, r => r.n, \"desc\")", "sortBy(1)");
    shadowed(&action, "type-argument", 8, "action");
    let fun = format!(
        "{rows}fn sortBy(k: string) -> string = k\ncomponent App\n  state rows = [Row(n=1)]\n  view\n    text `${{sortBy(rows, r => r.n).length}}`\n"
    );
    shadowed(&fun, "type-arity", 4, "`fn`");
    // Another component's string prop of the name is no part of it.
    let other = "component Row\n  props\n    sortBy: string\n  view\n    text sortBy\n";
    shadowed(&format!("{fun}{other}"), "type-arity", 4, "`fn`");
    // A child's action, lifted into the root as `sortBy#1`, is found under its own name.
    let lifted = "component App\n  view\n    Used()\ncomponent Used\n  state n = 0\n  action sortBy(k: number)\n    n = k\n  view\n    Child(sortBy=sortBy)\ncomponent Child\n  props\n    sortBy: action\n  view\n    button \"x\" press=sortBy(\"wrong\")\n";
    shadowed(lifted, "type-argument", 6, "action");
    // With a second component declaring the name, which one it is goes unsaid.
    let twice = format!("{lifted}component AAA\n  state m = 0\n  action sortBy(k: number)\n    m = k\n  view\n    text \"a\"\n");
    let e = contract::compile(&twice).unwrap_err();
    assert_eq!(e.id, "type-argument", "{e}");
    assert!(!e.message.contains("here is your"), "{e}");
    // A name that shadows nothing says nothing more.
    let e = contract::compile(&action.replace("sortBy", "pick")).unwrap_err();
    assert!(!e.message.contains("shadows"), "{e}");
}

/// LLP 1088 D4 reads an initializer's call targets as `infer` resolves them: a roster call or
/// a file `fn` that shares a state's name is not that state, and a state named like the
/// roster call it starts from compiles. An action called there is still refused.
#[test]
fn an_initializer_calls_the_roster_and_fns_not_states_of_that_name() {
    for src in [
        "component App\n  state length = \"abc\".length\n  view\n    text `${length}`\n",
        "fn twice(n: number) -> number = n * 2\ncomponent App:\n  state twice = twice(2)\n  view:\n    text `${twice}`\n",
        "fn twice(n: number) -> number = n * 2\ncomponent App:\n  state n = twice(2)\n  state twice = 1\n  view:\n    text `${n} ${twice}`\n",
    ] {
        if let Err(e) = contract::compile(src) {
            panic!("{src}\n{} {}", e.id, e.message);
        }
    }
    let e = contract::compile(
        "component App\n  state n = go()\n  action go\n    n = 1\n  view\n    text `${n}`\n",
    )
    .unwrap_err();
    assert_eq!(e.id, "type-initializer-scope", "{}", e.message);
}

#[test]
fn fn_dag_expansion_is_bounded_and_refused_promptly() {
    let mut distinct = String::from("fn f0(x: number) -> number = x\n");
    let mut conditional = String::from("fn f0(x: number) -> number = x\n");
    for i in 1..=20 {
        let p = i - 1;
        distinct.push_str(&format!(
            "fn f{i}(x: number) -> number = f{p}(x) + f{p}(x + 1) + f{p}(x + 2)\n"
        ));
        conditional.push_str(&format!(
            "fn f{i}(x: number) -> number = (x > 0 ? f{p}(x) : 0) + (x > 0 ? f{p}(x) : 0) + (x > 0 ? f{p}(x) : 0)\n"
        ));
    }
    only_first_assert_exceeds_limit(&distinct, 8, "lower-fn-size");
    let tail = "component App\n  view\n    text `${f20(0)}`\n";
    for src in [format!("{distinct}{tail}"), format!("{conditional}{tail}")] {
        let started = std::time::Instant::now();
        let e = contract::compile(&src).unwrap_err();
        assert_eq!(e.id, "lower-fn-size", "{e}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}

#[test]
fn app_functions_shadow_authored_calls_only() {
    let plan = contract::compile(
        r#"routes nav:
  home "/"
  item "/item/:id/:n" ?q: string

fn encodeURIComponent(s: string) -> string = "wrong"
fn encodeRouteSegment(s: string) -> string = "[" + s + "]"
fn toString(n: number) -> string = "N"

component App:
  state id = "a b"
  state v = 3
  state m = 10
  view:
    column:
      text path("item", id, v) testId="path"
      text path("item", id, v, q=id) testId="query"
      text encodeRouteSegment(id) testId="own"
      text toString(v) testId="number"
      progress aria-label="Progress" value=v max=m testId="progress"
      text "Level" aria-label="Level" role="slider" aria-valuenow=v testId="slider"
"#,
    )
    .unwrap();
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for (id, name, expected) in [
        ("path", "text", "/item/a%20b/3"),
        ("query", "text", "/item/a%20b/3?q=a%20b"),
        ("own", "text", "[a b]"),
        ("number", "text", "N"),
        ("progress", "value", "3"),
        ("progress", "max", "10"),
        ("slider", "accessibilityValueNow", "3"),
    ] {
        let key = r.kernel().find_by_test_id(id)[0];
        let node = r.kernel().node_by_key(key).unwrap();
        let actual = node.props.iter().find_map(|(p, v)| match v {
            PropValue::Str(s) if p.name() == name => Some(s.as_str()),
            _ => None,
        });
        assert_eq!(actual, Some(expected), "{id} {name}");
    }
}

#[test]
fn a_static_path_compiles_to_the_same_code_as_its_literal() {
    let source = r#"routes nav:
  home "/"
  about "/about/company"
component App:
  view:
    text path("about")
"#;
    let literal = source.replace(r#"path("about")"#, r#"("/about/company")"#);
    let path = contract::compile(source).unwrap();
    let direct = contract::compile(&literal).unwrap();
    assert_eq!(path.code, direct.code);
}

fn run_forwarded(source: &str, bindings: usize) -> Runner<NoData> {
    use Opcode;
    let plan = contract::compile(source).unwrap();
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let ops: Vec<_> = crate::exact_runner::vm::instructions(plan.code(plan.actions[0].body))
        .map(|i| i.unwrap().op)
        .collect();
    let count = |op| ops.iter().filter(|&&o| o == op).count();
    assert_eq!(count(Opcode::BindLocal), bindings, "{ops:?}");
    assert_eq!(count(Opcode::DropLocal), bindings);

    let mut runner = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    runner.act("run", vec![]).unwrap();
    runner
}

#[test]
fn forwarded_arguments_share_only_live_unconverted_locals() {
    let source = r#"fn mix(x: number, y: number, z: number) -> number = x * 100 + y * 10 + z
fn outer(x: number, y: number) -> number = mix(y, x + 1, y) + x
component App:
  state a = 2
  state b = 7
  state result = 0
  action run:
    result = outer(a, b)
  view:
    text `${result}`
"#;
    let runner = run_forwarded(source, 3);
    assert_eq!(runner.slot("result"), Some(&Value::Number(739.0)));
}

#[test]
fn forwarded_callback_arguments_keep_their_index_and_value() {
    let source = r#"fn tag(value: number, pos: number) -> string = `${pos}-${value}`
component App:
  state values = [42, 21, 13]
  state label = ""
  action run:
    label = values.map((value, i) => tag(value, i)).join(",")
  view:
    text label
"#;
    let runner = run_forwarded(source, 0);
    assert_eq!(runner.slot("label"), Some(&Value::str("0-42,1-21,2-13")));
}

#[test]
fn forwarded_ids_still_convert_at_the_parameter_boundary() {
    let source = r#"type Item = { id: Id<Item, number> }
fn print(id: Id<Item, string>) -> string = formatId(id)
fn forward(id: Id<Item, number>) -> string = print(id)
component App:
  state key: Id<Item, number> = parseId<Item, number>(41)
  state label = ""
  action run:
    label = forward(key)
  view:
    text label
"#;
    let runner = run_forwarded(source, 2);
    assert_eq!(runner.slot("label"), Some(&Value::str("41")));
}

fn boot(plan: exact_plan::Plan) -> Runner<NoData> {
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

/// A helper repeated across actions is one body in the plan. A `fn` that
/// calls another, or reads anything but numbers, still expands inline.
#[test]
fn only_an_arithmetic_fn_is_compiled_once() {
    let calls: String = (0..8)
        .map(|i| format!("  action a{i}:\n    n = score(n, {i})\n"))
        .collect();
    let source = format!(
        "fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7\nfn nested(x: number) -> number = score(x, 1)\nfn sign(x: number) -> string = x > 0 ? \"+\" : \"-\"\ncomponent App:\n  state n = 1\n  state s = \"\"\n{calls}  action b:\n    s = sign(n)\n    n = nested(n)\n  view:\n    text `${{n}} ${{s}}`\n"
    );
    let plan = contract::compile(&source).unwrap();
    let [score] = plan.functions.as_slice() else {
        panic!("one compiled body: {:?}", plan.functions)
    };
    assert_eq!(score.arity, 2);
    let mut runner = boot(plan);
    for action in ["a3", "a5", "b"] {
        runner.act(action, vec![]).unwrap();
    }
    assert_eq!(runner.slot("n"), Some(&Value::Number(80367.0)));
    assert_eq!(runner.slot("s"), Some(&Value::str("+")));
}

fn for_target(target: &str, source: &str) -> exact_plan::Plan {
    let path = super::control_roles::app("", "", source);
    match contract::compile_path_ported_for_target(&path, target).unwrap() {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        contract::PortCompiled::Collection(_) => panic!("no collection was declared"),
    }
}

/// `fn`s over text, records, lists and options, each repeated often enough to share.
/// `deep` calls two others, and `label` leaves text, so it stays where it is called.
fn general_source() -> String {
    let arms: Vec<_> = (0..40)
        .map(|i| {
            format!(
                "(kind.toLowerCase() == \"k{i}\" && tier != \"t{}\" ? amount * {i} : {i})",
                i % 7
            )
        })
        .collect();
    let arms = arms.join(" + ");
    let calls: String = (0..8)
        .map(|i| {
            format!(
                "  action a{i}(row: Row):\n    n = deep(\"K{i}\", row, tags) ? weight(\"K{i}\", tier, n) % 97 : n + {i}\n    seen = range(4).map(x => weight(`k${{x + {i}}}`, tier, x)).join(\",\")\n    s = label(row, tier)\n"
            )
        })
        .collect();
    format!(
        r#"type Row = {{ kind: string, size: number, note: option<string> }}
fn weight(kind: string, tier: string, amount: number) -> number = {arms}
fn tagged(row: Row, tags: string[]) -> bool = (match row.note {{ case some(t) => tags.includes(t), case none => false }}) || row.size > 3 || row.kind.startsWith("z")
fn deep(kind: string, row: Row, tags: string[]) -> bool = tagged(row, tags) && ({arms_of_row}) > 900
fn label(row: Row, tier: string) -> string = weight(row.kind, tier, row.size) > 800 ? "large" : "small"
component App:
  state n = 1
  state s = ""
  state seen = ""
  state tier = "t1"
  state tags = ["x", "y"]
  derive first = weight("k3", tier, n)
  action next:
    tier = tier == "t1" ? "t2" : "t1"
{calls}  view:
    column:
      text `${{n}} ${{s}} ${{seen}} ${{first}}`
      if deep("k5", Row(kind="k5", size=n, note=none), tags):
        text "deep" testId="deep"
"#,
        arms_of_row = arms
            .replace("amount", "row.size")
            .replace("tier", "row.kind"),
    )
}

#[test]
fn a_native_plan_runs_a_large_repeated_fn_from_one_body() {
    let source = general_source();
    assert!(contract::compile(&source).unwrap().functions.is_empty());
    let inline = for_target("web", &source);
    assert!(inline.functions.is_empty());
    let shared = for_target("ios", &source);
    let forms: Vec<_> = shared
        .functions
        .iter()
        .map(|f| (f.form(), f.arity))
        .collect();
    use exact_plan::FunctionForm::{Bool, Number};
    assert_eq!(forms.len(), 2, "{forms:?}");
    assert!(forms.contains(&(Number, 3)) && forms.contains(&(Bool, 3)));
    let (before, after) = (inline.encode().len(), shared.encode().len());
    assert!(after * 4 < before, "{before} to {after} bytes");

    let (mut inline, mut shared) = (boot(inline), boot(shared));
    let row = |kind: &str, size: f64, note| {
        Value::record(vec![Value::str(kind), Value::Number(size), note])
    };
    let mut results = std::collections::BTreeSet::new();
    for i in 0..24 {
        let note = match i % 3 {
            0 => Value::NONE,
            1 => Value::some(Value::str("x")),
            _ => Value::some(Value::str("absent")),
        };
        let row = row(&format!("k{i}"), f64::from(i % 5), note);
        for runner in [&mut inline, &mut shared] {
            runner
                .act(&format!("a{}", i % 8), vec![row.clone()])
                .unwrap();
            if i % 4 == 3 {
                runner.act("next", vec![]).unwrap();
            }
        }
        for slot in ["n", "s", "seen"] {
            assert_eq!(inline.slot(slot), shared.slot(slot), "{slot} after {i}");
        }
        assert_eq!(inline.derive("first"), shared.derive("first"));
        let shown = |r: &Runner<NoData>| format!("{:?}", r.kernel().find_by_test_id("deep"));
        assert_eq!(shown(&inline), shown(&shared), "{i}");
        results.insert(format!("{:?}", inline.slot("n")));
    }
    assert!(results.len() > 8, "{results:?}");
}

/// A `fn` of one number long enough that three calls are worth one body.
fn long_fn(name: &str, rest: &str) -> String {
    let arms: Vec<_> = (0..80).map(|i| format!("(x == {i} ? {i} : 0)")).collect();
    format!(
        "fn {name}(x: number) -> number = {} + {rest}\n",
        arms.join(" + ")
    )
}

/// A call of a body that an earlier action compiled costs what its expansion costs.
#[test]
fn calls_of_shared_bodies_keep_the_limits_of_their_expansion() {
    let app = |fns: &str, height: usize| {
        let mut source = fns.to_owned() + "component App:\n  state n = 2\n";
        for i in 0..=height {
            source += &format!("  action a{i}:\n    n = f{i}(n) + f{i}(n + 1) + f{i}(n + 2)\n");
        }
        source + "  view:\n    text `${n}`\n"
    };
    let compile = |source: &str| {
        let path = super::control_roles::app("", "", source);
        contract::compile_path_ported_for_target(&path, "ios").map_err(|mut e| e.remove(0))
    };
    let mut deep = long_fn("f0", "x");
    let mut wide = "fn f0(x: number) -> number = x\n".to_owned();
    for i in 1..=33 {
        let callee = format!("f{}(x)", i - 1);
        deep += &long_fn(&format!("f{i}"), &callee);
        wide += &format!("fn f{i}(x: number) -> number = {callee} + f{}(-x)\n", i - 1);
    }
    // `f32` is the 33rd `fn` inside another, and `f11` expands to 4,095 calls.
    for (fns, last, limit, names) in [
        (&deep, 32, "lower-fn-depth", "more than 32 deep"),
        (&wide, 11, "lower-fn-size", "past 4096 calls"),
    ] {
        let contract::PortCompiled::Ordinary(plan, _) = compile(&app(fns, last)).unwrap() else {
            panic!("no collection was declared")
        };
        assert!(plan.functions.len() > last / 2, "{limit}");
        let mut runner = boot(plan);
        runner.act(&format!("a{last}"), vec![]).unwrap();
        let refused = compile(&app(fns, last + 1)).err().expect(limit);
        assert_eq!(refused.id, limit, "{refused}");
        assert!(refused.message.contains(names), "{refused}");
    }
}

/// Admission reads the instructions of a style and of an attribute, so a call there is written
/// out. The other places call the one body, and the scenes agree.
#[test]
fn a_style_keeps_the_call_that_other_places_share() {
    let arms: Vec<_> = (0..80).map(|i| format!("kind == \"k{i}\"")).collect();
    let arms: Vec<_> = (arms
        .chunks(20)
        .map(|arms| format!("({})", arms.join(" || "))))
    .collect();
    let arms = arms.join(" || ");
    let source = format!(
        r#"fn hot(kind: string, on: bool) -> bool = on && ({arms} || kind == "k")
fn wide(kind: string, on: bool) -> number = hot(kind, on) && ({arms}) ? 40 : 20
component App:
  state kind = "k1"
  state on = true
  derive open = hot(kind, on)
  action flip:
    on = !on
  action next:
    kind = hot(kind, true) && kind == "k1" ? "k" : "z"
  view:
    column width=wide(kind, on) border-width=(hot(kind, on) ? 2 : 1):
      column display=(open ? "flex" : "none") height=wide(kind, on)
      text "b" aria-hidden=hot(kind, on)
      text "a" filter=(hot(kind, on) ? "blur(2px)" : "none") opacity=(wide(kind, on) / 40)
      text `${{wide(kind, on)}}`
      text `${{wide(kind, on) + 1}}`
      if hot(kind, on):
        text "shown"
      Card(open=hot(kind, on), size=wide(kind, on))
      Card(open=hot(kind, !on), size=wide(kind, !on))
component Card(open: bool, size: number):
  view:
    column width=size opacity=(open ? 1 : 0.5)
"#
    );
    let shared = for_target("ios", &source);
    assert_eq!(shared.functions.len(), 2);
    let calls = |code| {
        exact_plan::bytecode::instructions(&shared.code_at(code))
            .any(|op| op.unwrap().op == Opcode::CallFn)
    };
    let (text, other): (Vec<_>, Vec<_>) =
        (shared.bindings.iter()).partition(|b| b.is_prop(exact_kernel_style::PropId::Text));
    assert!(other.iter().all(|b| !calls(b.expr)));
    assert_eq!(text.iter().filter(|b| calls(b.expr)).count(), 2);
    assert!(calls(shared.derives[0].body));
    assert!(shared.regions.iter().any(|r| calls(r.subject)));
    assert!(shared.args.iter().filter(|a| calls(a.expr)).count() >= 4);
    let (mut inline, mut shared) = (boot(for_target("web", &source)), boot(shared));
    let mut drawn = std::collections::BTreeSet::new();
    for action in ["flip", "flip", "next", "next"] {
        let [a, b] = [&mut inline, &mut shared].map(|runner| {
            runner.act(action, vec![]).unwrap();
            format!("{:?}", runner.kernel().export(None).unwrap())
        });
        assert_eq!(a, b, "{action}");
        drawn.insert(a);
    }
    assert_eq!(drawn.len(), 4);
}

/// Some controls send less of an event than a button does. A target refuses the action of such
/// a control, also when an earlier action called the same `fn` with the whole event.
#[test]
fn each_action_that_reads_an_event_through_a_fn_is_checked() {
    for (target, event, field, value, control, says) in [
        (
            "ios",
            "MouseEvent",
            "detail",
            "2",
            "input type=\"checkbox\" switch bind=set press=b aria-label=\"S\"",
            "native switch",
        ),
        (
            "ios",
            "MouseEvent",
            "pointerType",
            "\"pen\"",
            "input type=\"checkbox\" switch bind=set press=b aria-label=\"S\"",
            "native switch",
        ),
        (
            "linux",
            "PointerEvent",
            "movementX",
            "2",
            "column contextmenu=b:\n        text \"b\"",
            "`contextmenu` action",
        ),
    ] {
        let arms: Vec<_> = (0..80)
            .map(|i| format!("e.{field} == {value} && kind != \"k{i}\""))
            .collect();
        let first = if event == "MouseEvent" {
            "press"
        } else {
            "pointerdown"
        };
        let app = |second: &str| {
            format!(
                "fn hit(e: {event}, kind: string) -> bool = {}\nfn held(e: {event}, kind: string) -> bool = !hit(e, kind)\ncomponent App:\n  state on = true\n  state set = true\n  state kind = \"a\"\n  action a(e: {event}):\n    on = held(e, kind)\n  action b(e: {event}):\n    on = held(e, kind)\n  action c(e: {event}):\n    on = hit(e, kind)\n  view:\n    column:\n      button \"A\" {first}=a\n      button \"C\" {first}=c\n      {second}\n",
                arms.join(" || ")
            )
        };
        let check = |second: &str| {
            let path = super::control_roles::app("", "", &app(second));
            let mut session = contract::CompileSession::new();
            session.check_target(&path, Some(target), &mut Default::default())
        };
        assert!(
            check(&format!("button \"B\" {first}=b")).is_ok(),
            "{target} {field}"
        );
        let error = format!("{:?}", check(control).err().expect(field));
        assert!(error.contains(says), "{target} {field}: {error}");
    }
}

/// The value of file `data` is in a derive, which a shared body cannot read.
#[test]
fn a_native_plan_keeps_a_fn_that_reads_file_data_inline() {
    let source = format!(
        "data base: number from \"./base.json\"\n{}{}component App:\n  state n = 3\n  action go:\n    n = priced(n)\n  action again:\n    n = outer(n) + outer(n + 1) + outer(n + 2) + priced(n) + priced(n + 1)\n  view:\n    text `${{n}}`\n",
        long_fn("priced", "base"),
        long_fn("outer", "priced(x)"),
    );
    let path = super::control_roles::app("", "", &source);
    std::fs::write(path.with_file_name("base.json"), "40").unwrap();
    let compiled = contract::compile_path_ported_for_target(&path, "ios").unwrap();
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("no collection was declared")
    };
    assert!(plan.functions.is_empty());
    let mut runner = boot(plan);
    runner.act("go", vec![]).unwrap();
    assert_eq!(runner.slot("n"), Some(&Value::Number(43.)));
}

/// A native build knows a constant delay from a shared `fn` as it does from its expansion.
#[test]
fn a_constant_delay_of_a_shared_fn_is_checked() {
    let source = |base: f64| {
        format!(
            "{}component App:\n  state n = 1\n  derive start = 1\n  action go:\n    n = wait(n) + wait(n + 1) + wait(n + 2)\n  task tick when n > 5 key=n:\n    after(wait(start), go)\n  view:\n    text `${{n}}`\n",
            long_fn("wait", &base.to_string())
        )
    };
    assert_eq!(for_target("ios", &source(20.)).functions.len(), 1);
    for target in ["web", "ios"] {
        let path = super::control_roles::app("", "", &source(-20.));
        let refused = contract::compile_path_ported_for_target(&path, target).err();
        let ids: Vec<_> = refused.iter().flatten().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["lower-timer-interval"], "{target}");
    }
}

/// The table and the evaluator that reads it are worth their cost in a large plan only.
#[test]
fn a_native_plan_keeps_a_small_general_fn_inline() {
    let source = "fn sign(x: number, unit: string) -> bool = x > 0 && unit != \"m\"\ncomponent App:\n  state n = 1\n  view:\n    column:\n      text \"a\" aria-hidden=sign(n, \"m\")\n      text \"b\" aria-hidden=sign(n, \"s\")\n      text \"c\" aria-hidden=sign(n, \"h\")\n";
    let plan = for_target("ios", source);
    assert!(plan.functions.is_empty());
    assert_eq!(plan.encode(), for_target("web", source).encode());
}

// Four calls per item exceed the derive budget if a numeric call consumes it.
#[test]
fn shared_calls_keep_the_inline_work_limits() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state out = 0
  action run:
    out = sum(range(16385).map(i => score(i, 1) - score(i, 2) + score(i, 3) - score(i, 4)))
  view:
    text `${out}`
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let mut runner = boot(plan);
    runner.act("run", vec![]).unwrap();
    assert_eq!(runner.slot("out"), Some(&Value::Number(-34. * 16385.)));
}

#[test]
fn a_shared_leaf_counts_towards_depth_and_expanded_work() {
    let leaf = ["x"; 20].join(" + ");
    for (height, repeated, limit) in [(33, false, "lower-fn-depth"), (10, true, "lower-fn-size")] {
        let mut source = format!("fn f0(x: number) -> number = {leaf}\n");
        for i in 1..=height {
            let prev = i - 1;
            source += &format!("fn f{i}(x: number) -> number = f{prev}(x)");
            if repeated {
                source += &format!(" + f{prev}(x + 1)");
            }
            source += "\n";
        }
        source += &format!("component App:\n  state n = 2\n  action warm:\n    n = f0(n) + f0(1) + f0(2)\n  action run:\n    n = f{height}(n)\n  view:\n    text `${{n}}`\n");
        let err = contract::compile(&source).err().expect(limit);
        assert_eq!(err.id, limit, "{err}");
    }
}

/// A refused expansion says which calls led to it and which `fn`s are large.
#[test]
fn a_refused_expansion_names_its_chain_and_its_largest_fns() {
    let page = |fns: &str, call: &str| {
        let source =
            format!("{fns}component App:\n  state n = 2\n  view:\n    text `${{{call}}}`\n");
        contract::compile(&source).err().expect("too large")
    };
    let sum = vec!["x"; 90].join(" + ");
    let wide = format!("({sum}) * ({sum})");
    let twice = |name: &str, of: &str| {
        format!(
            "fn {name}(x: number) -> number = {of}(x) + {of}(x + 1) + {of}(x + 2) + {of}(x + 3)\n"
        )
    };
    let fns = format!(
        "fn small(x: number) -> number = x + 1\nfn wide(x: number) -> number = small(x) + {wide}\n{}{}{}{}",
        twice("mix", "wide"),
        twice("fit", "mix"),
        twice("gamut", "fit"),
        twice("shade", "gamut")
    );
    let e = page(&fns, "shade(n)");
    assert_eq!(e.id, "lower-fn-size", "{e}");
    let chain = "`shade` → `gamut` → `fit` → `mix` → `wide` expands past 32768 steps. ";
    assert!(e.message.starts_with(chain), "{e}");
    let largest = "The most steps so far: `wide` 31989 in 89 calls, `mix` 379 in 23 calls, `small` 267 in 89 calls. ";
    assert!(e.message.contains(largest), "{e}");
    for remedy in ["its own `derive`", "`app.ts` behind a `resource`"] {
        assert!(e.message.contains(remedy), "{e}");
    }
    let mut deep = "fn f0(x: number) -> number = x > 0 ? x : 1\n".to_owned();
    for i in 1..=33 {
        deep += &format!("fn f{i}(x: number) -> number = f{}(x)\n", i - 1);
    }
    let e = page(&deep, "f33(n)");
    assert_eq!(e.id, "lower-fn-depth", "{e}");
    assert!(e.message.starts_with("`f33` → `f32` → "), "{e}");
    assert!(
        e.message
            .contains(" → `f1` → `f0` calls go more than 32 deep. "),
        "{e}"
    );
    only_first_assert_exceeds_limit(&deep, 33, "lower-fn-depth");
}

fn only_first_assert_exceeds_limit(fns: &str, height: usize, id: &str) {
    let next = height - 1;
    let asserts = format!(
        "{fns}assert f{height}(1) > 0\nassert f{next}(1) > 0\ncomponent App:\n  view:\n    text \"ok\"\n"
    );
    let errors = contract::compile_path_source_all(Path::new("app.contract"), &asserts, false)
        .err()
        .expect("the first assertion exceeds the expansion limit");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].id, id);
}

#[test]
fn a_single_call_does_not_add_a_function_table() {
    let source = "fn one(x: number) -> number = x * 31 + x * 17 - x % 7\ncomponent App:\n  state n = 2\n  action run:\n    n = one(n)\n  view:\n    text `${n}`\n";
    assert!(contract::compile(source).unwrap().functions.is_empty());
}

#[test]
fn resolved_nodes_read_shared_arithmetic_in_a_compiled_component() {
    let plan = contract::compile_at_tier(
        r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  view:
    column:
      Badge(n=1)
      Badge(n=2)
component Badge:
  props:
    n: number
  derive first = score(n, 2)
  view:
    text `${first} ${score(n, 3)} ${score(n, 4)}`
"#,
        contract::ComponentTier::Frames,
    )
    .unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.functions.len(), 1);
    let views = contract::resolved_use::UseViews::new(&plan);
    let labels: Vec<_> = views
        .nodes()
        .filter_map(|node| {
            let text = node.bindings().find(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && b.id == exact_kernel_style::PropId::Text as u16
            })?;
            node.literal_value(text.expr)
        })
        .collect();
    assert_eq!(labels, [Value::str("64 81 98"), Value::str("94 111 128")]);
}
