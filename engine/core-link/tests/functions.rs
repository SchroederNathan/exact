//! A plan with a shared arithmetic `fn` links on every native host.

#[test]
fn every_native_host_links_a_shared_fn() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state n = 3
  action grow:
    n = score(n, 1)
  view:
    button `${score(n, 2)} ${score(n, 3)}` press=grow
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    assert!(!plan.uses_components_format());
    use exact_plan::{table_id, Plan};
    let bytes = plan.encode();
    assert!(Plan::decode_admitted::<{ table_id::BASE_MASK }>(&bytes).is_err());
    Plan::decode_admitted::<{ table_id::BASE_MASK | table_id::FUNCTION_MASK }>(&bytes).unwrap();
    for (host, links) in [
        (
            "AppKit",
            exact_core_link::emit_appkit(&plan, false, false, true, true),
        ),
        (
            "UIKit",
            exact_core_link::emit_uikit(&plan, false, false, true, true),
        ),
        ("Android", exact_core_link::emit(&plan)),
    ] {
        let source = links.unwrap_or_else(|e| panic!("{host}: {e}"));
        assert!(source.contains(".with_functions()"), "{host}");
        assert!(source.contains("op::call_fn"), "{host}");
        assert!(
            !source.contains("op::local,"),
            "{host} linked unused function steps"
        );
    }
    let plain = contract::compile(&source.replace("score(n, 3)", "n")).unwrap();
    assert!(plain.functions.is_empty());
    let links = exact_core_link::emit(&plain).unwrap();
    assert!(!links.contains(".with_functions()"));
    assert!(!links.contains("op::call_fn"));
}

#[test]
fn shared_arithmetic_and_field_defaults_have_independent_readers() {
    let p = contract::compile(
        r#"type Row = { pin: bool = true }
fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  resource item = read() as shape Row
  state n = 3
  view:
    text `${score(n, 1)} ${score(n, 2)} ${score(n, 3)}`
"#,
    )
    .unwrap();
    let links = exact_core_link::emit(&p).unwrap();
    assert!(links.contains(".with_field_defaults()"));
    assert!(links.contains(".with_functions()"));
    exact_core_link::DYNAMIC.admit(&p).unwrap();
    let bytes = p.encode();
    let decoded = exact_plan::Plan::decode(&bytes).unwrap();
    assert_eq!(decoded.encode(), bytes);
}

#[test]
fn only_scalar_counts_link_the_string_iterator() {
    for (receiver, selected) in [("Array.from(draft)", true), ("draft", false)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state draft = ""
  view:
    text ({receiver}.length <= 500).toString()
"#
        ))
        .unwrap();
        assert_eq!(plan.scalar_counts.len(), usize::from(selected));
        exact_core_link::DYNAMIC.admit(&plan).unwrap();
        for links in [
            exact_core_link::emit_appkit(&plan, false, false, true, true),
            exact_core_link::emit_uikit(&plan, false, false, true, true),
            exact_core_link::emit(&plan),
        ] {
            assert_eq!(links.unwrap().contains("op::count_scalars"), selected);
        }
    }
}

#[test]
fn scalar_counts_guard_numeric_and_named_rotations() {
    let plan = contract::compile(
        r#"component App:
  state draft = "𠮷"
  view:
    column:
      text "Turn" rotate=(Array.from(draft).length <= 500 ? 0 : 15)
      text "Reset" rotate=(Array.from(draft).length <= 500 ? "none" : "15deg")
"#,
    )
    .unwrap();
    exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    exact_core_link::emit_uikit(&plan, false, false, true, true).unwrap();
    exact_core_link::emit_android(&plan).unwrap();
}

/// Compile for a host, where a repeated general `fn` is one body.
fn compile_for(name: &str, target: &str, source: &str) -> exact_plan::Plan {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fns-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app.contract");
    std::fs::write(&path, source).unwrap();
    match contract::compile_path_ported_for_target(&path, target) {
        Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
        Ok(_) => panic!("{name}: no collection was declared"),
        Err(e) => panic!("{name}: {e:?}"),
    }
}

/// Admission says the same about a plan that shares a `fn` as about one that writes it out,
/// for each place that can hold the call and each path from there to the property.
#[test]
fn a_shared_general_fn_links_exactly_where_its_expansion_does() {
    use exact_core_link::{emit_android, emit_appkit, emit_uikit, DYNAMIC};
    let links = |p: &exact_plan::Plan| {
        [
            emit_appkit(p, false, false, true, true).err(),
            emit_uikit(p, false, false, true, true).err(),
            emit_android(p).err(),
            DYNAMIC.admit(p).err(),
        ]
    };
    let views = [
        "text \"a\" filter=(B ? \"blur(2px)\" : \"none\")",
        "column rotate=(B ? \"15deg\" : \"none\")",
        "column rotate=N",
        "column display=(B ? \"flex\" : \"none\") translate=(B ? \"4px 0px\" : \"0px 0px\")",
        "column width=N opacity=N z-index=N aspect-ratio=N",
        "column border-style=\"solid\" border-width=(B ? 2 : 1) background-color=(B ? \"red\" : \"blue\")",
        "column position=(B ? \"absolute\" : \"relative\") visibility=(B ? \"hidden\" : \"visible\")",
        "column pointer-events=(B ? \"none\" : \"auto\") aria-hidden=B",
        "text \"a\" line-height=(B ? 20 : 24) font-weight=(B ? 700 : 400)",
        "button \"Go\" disabled=B aria-pressed=B press=go",
        "text `${N}`",
        "if B:\n        text \"shown\"",
        "for i in range(N) key=i:\n        text `${i}` filter=(i > 1 ? \"blur(2px)\" : \"none\")",
    ];
    // A guard takes `trim` and refuses `toLowerCase`, and keeps no argument but a boolean.
    let bodies = [
        ("on", "bool", "on && \"x{i}\".trim() == \"x\""),
        ("on", "bool", "on && \"X{i}\".toLowerCase() == \"x\""),
        ("kind", "string", "kind.trim() == \"k{i}\""),
    ];
    let mut answers = std::collections::BTreeSet::new();
    for (b, (arg, ty, test)) in bodies.into_iter().enumerate() {
        let sums = |arm: &str, op: &str| {
            let arm = |i: usize| format!("({})", arm.replace("{i}", &i.to_string()));
            let rows = (0..12).map(|row| (0..8).map(|i| arm(row * 8 + i)).collect::<Vec<_>>());
            let rows: Vec<_> = rows.map(|arms| format!("({})", arms.join(op))).collect();
            rows.join(op)
        };
        let (hot, sum) = (
            sums(test, " || "),
            sums(&format!("({test}) ? 2 : 1"), " + "),
        );
        for view in views {
            let (form, result) = match view.contains('B') {
                true => ("hot", "bool"),
                false => ("sum", "number"),
            };
            let call = format!("{form}({arg})");
            for place in ["direct", "derive", "argument", "start"] {
                let shown = view.replace(['N', 'B'], if place == "direct" { &call } else { "d" });
                let local = "  state done = false\n  action go:\n    done = true\n";
                let (derive, card, root) = match place {
                    "direct" => (String::new(), String::new(), shown),
                    "derive" => (format!("  derive d = {call}\n"), String::new(), shown),
                    "argument" => (String::new(), format!("component Card(d: {result}):\n{local}  view:\n    column:\n      {shown}\n"), format!("Card(d={call})")),
                    _ => (String::new(), format!("component Card({arg}: {ty}):\n  state d = {call}\n{local}  view:\n    column:\n      {shown}\n"), format!("Card({arg}={arg})")),
                };
                let value = match form {
                    "hot" => format!("({call} ? 1 : 2)"),
                    _ => call.clone(),
                };
                let uses: String = (0..4)
                    .map(|a| format!("  action a{a}:\n    n = {value} + {a}\n"))
                    .collect();
                let source = format!("fn hot({arg}: {ty}) -> bool = {hot}\nfn sum({arg}: {ty}) -> number = {sum}\ncomponent App:\n  state on = true\n  state kind = \"a\"\n  state n = 1\n{derive}{uses}  action go:\n    on = !on\n    kind = \"b\"\n  view:\n    column:\n      {root}\n      {root}\n      text `${{n}}`\n{card}");
                let inline = contract::compile(&source).unwrap();
                assert!(inline.functions.is_empty());
                let shared = compile_for("links", "ios", &source);
                assert_eq!(shared.functions.len(), 1, "{view} {place}");
                let inline = links(&inline);
                assert_eq!(links(&shared), inline, "{view} {place} {test}");
                if place == "direct" && view.contains("rotate=(") || view.contains("a\" filter") {
                    answers.insert((b, view, inline[1].is_none()));
                }
            }
        }
    }
    for (view, b, taken) in [(0, 0, true), (0, 1, false), (1, 0, true), (1, 1, false)] {
        assert!(
            answers.contains(&(b, views[view], taken)),
            "{}",
            views[view]
        );
    }
}

/// An input of `filter` or `rotate` can call a shared body, whose instructions then answer to
/// the check of the input.
#[test]
fn an_input_of_a_guarded_style_checks_the_body_of_a_shared_fn() {
    use exact_core_link::emit_uikit;
    use exact_plan::{Code, Opcode};
    let arms = vec!["on && !on"; 20].join(" || ");
    let body = vec![format!("({arms})"); 20].join(" || ");
    for view in [
        "text \"a\" filter=(d ? \"blur(2px)\" : \"none\")",
        "column rotate=(d ? \"15deg\" : \"none\")",
    ] {
        let source = format!("fn hot(on: bool) -> bool = {body}\ncomponent App:\n  state on = true\n  derive d = hot(on)\n  action a:\n    on = hot(on)\n  action b:\n    on = !hot(on)\n  view:\n    column:\n      {view}\n");
        let mut plan = compile_for("input", "ios", &source);
        assert_eq!(plan.functions.len(), 1);
        emit_uikit(&plan, false, false, true, true).unwrap();
        // The same call of a body that negates its argument.
        let mut body = exact_plan::asm::Asm::new();
        body.load_local(0).simple(Opcode::Neg).number(0.);
        body.simple(Opcode::Gt);
        let body = body.finish();
        plan.functions[0].body = Code {
            offset: plan.code_len() as u32,
            len: body.len() as u32,
        };
        plan.code_mut().extend(body);
        plan.validate_semantics().unwrap();
        assert!(
            emit_uikit(&plan, false, false, true, true).is_err(),
            "{view}"
        );
    }
}
