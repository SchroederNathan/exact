//! Which computed lengths a product refuses because it links no reader for them.
use exact_core_plan::AdmissionSite;

fn compile(value: &str, field: &str, state: &str, store: &str) -> exact_plan::Plan {
    contract::compile(&format!(
        r#"fn size(a: number, b: number) -> string = `clamp(${{a}}px, 3vw, ${{b}}px)`
component App:
  state n = 0
  state tag = "a"
{state}  action more:
{store}    n = n + 1
    tag = "calc("
  view:
    column {field}={value}:
      button "More" press=more
"#
    ))
    .unwrap()
}

/// The refusals of each host. A generated product must agree with them.
fn refusals(plan: &exact_plan::Plan) -> Vec<String> {
    let mut gaps = exact_core_link::ProductGaps::default();
    let host = exact_core_plan::AdmissionHost::UIKit;
    let ios = exact_core_link::emit_apple_with_sites(
        plan,
        false,
        false,
        host,
        Some(true),
        exact_core_link::Reach::Plan,
        &mut gaps,
    );
    assert!(gaps.other.is_empty());
    assert!(gaps.paint.is_empty());
    let sites: Vec<_> = gaps
        .calculations
        .iter()
        .flat_map(|issue| issue.sites.iter().copied())
        .collect();
    let (mac, _) = exact_core_link::appkit_presenter_refusals(plan, false);
    let android: Vec<_> = exact_core_link::android_presenter_refusals(plan).collect();
    for (reported, emitted) in [
        (
            &mac,
            exact_core_link::emit_appkit(plan, false, false, true, true),
        ),
        (&android, exact_core_link::emit_android(plan)),
    ] {
        assert_eq!(reported.is_empty(), emitted.is_ok(), "{emitted:?}");
        assert!(reported
            .iter()
            .filter_map(|refusal| refusal.sites.first())
            .eq(&sites));
    }
    assert_eq!(ios.is_ok(), sites.is_empty());
    // An Origin product reads whole calculations with the full style parser.
    assert!(exact_core_link::appkit_presenter_refusals(plan, true)
        .0
        .is_empty());
    exact_core_link::admit_ios(plan, false).unwrap();
    assert!(sites
        .iter()
        .all(|site| matches!(site, AdmissionSite::NodeBinding(..))));
    mac.into_iter().map(|refusal| refusal.message).collect()
}

#[test]
fn a_calculation_without_a_reader_is_refused_at_its_property() {
    let live = "`calc(10vw + ${n}px)`";
    for (field, names) in [
        ("padding-top", ""),
        ("max-height", ""),
        ("margin", ""),
        ("margin-top", ""),
        ("flex-basis", ""),
        // A gap takes a number, so no host can read a calculation there.
        ("gap", "column-gap, row-gap"),
        ("line-height", "line-height"),
    ] {
        for value in [live.into(), format!("(n == 0 ? \"24px\" : {live})")] {
            let plan = compile(&value, field, "", "");
            if names.is_empty() {
                assert!(refusals(&plan).is_empty(), "{field}={value}");
                assert!(exact_core_link::emit(&plan)
                    .unwrap()
                    .contains("Op::InputPx"));
                continue;
            }
            let [message] = &refusals(&plan)[..] else {
                panic!("{field}={value}")
            };
            assert!(message.ends_with(&format!("for {names}.")), "{message}");
        }
        let repaired = compile("(n == 0 ? \"24px\" : `${n}px`)", field, "", "");
        assert!(refusals(&repaired).is_empty(), "{field}");
    }
    // Two properties that share their code are both linked and both located on refusal.
    let plan = compile(
        &format!("{live} padding-bottom={live}"),
        "padding-top",
        "",
        "",
    );
    assert!(refusals(&plan).is_empty());
    let bad = live.replace("px)", "em)");
    let plan = compile(
        &format!("{bad} padding-bottom={bad}"),
        "padding-top",
        "",
        "",
    );
    let (mac, _) = exact_core_link::appkit_presenter_refusals(&plan, false);
    assert_eq!(
        mac.iter().map(|refusal| refusal.sites.len()).sum::<usize>(),
        2
    );
    for (value, refused) in [
        ("`calc(10vw + ${sum([n, 8])}px)`", 0),
        ("`${n == 0 ? \"min(\" : \"max(\"}${n}px, 10vw)`", 0),
        ("`${n == 0 ? \"min(\" : \"max(\"}${n}em, 10vw)`", 1),
        // The condition chooses the number and never keeps the calculation out.
        ("(n == 0 ? \"24px\" : late)", 1),
        ("`CALC(10vw + ${n}px)`", 0),
        ("(n == 0 ? \"calc(10vw + 8px)\" : `calc(10vw + ${n}px)`)", 0),
    ] {
        assert_eq!(
            refusals(&compile(
                value,
                "padding-top",
                "  derive late = `calc(10vw + ${n == 1 ? 8 : n}em)`\n",
                ""
            ))
            .len(),
            refused,
            "{value}"
        );
    }
    for value in [
        "`calc(10vw + ${n}em)`",
        "`calc(${n}px + ${n}px)`",
        "`calc(${n}px * ${n}px)`",
        "`calc(1${n}px + 1vw)`",
        "`calc(env(viewport-segment-width 1 0, 17px) + ${n}px)`",
    ] {
        let plan = compile(value, "height", "", "");
        assert_eq!(refusals(&plan).len(), 1, "{value}");
    }
}

/// A live number is the amount of any unit, or a factor.
#[test]
fn a_live_number_is_linked_in_each_unit() {
    for (value, op) in [
        ("`calc(${n}% - 8px)`", "PercentF64"),
        ("`calc(10vw + ${n}rem)`", "Rem"),
        ("`${n}vw`", "ViewportF64"),
        ("`calc(${n}cqw + 1px)`", "Container"),
        ("`calc(100% / ${n})`", "Number"),
        ("`calc(${n} * 8px)`", "Number"),
    ] {
        let plan = compile(value, "height", "", "");
        assert_eq!(refusals(&plan), [""; 0], "{value}");
        let links = exact_core_link::emit(&plan).unwrap();
        assert!(links.contains(&format!("Op::{op}(")), "{value}");
        assert!(links.contains("Op::Input("), "{value}");
    }
    for (value, refused) in [
        ("`${n}vw`", 0),
        ("`calc(${n}cqw + 1px)`", 1),
        ("`calc(${n}lh + 1px)`", 1),
    ] {
        let plan = compile(value, "font-size", "", "");
        assert_eq!(refusals(&plan).len(), refused, "{value}");
    }
    // Both calculations begin alike.
    let value = "(n == 0 ? `calc(10vw + ${n}px)` : `calc(10vw + ${n}rem)`)";
    let links = exact_core_link::emit(&compile(value, "width", "", "")).unwrap();
    assert!(links.contains("Op::InputPx") && links.contains("Op::Input("));
}

/// The condition contains a call, so the values are not a closed choice.
#[test]
fn a_size_the_source_writes_is_linked_whatever_chooses_it() {
    let (small, large) = ("min(1rem, 17px)", "clamp(8px, 10vw, 34px)");
    let choice = format!("tag.length > 8 ? \"{small}\" : \"{large}\"");
    let arms = format!("  derive small = \"{small}\"\n  derive large = \"{large}\"\n");
    for (value, state, store) in [
        (format!("({choice})"), String::new(), String::new()),
        (
            "size".into(),
            format!("  derive size = {choice}\n"),
            "".into(),
        ),
        ("(tag.length > 8 ? small : large)".into(), arms, "".into()),
        (
            "size".into(),
            format!("  state size = \"{large}\"\n"),
            format!("    size = tag.length > 8 ? \"{small}\" : \"24px\"\n"),
        ),
    ] {
        for field in [
            "font-size",
            "line-height",
            "width",
            "height",
            "max-height",
            "margin-top",
            "padding-top",
            "flex-basis",
        ] {
            let plan = compile(&value, field, &state, &store);
            assert_eq!(refusals(&plan), [""; 0], "{field}={value}");
            for links in [
                exact_core_link::emit(&plan),
                exact_core_link::emit_android(&plan),
                exact_core_link::emit_uikit(&plan, false, false, true, false),
                exact_core_link::emit_appkit(&plan, false, false, true, true),
            ] {
                let links = links.unwrap();
                for size in [small, large] {
                    assert!(links.contains(size), "{field}={value} {size}");
                }
            }
        }
    }
}

/// A chosen theme length has the value of a literal declaration. Both Apple hosts open a session
/// in the web column.
#[test]
fn a_theme_length_behind_a_call_is_linked_in_the_column_of_the_session() {
    let value = "(tag.length > 8 ? \"space.lg\" : \"4px\")";
    let state = "  state kept = \"4px\"\n";
    for (field, value) in [("padding-top", value), ("gap", value), ("width", "kept")] {
        let plan = compile(value, field, state, "    kept = \"space.lg\"\n");
        assert_eq!(refusals(&plan), [""; 0], "{field}");
        for links in [
            exact_core_link::emit_uikit(&plan, false, false, true, false),
            exact_core_link::emit_appkit(&plan, false, false, true, true),
        ] {
            let arm = format!("Some(\"space.lg\") => Some(Set(Length({})))", 24 * 64);
            assert!(links.unwrap().contains(&arm), "{field}");
        }
    }
    // An open line height reads the words of literal declarations.
    for (other, refused) in [("20px", 1), ("space.sm", 0)] {
        let value = format!(
            "(tag.length > 8 ? \" space.sm \" : \"20px\"):\n      column line-height=\"{other}\""
        );
        let plan = compile(&value, "line-height", "", "");
        let (mac, _) = exact_core_link::appkit_presenter_refusals(&plan, false);
        assert_eq!(mac.len(), refused, "{other}");
    }
}

#[test]
fn a_calculation_is_followed_through_the_derive_a_length_returns() {
    let live = "`calc(10vw + ${n}px)`";
    let derive = format!("  derive pad = {live}\n");
    for value in ["pad", "(n == 0 ? \"24px\" : pad)"] {
        let plan = compile(value, "padding-top", &derive, "");
        assert!(refusals(&plan).is_empty(), "{value}");
        assert!(exact_core_link::emit(&plan)
            .unwrap()
            .contains("Op::InputPx"));
    }
}

#[test]
fn text_that_a_length_does_not_return_is_not_refused() {
    let state = "  state size = \"Auto (default)\"\n";
    let store = "    size = \"12px\"\n";
    for value in [
        "(tag == \"calc(\" ? \"17px\" : `${n}px`)",
        "(`min(${n}px, 1rem)` == tag ? \"17px\" : `${n}px`)",
        "`${tag.includes(\"calc(\") ? n : 16}px`",
        "`${(\"calc(\" + tag).length}px`",
        "(size == \"Auto (default)\" ? \"8px\" : size)",
        "(tag == \"a(b\" ? `${n}px` : \"0px\")",
    ] {
        let plan = compile(value, "padding-top", state, store);
        assert_eq!(refusals(&plan), [""; 0], "{value}");
    }
}

#[test]
fn a_calculation_with_a_reader_stays_linked() {
    for (field, value) in [
        ("height", "`calc(10vw + ${n}px)`"),
        // The reader of the second arm also takes the first.
        (
            "height",
            "(n == 0 ? \"calc(10vw + 8px)\" : `calc(10vw + ${n}px)`)",
        ),
        (
            "height",
            "(n == 0 ? `calc(10vw + ${n}px)` : `calc(20vw - ${n}px)`)",
        ),
        (
            "height",
            "(n == 0 ? \"var(--exact-safe-area-inset-top)\" : `${n}px`)",
        ),
        ("padding-top", "(n == 0 ? \"max(10vw, 24px)\" : `${n}px`)"),
        ("padding-top", "(n == 0 ? \"24px\" : \"calc(10vw + 2px)\")"),
        ("font-size", "`min(2rem, clamp(20px, 6vw, ${n}px))`"),
    ] {
        let plan = compile(value, field, "", "");
        assert_eq!(refusals(&plan), [""; 0], "{field}={value}");
    }
}

/// A length can wait until the state holds a size, so its other texts are no lengths.
#[test]
fn a_text_that_a_guarded_derive_chooses_is_not_refused() {
    for text in ["space.sm", UNHELD, "min(1rem, 17px)", "(none)"] {
        for (value, live) in [
            (
                &format!("(size == \"{text}\" ? \"8px\" : size)")[..],
                "`${n}px`",
            ),
            ("(size.length > 5 ? \"8px\" : size)", "`${n}px`"),
            ("(n == 0 ? \"8px\" : size)", "`${n}px`"),
            ("(wide ? \"8px\" : size)", "`${n}px`"),
            ("(size.length > 5 ? \"8px\" : `${size}px`)", "`${n}`"),
        ] {
            let derive = format!(
                "  derive size = n == 0 ? \"{text}\" : {live}\n  derive wide = size == \"{text}\"\n"
            );
            let plan = compile(value, "padding-top", &derive, "");
            assert_eq!(refusals(&plan), [""; 0], "{value}");
        }
    }
}

#[test]
fn a_text_kept_in_state_is_not_refused() {
    let unheld = "calc(env(viewport-segment-width 1 0, 17px) + 1px)";
    for text in ["space.sm", unheld, "min(1rem, 17px)", "(none)"] {
        for (value, mounted) in [
            (
                &format!("(size == \"{text}\" ? \"8px\" : size)")[..],
                "true",
            ),
            ("(wide ? \"8px\" : size)", "true"),
            ("(auto ? \"8px\" : size)", "true"),
            ("(size.includes(\"(\") ? \"8px\" : size)", "true"),
            ("(wide ? \"8px\" : `${size}px`)", "true"),
            ("size", "!wide"),
        ] {
            let plan = contract::compile(&format!(
                r#"component App:
  state size = "{text}"
  state auto = true
  state n = 8
  derive wide = size == "{text}"
  derive held = auto ? "{text}" : "7px"
  action more:
    size = size == "9px" ? held : "9px"
    auto = false
  action live:
    size = `calc(10vw + ${{n}}px)`
    n = n + 1
  view:
    column:
      if {mounted}:
        column padding-top={value}:
          text "Row"
      button "More" press=more
      button "Live" press=live
"#
            ))
            .unwrap();
            assert_eq!(refusals(&plan), [""; 0], "{value}");
            exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        }
    }
}

/// Each text that the pieces of a length can form has a reader of its own.
#[test]
fn a_length_joined_from_pieces_links_every_text_it_can_have() {
    let state = r#"  state big = false
  state name = "min"
  state held = "8px"
  derive gutter = "max(0px, calc((100% - 480px) / 2))"
  derive edge = big ? "0px" : gutter
  derive live = `max(${n}px, 1vw)`
  derive head = "calc(20vw - "
  derive tail = `${n}px)`
"#;
    let store = "    name = \"max\"\n    held = `calc(1vw + ${n}px)`\n";
    for (value, texts) in [
        (
            "`calc(max(0px, env(safe-area-inset-right) - ${edge}) + 16px)`",
            &["calc(max(0px, env(safe-area-inset-right) - 0px) + 16px)",
              "calc(max(0px, env(safe-area-inset-right) - max(0px, calc((100% - 480px) / 2))) + 16px)"][..],
        ),
        (
            "`calc(${big ? \"1rem\" : \"4vw\"} - 4px)`",
            &["calc(1rem - 4px)", "calc(4vw - 4px)"],
        ),
        (
            "`calc(${big ? \"1rem\" : `${n}px`} - 4vw)`",
            &["calc(1rem - 4vw)", "\"calc(\", \"px - 4vw)\""],
        ),
        ("`min(${live}, 50%)`", &["\"min(max(\", \"px, 1vw), 50%)\""]),
        ("`${head}${tail}`", &["\"calc(20vw - \", \"px)\""]),
        (
            "`${name}(${n}px, 10vw)`",
            &["\"min(\", \"px, 10vw)\"", "\"max(\", \"px, 10vw)\""],
        ),
        (
            "`min(${held}, 50%)`",
            &["min(8px, 50%)", "\"min(calc(1vw + \", \"px), 50%)\""],
        ),
        ("`calc(10vw + -${n}px)`", &["\"calc(10vw + \", \"px)\""]),
        // The source writes the upper bound, which leaves one live number.
        ("size(n, 20)", &["\"clamp(\", \"px, 3vw, 20px)\""]),
    ] {
        for field in ["height", "margin-top"] {
            let plan = compile(value, field, state, store);
            assert_eq!(refusals(&plan), [""; 0], "{field}={value}");
            let links = exact_core_link::emit(&plan).unwrap();
            for text in texts {
                assert!(links.contains(text), "{field}={value}: {text}");
            }
        }
    }
    // A recursive write has no last text.
    let store = "    held = `calc(${held} + 1px)`\n";
    let plan = compile("`min(${held}, 50%)`", "height", state, store);
    assert_eq!(refusals(&plan).len(), 1);
}

/// A guard excuses only the texts it can keep out, not a piece that stands beside them.
#[test]
fn a_guarded_piece_does_not_hide_a_text_without_a_reader() {
    let state = r#"  state big = false
  state held = "8px"
  derive kept = big ? "1em" : "2px"
"#;
    let store = "    held = \"9px\"\n";
    for (value, refused) in [
        ("`calc(${big ? kept : \"3px\"} + 1vw)`", 0),
        ("`calc(10vw + ${big ? held : `${n}em`})`", 1),
        ("`calc(${big ? held : \"1px\"} + ${n}em)`", 1),
        ("(big ? \"3px\" : `calc(${held} + ${n}em)`)", 1),
        ("`calc(${held} + ${big ? \"1em\" : \"2px\"})`", 1),
        // One of the texts is no length, so the parts have to be readable.
        ("`${big ? \"bad\" : \"calc(\"}${n}px + 1vw)`", 1),
    ] {
        let plan = compile(value, "height", state, store);
        assert_eq!(refusals(&plan).len(), refused, "{value}");
    }
}

/// A component's action prop passes its arguments behind those bound at the use.
#[test]
fn a_length_that_an_action_prop_passes_is_linked() {
    for (unit, refused) in [("vw", 0), ("em", 1)] {
        let source = format!(
            r#"component App:
  state n = 1
  state size = "1px"
  action keep(head: string, end: string):
    size = head + end
  view:
    column:
      Pick(end=`${{n}}px)`, pick=keep("calc(2{unit} - "))
      view height=size
component Pick(end: string, pick: action(string)):
  view:
    button "Pick" press=pick(end)
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(refusals(&plan).len(), refused, "{unit}");
        if refused == 0 {
            let links = exact_core_link::emit(&plan).unwrap();
            assert!(links.contains("\"calc(2vw - \", \"px)\""));
        }
    }
}

/// The host passes the reply of a mutation, so the source does not write every text.
#[test]
fn a_length_joined_with_a_reply_is_refused() {
    let reply = r#"component App:
  state size = "1px"
  mutation saved as shape string then landed
  action save:
    send saved = store()
  action landed(end: string):
    size = "calc(2vw - " + end
  view:
    column height=size:
      button "Save" press=save
"#;
    // A press that writes its text does not answer for the reply.
    let both = reply.to_owned() + "      button \"Set\" press=landed(\"4px)\")\n";
    for source in [reply, &both] {
        for (end, refused) in [("+ end", 1), ("+ \"4px)\"", 0)] {
            let plan = contract::compile(&source.replace("+ end", end)).unwrap();
            assert_eq!(refusals(&plan).len(), refused, "{source}");
        }
    }
}

#[test]
fn a_label_for_an_unmounted_length_is_not_refused() {
    for label in [
        "\"Auto (default)\"",
        "\"(none)\"",
        "`(auto ${n}px)`",
        "`(0-${n}px)`",
    ] {
        let source = format!(
            r#"component App:
  state n = 0
  derive size = n == 0 ? {label} : `${{n}}px`
  action more:
    n = n + 1
  view:
    column:
      if n > 0:
        column padding-top=size:
          text "Row"
      button "More" press=more
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(refusals(&plan), [""; 0], "{label}");
    }
}

/// The math table of a product holds no fallback for a segment.
const UNHELD: &str = "calc(env(viewport-segment-width 1 0, 17px) + 1px)";

#[test]
fn a_calculation_that_the_math_table_cannot_hold_is_refused_at_its_property() {
    for field in ["padding-top", "height", "margin-left"] {
        for value in [
            format!("\"{UNHELD}\""),
            format!("(n == 0 ? \"8px\" : \"{UNHELD}\")"),
            format!("(tag.length > 8 ? \"{UNHELD}\" : \"8px\")"),
        ] {
            let [message] = &refusals(&compile(&value, field, "", ""))[..] else {
                panic!("{field}={value}")
            };
            assert!(message.ends_with(&format!("for {field}.")), "{message}");
        }
    }
    // The helper returns one text for its constant argument.
    let source = UNHELD.replace("1px", "${n}px");
    let plan = contract::compile(&format!(
        r#"fn pad(n: number) -> string = `{source}`
component App:
  state n = 0
  action more:
    n = n + 1
  view:
    column padding-top=pad(1):
      button "More" press=more
"#
    ));
    assert_eq!(refusals(&plan.unwrap()).len(), 1);
}

#[test]
fn an_app_that_reads_its_platform_can_keep_a_calculation_for_the_web() {
    let unheld = format!("\"{UNHELD}\"");
    let live = "`calc(env(viewport-segment-width 1 0, 17px) + ${n}px)`";
    for (field, ty, test, refused) in [
        ("platform", "string", "page.platform == \"web\"", 0),
        ("frozen", "bool", "page.frozen", 1),
    ] {
        for (property, web, own, refused) in [
            ("padding-top", "`calc(10vw + ${n}px)`", "`${n}px`", 0),
            ("margin-top", "`calc(10vw + ${n}em)`", "`${n}px`", refused),
            ("height", &unheld, "`${n}px`", refused),
            ("height", live, "`${n}px`", refused),
            // A product links every value of a closed choice before it can start.
            ("height", &unheld, "\"8px\"", 1),
        ] {
            let source = format!(
                r#"type Page = {{
  {field}: {ty},
}}
component App:
  state n = 0
  resource page = exactPage() as shape Page
  action more:
    n = n + 1
  view:
    column {property}=({test} ? {web} : {own}):
      button "More" press=more
"#
            );
            let plan = contract::compile(&source).unwrap();
            assert_eq!(refusals(&plan).len(), refused, "{field} {web} {own}");
            if refused == 0 {
                let links = exact_core_link::emit(&plan).unwrap();
                assert!(!links.contains("styles: None"), "{web}");
            }
        }
    }
}

/// A closed choice clears a declaration it cannot parse and reports it at run time.
#[test]
fn a_closed_choice_keeps_its_invalid_alternative() {
    let derive = "  derive pad = n == 0 ? \"24px\" : \"calc(10vw+8px)\"\n";
    let plan = compile("pad", "padding-top", derive, "");
    assert_eq!(refusals(&plan), [""; 0]);
}

#[test]
fn a_numeric_reader_cannot_cover_a_boolean_or_a_second_input() {
    let source = r#"component App:
  state n = 1
  view:
    column:
      view width=`calc(50% - ${n}px)`
      view width=`calc(50% - ${n == 0}px)`
      view width=`min(${n}px, 20px)`
      view width=`min(${n}px, ${n}px)`
      view width=`calc(${n}% - ${n}px)` height=`calc(${n}% - ${n}px)`
"#;
    let messages = refusals(&contract::compile(source).unwrap());
    assert_eq!(messages.len(), 4, "{messages:?}");
    assert_eq!(
        messages
            .iter()
            .filter(|m| m.ends_with("for width."))
            .count(),
        3
    );
    assert!(messages.iter().any(|m| m.ends_with("for height.")));
}
