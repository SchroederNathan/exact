//! An `input` names suggestions in a `datalist` (LLP 1258.001 D1).

const GOAL: &str = r#"component App:
  state goal = 15
  view:
    column:
      input type="range" min=5 max=25 step=5 list="goals" bind=goal aria-label="Minutes"
      datalist id="goals":
        option "5" value="5"
        option "15" value="15" disabled=true
        for n in ["20", "25"] key=n:
          option n value=n
"#;

const FRUIT: &str = r#"component App:
  state fruit = ""
  view:
    column:
      input list="fruits" bind=fruit aria-label="Fruit"
      datalist id="fruits":
        option "Apple"
        option "Pear" value="pear"
"#;

#[test]
fn a_host_without_suggestions_refuses_the_list_by_name() {
    let path = std::path::Path::new("app.contract");
    for (source, hosts, instead) in [
        (GOAL, &["web", "linux"][..], "the slider moves by `step`"),
        (FRUIT, &["web"][..], "show a `button` for each suggestion"),
    ] {
        let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
        for host in contract::MODULE_TARGETS {
            let built = contract::check_plan_target(&plan, host, Some(&map), path);
            let saved = contract::check_plan_target(&plan, host, None, path);
            if hosts.contains(host) {
                built.unwrap();
                saved.unwrap();
                continue;
            }
            let refusal = &built.unwrap_err()[0];
            assert_eq!(refusal.span.line, 5);
            let message = &refusal.message;
            assert!(message.starts_with(&format!("`{host}`")), "{message}");
            assert!(message.contains("Remove `list`") && message.contains(instead));
            assert_eq!(saved.unwrap_err()[0].message, *message);
        }
    }
}

#[test]
fn a_list_names_one_datalist_of_its_component() {
    let refused = |source: &str, from: &str, to: &str, says: &str| {
        assert!(source.contains(from), "{from}");
        let error = contract::compile(&source.replace(from, to)).unwrap_err();
        assert!(error.to_string().contains(says), "{to}: {error}");
    };
    let list = r#"list="goals""#;
    for (from, to, says) in [
        (list, r#"list="goal""#, "no `datalist` has `id=\"goal\"`"),
        (
            list,
            r#"list="goals more""#,
            "the literal id of one `datalist`",
        ),
        (
            list,
            "list=`goals${goal}`",
            "the literal id of one `datalist`",
        ),
        (
            r#"datalist id="goals""#,
            r#"select id="goals""#,
            "no `datalist` has",
        ),
        (
            r#"datalist id="goals""#,
            r#"datalist id="goals" gap=4"#,
            "takes no `gap`",
        ),
        (
            r#"option "5" value="5""#,
            r#"text "5""#,
            "a `datalist` holds `option`s",
        ),
        (
            r#"value="5""#,
            r#"value="5" selected=true"#,
            "takes no `selected`",
        ),
        (
            r#"type="range""#,
            r#"type="range" appearance="-exact-stepper""#,
            "no track to mark",
        ),
        (
            r#"type="range" min=5 max=25 step=5 list="goals" bind=goal"#,
            r#"type="date" value="2026-01-05" list="goals""#,
            "not on `type=\"date\"`",
        ),
    ] {
        refused(GOAL, from, to, says);
    }
    let unused = GOAL.replace(" list=\"goals\"", "");
    let named = r#"datalist id="goals""#;
    refused(&unused, named, "datalist", "needs a literal `id`");
    let bound = r#"input list="fruits" bind=fruit"#;
    refused(
        FRUIT,
        bound,
        r#"input type=(fruit == "" ? "text" : "password") list="missing""#,
        "not on `type=\"password\"`",
    );
    for kind in ["color", "COLOR", "hidden", "PASSWORD"] {
        for list in ["fruits", "missing"] {
            let typed = format!(r#"input type="{kind}" list="{list}""#);
            refused(FRUIT, bound, &typed, &format!("not on `type=\"{kind}\"`"));
        }
    }
    let area = r#"textarea list="fruits" bind=fruit"#;
    refused(
        FRUIT,
        bound,
        area,
        "`list` names the `datalist` of an `input`",
    );
}

#[test]
fn a_suggestion_needs_only_a_value() {
    let written = r#"option "5" value="5""#;
    contract::compile(&GOAL.replace(written, r#"option value="5""#)).unwrap();
    let error = contract::compile(&GOAL.replace(written, "option")).unwrap_err();
    assert!(error.to_string().contains("`value`"), "{error}");
}
