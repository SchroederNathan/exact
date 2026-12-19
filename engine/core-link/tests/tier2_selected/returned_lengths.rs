#[test]
fn padding_links_each_returned_calculation_inside_a_template() {
    let source = r#"component App:
  state split = false
  derive gutter = "max(0px, calc((100% - 480px) / 2))"
  derive edge = split ? "0px" : gutter
  view:
    main viewport-fit="cover":
      view padding-right=`calc(max(0px, env(safe-area-inset-right) - ${edge}) + 16px)`
"#;
    let plan = contract::compile(source).unwrap();
    let links = exact_core_link::emit(&plan).unwrap();
    for inset in ["0px", "max(0px, calc((100% - 480px) / 2))"] {
        assert!(links.contains(&format!("env(safe-area-inset-right) - {inset}) + 16px)")));
    }
    assert!(!links.contains("Op::InputPx"));
}

#[test]
fn live_padding_links_only_the_prefix_used_by_the_returned_template() {
    let compile = |source: &str| {
        let plan = contract::compile(source).unwrap();
        exact_core_link::emit(&plan).unwrap()
    };
    let source = r#"
component App:
  state label = "normal"
  state a = 12
  state b = 16
  view:
    main viewport-fit="cover":
      view padding-top=(label == "calc(env(safe-area-inset-top) + " ? `${a}${b}px)` : "16px")
"#;
    for predicate in [
        r#"label == "calc(env(safe-area-inset-top) + ""#,
        r#""calc(env(safe-area-inset-top) + " != label"#,
    ] {
        let text = source.replace(r#"label == "calc(env(safe-area-inset-top) + ""#, predicate);
        let emitted = compile(&text);
        assert!(!emitted.contains("Op::InputPx"), "{predicate}");
        assert!(!emitted.contains("enable_insets"));
    }
    let live = source.replace(
        source.lines().find(|l| l.contains("padding-top=")).unwrap(),
        r#"      view padding-top=`calc(env(safe-area-inset-top) + ${label == "normal" ? a : b}px)`"#,
    );
    assert!(compile(&live).contains("Op::InputPx"));
}

#[test]
fn unsupported_live_padding_names_the_property_instead_of_losing_every_style() {
    let source = r#"
component App:
  state gap = 16
  view:
    main viewport-fit="cover":
      view height=20 width=40 padding-top=`max(${gap}px, env(viewport-segment-top 1 0, 0px))`
"#;
    let segment = "env(viewport-segment-top 1 0, 0px)";
    let live = format!("`max(${{gap}}px, {segment})`");
    for value in [
        live.clone(),
        format!(r#""{segment}""#),
        format!(r#"(gap > 20 ? "{segment}" : "calc(env(safe-area-inset-top) + 4px)")"#),
        "excessive(gap)".to_owned(),
        format!(r#"(gap > 20 ? "{segment}" : `calc(env(safe-area-inset-top) + ${{gap}}px)`)"#),
        format!(r#"(gap > 20 ? "calc(env(safe-area-inset-top) + 4px)" : {live})"#),
        "fixed(12)".to_owned(),
    ] {
        let helper = format!("fn fixed(n: number) -> string = `max(${{n}}px, {segment})`");
        let excessive = format!(
            r#"fn excessive(gap: number) -> string = (gap > 20 ? "calc(1px{})" : `max(${{gap}}px, 4px)`)"#,
            " + 1px".repeat(32)
        );
        let text = format!("{helper}\n{excessive}\n{}", source.replace(&live, &value));
        let plan = contract::compile(&text).unwrap();
        let Err(message) = exact_core_link::emit(&plan) else {
            panic!("expected a link error for {value}");
        };
        assert!(
            message.contains("padding-top") && message.contains("calculation"),
            "{message}"
        );
    }
}

#[test]
fn a_returned_calculation_keeps_the_live_alternative_in_either_order() {
    let fixed = r#""calc(env(safe-area-inset-top) + 24px)""#;
    let live = "`max(${gap}px, env(safe-area-inset-top))`";
    for branch in [
        format!("shown ? {fixed} : {live}"),
        format!("shown ? {live} : {fixed}"),
        format!("match item {{ case some(n) => {fixed}, case none => {live} }}"),
        format!("shown ? (gap > 4 ? {fixed} : {fixed}) : {live}"),
    ] {
        let source = format!(
            r#"component App:
  state shown = false
  state gap = 16
  state item = some(2)
  view:
    main viewport-fit="cover":
      view padding-top=({branch})
"#
        );
        let p = contract::compile(&source).unwrap();
        let links = exact_core_link::emit(&p).unwrap();
        assert!(links.contains("Op::InputPx"), "{branch}");
        assert!(links.contains("24px"), "{branch}");
    }
}

#[test]
fn only_returned_calculations_must_have_a_linkable_shape() {
    let source = r#"fn edge(on: bool, gap: number, suffix: string) -> string:
  let fixed = "calc(env(safe-area-inset-top) + 24px)"
  let live = `max(${gap}px, env(safe-area-inset-top))`
  on ? fixed : live
component App:
  state gap = 16
  state suffix = "16px)"
  view:
    main viewport-fit="cover":
      view padding-top=edge(gap > 4, gap, suffix)
"#;
    for property in ["padding-top", "top", "width"] {
        let source = source.replace("padding-top", property);
        let emit = |arm: &str| {
            let text = source.replace("on ? fixed : live", arm);
            exact_core_link::emit(&contract::compile(&text).unwrap())
        };
        for arm in [
            "on ? fixed : live",
            "on ? live : fixed",
            "match (on ? some(live) : none) { case some(x) => x, case none => fixed }",
            "match (on ? some(fixed) : none) { case some(x) => x, case none => live }",
        ] {
            let links = emit(arm).unwrap();
            assert!(
                links.contains("Op::InputPx") && links.contains("24px"),
                "{property} {arm}"
            );
        }
        for arm in [
            "`calc(env(safe-area-inset-top) + ${gap}px + ${gap}px)`",
            "`max(${gap}px, ${gap}px, env(safe-area-inset-top))`",
            "`calc(env(safe-area-inset-top) + ${suffix}`",
            r#"on ? `calc(env(safe-area-inset-top) + ${gap}px` + ")" : "4px""#,
            r#"match (on ? some(`calc(${gap}px + ${gap}px)`) : none) { case some(x) => x, case none => fixed }"#,
            r#""calc(4px + " + (on ? `${gap}px + ${gap}` : "8") + "px)""#,
            r#""calc(4px + " + suffix + "px)""#,
            r#"" " + live"#,
            r#""calc" + `(4px + ${gap}px)`"#,
            r#"suffix + `calc(4px + ${gap}px)`"#,
            r#"live.trim()"#,
        ] {
            let message = emit(arm).unwrap_err();
            assert!(message.contains(property), "{message}");
        }
        let links = emit(r#"match (on ? some(live) : none) { case some(x) => x == fixed ? "8px" : "12px", case none => "12px" }"#).unwrap();
        assert!(!links.contains("Op::InputPx") && !links.contains("enable_insets"));
        let links = emit(r#"`calc(${gap}px + ${gap}px)` == suffix ? "8px" : "12px""#).unwrap();
        assert!(!links.contains("Op::InputPx") && !links.contains("enable_insets"));
    }
}

#[test]
fn the_complete_returned_length_obeys_the_calculation_grammar_and_value_budget() {
    fn emit(expression: &str) -> Result<String, String> {
        let source = format!(
            r#"component App:
  state gap = 16
  view:
    main viewport-fit="cover":
      view height=20 padding-top=`{expression}`
"#
        );
        exact_core_link::emit(&contract::compile(&source).unwrap())
    }
    for expression in [
        "max(env(safe-area-inset-top), ${gap}px)",
        "min(${gap}px, env(safe-area-inset-top), 4px)",
        "max(4px, ${gap}px, var(--exact-safe-area-inset-top, 0px))",
        "calc(env(safe-area-inset-top) + ${gap}px + 4px)",
        "calc(env(safe-area-inset-top)  +  ${gap}px)",
        "CALC(${gap}PX + env(safe-area-inset-top))",
        "calc(${gap}px)",
        "calc(/* value */${gap}PX)",
    ] {
        assert!(
            emit(expression).unwrap().contains("Op::InputPx"),
            "{expression}"
        );
    }
    for expression in [
        "calc(env(safe-area-inset-top) + ${gap}rem)",
        "calc(env(safe-area-inset-top) +${gap}px)",
        "calc(env(safe-area-inset-top) * ${gap}px)",
    ] {
        let message = emit(expression).unwrap_err();
        assert!(message.contains("padding-top"), "{message}");
    }
    let plan = contract::compile(
        r#"fn measure(active: bool) -> string = active ? "calc(1px + 1s)" : "4px"
component App:
  state active = true
  view:
    main:
      view width=measure(active)
"#,
    )
    .unwrap();
    let message = exact_core_link::linked_styles(&plan).unwrap_err();
    assert!(
        message.contains("width calculation") && message.contains("calc(1px + 1s)"),
        "{message}"
    );
    assert!(!message.contains("live pixel") && !message.contains("unset"));
    assert_eq!(exact_core_link::emit(&plan).unwrap_err(), message);
    for (depth, valid) in [(31, true), (32, false)] {
        let fallback = format!("{}0px{}", "calc(".repeat(depth), ")".repeat(depth));
        let expression = format!("calc(env(safe-area-inset-top, {fallback}) + ${{gap}}px)");
        assert_eq!(emit(&expression).is_ok(), valid, "{depth}");
    }
    for edge in [
        "env(safe-area-inset-top)",
        "env(safe-area-inset-top, 0px)",
        "var(--exact-safe-area-inset-top, 0px)",
    ] {
        for template in ["calc(EDGE + ${gap}px)", "max(${gap}px, EDGE)"] {
            let expression =
                |terms| template.replace("EDGE", &format!("{edge}{}", " + 1px".repeat(terms)));
            assert!(emit(&expression(30)).unwrap().contains("Op::InputPx"));
            assert!(emit(&expression(31)).unwrap_err().contains("padding-top"));
        }
    }
}

#[test]
fn derived_lengths_keep_returned_terms_and_track_body_resizes_only_for_rem() {
    let source = r#"component App:
  state gap = 12
  state shown = true
  derive shift = `max(${gap}px, env(safe-area-inset-top))`
  derive either = shown ? shift : "calc(env(safe-area-inset-top) + 24px)"
  view:
    main viewport-fit="cover":
      view padding-top=either
"#;
    let emit = |s: &str| exact_core_link::emit(&contract::compile(s).unwrap()).unwrap();
    let links = emit(source);
    assert!(links.contains("Op::InputPx") && links.contains("24px"));
    assert!(!links.contains("BODY_READERS"));
    for other in [
        r#""2rem""#,
        "`${gap}rem`",
        r#""2r" + "em""#,
        r#"`${gap}re` + "M ""#,
        r#""2r" + ("e" + "m")"#,
        r#"`${gap}r` + "e" + "m""#,
    ] {
        let rem = source.replace(r#""calc(env(safe-area-inset-top) + 24px)""#, other);
        let links = emit(&rem);
        assert!(
            links.contains("Op::InputPx") && links.contains("BODY_READERS"),
            "{other}"
        );
    }
    for (other, fixed_em) in [
        (r#""2" + "em""#, true),
        (r#""2e" + "m""#, true),
        (r#"`${gap}p` + "x""#, false),
    ] {
        let text = source.replace(r#""calc(env(safe-area-inset-top) + 24px)""#, other);
        let links = emit(&text);
        assert!(!links.contains("BODY_READERS"), "{other}");
        assert_eq!(links.contains("2em"), fixed_em, "{other}");
    }
}

#[test]
fn a_live_length_follows_the_returned_payload_and_ignores_predicate_strings() {
    fn emit(body: &str) -> Result<String, String> {
        let code = format!(
            r#"type Item = {{ gap: number, word: string }}
component App:
  state gap = 16
  state gaps = [8, 16]
  state on = true
  state choice = some(16)
  state term = some("2rem")
  state item = Item(gap=16, word="2rem")
  derive number = on ? some(gap) : none
  derive record = Item(gap=gap, word=`calc(env(safe-area-inset-top) + ${{gap}}px)`)
  view:
    main viewport-fit="cover":
      {body}
"#
        );
        let p = contract::compile(&code).unwrap_or_else(|e| panic!("{body}: {e:?}"));
        exact_core_link::emit(&p)
    }
    let mut misses = Vec::new();
    let live = "`calc(env(safe-area-inset-top) + ${n}px)`";
    for body in [
        "view padding-top=(match (on ? some(gap) : none) { case some(n) => LIVE, case none => \"3px\" })",
        "view padding-top=(match choice { case some(n) => LIVE, case none => \"3px\" })",
        "view padding-top=(match number { case some(n) => LIVE, case none => \"3px\" })",
        "view right=`calc(env(safe-area-inset-top) + ${item.gap}px)`",
        "view padding-top=`calc(env(safe-area-inset-top) + ${record.gap}px)`",
        "view padding-top=record.word",
        "view padding-top=(match first([record.word]) { case some(v) => v, case none => \"4px\" })",
        "view padding-top=(match first(gaps.map((n, i) => LIVE)) { case some(v) => v, case none => \"4px\" })",
        "for n in [8, 16] key=n:\n        view padding-top=LIVE",
        "for n in range(3) key=n:\n        view padding-top=LIVE",
        "for entry in [item] key=entry.gap:\n        view padding-top=`calc(env(safe-area-inset-top) + ${entry.gap}px)`",
    ] {
        let body = body.replace("LIVE", live);
        if !emit(&body).is_ok_and(|s| s.contains("Op::InputPx") && !s.contains("BODY_READERS")) {
            misses.push(body);
        }
    }
    for body in [
        "view padding-top=(match term { case some(s) => s, case none => \"4px\" })",
        "view padding-top=`${gap}rem`.trim()",
        "view padding-top=(`${gap}rem` + \" \")",
        "view padding-top=item.word",
        "for row in [item] key=row.gap:\n        view padding-top=row.word",
    ] {
        if !emit(body).is_ok_and(|s| s.contains("BODY_READERS")) {
            misses.push(body.into());
        }
    }
    for text in [
        "Item(gap=gap, word=`calc(${gap}px + ${gap}px)`).word",
        "match first([`calc(${gap}px + ${gap}px)`]) { case some(v) => v, case none => \"8px\" }",
        "match first(gaps.map((n, i) => `calc(${n}px + ${gap}px)`)) { case some(v) => v, case none => \"8px\" }",
        "\"ca\" + `lc(env(safe-area-inset-top) + ${gap}px)`",
        r#"on ? "c" + "a" + `lc(12px + ${gap}px)` : "4px""#,
        r#"on ? "m" + "i" + "n(20px, 24px)" : "4px""#,
        "on ? \"e\" + \"nv(safe-area-inset-top)\" : \"4px\"",
        "on ? \"va\" + \"r(--exact-safe-area-inset-top, 0px)\" : \"4px\"",
    ] {
        let body = format!("view padding-top=({text})");
        if !emit(&body).is_err_and(|m| m.contains("padding-top")) {
            misses.push(body);
        }
    }
    let predicates =
        emit("view padding-top=(record.word == item.word ? `${gap}px` : \"4px\")").unwrap();
    assert!(!predicates.contains("BODY_READERS") && !predicates.contains("Op::InputPx"));
    assert!(misses.is_empty(), "{}", misses.join("\n"));
}

#[test]
fn early_returns_keep_later_lengths_and_map_results() {
    use exact_plan::{bytecode::instructions, BindingKind, Opcode, Plan};

    let mut plan = contract::compile(
        r#"fn mapped(gap: number) -> string:
  let options = [gap].map((n, i) => n > 0 ? `max(${n}px, env(safe-area-inset-top))` : "2rem")
  match first(options) { case some(v) => v, case none => "4px" }
component App:
  state enabled = false
  state gap = 3
  action flip:
    enabled = !enabled
    gap = gap + 1
  view:
    main viewport-fit="cover":
      button "Flip" press=flip
      view padding-top=(enabled ? "calc(env(safe-area-inset-top) + 24px)" : mapped(gap))
"#,
    )
    .unwrap();
    let expr = plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == BindingKind::Style && b.id == exact_kernel_style::StyleId::PaddingTop as u16
        })
        .unwrap()
        .expr;
    // Return from the first arm in place of jumping to the shared return.
    // The unreachable bytes preserve every other branch and callback offset.
    let jump = {
        let mut ops = instructions(plan.code(expr)).map(Result::unwrap);
        let base = expr.offset as usize;
        let start = ops.find(|i| i.op == Opcode::Jump).unwrap().pc;
        base + start..base + ops.next().unwrap().pc
    };
    plan.code.to_mut()[jump].fill(Opcode::Return as u8);
    let plan = Plan::decode(&plan.encode()).unwrap();
    let links = exact_core_link::emit(&plan).unwrap();
    assert!(links.contains("24px"));
    assert!(links.contains("Op::InputPx"));
    assert!(links.contains("BODY_READERS"));
}

#[test]
fn returned_slot_initializers_keep_literal_lengths_through_aliases() {
    let source = r#"fn edge(choice: string?, gap: number) -> string:
  match choice { case some(v) => v, case none => `max(${gap}px, env(safe-area-inset-top))` }
component App:
  state gap = 16
  state fixed = some("calc(var(--exact-safe-area-inset-top, 0px) + 24px)")
  state saved = fixed
  derive alias = saved
  action shift:
    gap = 3
  view:
    main viewport-fit="cover":
      button "Shift" press=shift
      view padding-top=edge((gap < 10 ? alias : none), gap)
"#;
    let emit = |text: &str| exact_core_link::emit(&contract::compile(text).unwrap()).unwrap();
    for choice in ["fixed", "saved", "alias"] {
        let links = emit(&source.replace("? alias", &format!("? {choice}")));
        assert!(links.contains("24px"), "{choice}");
        assert!(links.contains("Op::InputPx"), "{choice}");
        assert!(!links.contains("BODY_READERS"), "{choice}");
    }
    let snapshot = source.replace(
        "    gap = 3",
        "    fixed = some(`calc(${gap}px + ${gap}px)`)\n    gap = 3",
    );
    let links = emit(&snapshot);
    assert!(links.contains("24px") && !links.contains("BODY_READERS"));
    let live = snapshot.replace("state saved = fixed", "derive saved = fixed");
    let err = exact_core_link::emit(&contract::compile(&live).unwrap()).unwrap_err();
    assert!(err.contains("padding-top"));
    let written = source.replace("    gap = 3", "    gap = 3\n    saved = some(\"2rem\")");
    let persisted = source.replace("saved = fixed", "saved = fixed persist");
    for text in [written, persisted] {
        let links = emit(&text);
        assert!(links.contains("24px"));
        assert!(links.contains("BODY_READERS"));
    }
}

#[test]
fn returned_slots_keep_only_their_own_action_values() {
    let source = r#"component App:
  state saved = some("calc(env(safe-area-inset-top) + 24px)")
  state other = some("4px")
  state label = ""
  derive alias = other
  action change(gap: number):
    label = `calc(${gap}px + ${gap}px)`
    saved = (gap > 0 ? alias : saved)
  action setFixed:
    other = some("calc(env(safe-area-inset-top) + 12px)")
  action setWord(word: string):
    saved = some(word)
  action setLive(gap: number):
    saved = some(`max(${gap}px, env(safe-area-inset-top))`)
  view:
    main viewport-fit="cover":
      button "Change" press=change(16)
      button "Fixed" press=setFixed
      button "Live" press=setLive(8)
      button "Inset" press=setWord("calc(env(safe-area-inset-top) + 6px)")
      for value in ["calc(env(safe-area-inset-top) + 19px)"] key=value:
        button "Row" press=setWord(value)
      text label
      view padding-top=(match saved { case some(v) => v, case none => "2px" })
"#;
    let emit = |s: &str| exact_core_link::emit(&contract::compile(s).unwrap());
    let links = emit(source).unwrap();
    assert!(links.contains("24px"));
    assert!(links.contains("12px"));
    assert!(links.contains(" + 6px)"));
    assert!(links.contains("19px"));
    assert!(links.contains("Op::InputPx"));
    let invalid = source.replace(
        "max(${gap}px, env(safe-area-inset-top))",
        "calc(${gap}px + ${gap}px)",
    );
    assert!(emit(&invalid).unwrap_err().contains("padding-top"));
}

#[test]
fn returned_action_projections_follow_the_selected_fields_through_a_cycle() {
    let source = r#"type Entry = { word: string, label: string }
component App:
  state gap = 12
  state current = Entry(word="6px", label="seed")
  state rows = [current]
  state saved = "4px"
  action enable:
    current = Entry(word=`calc(env(safe-area-inset-top) + ${gap}px)`, label=`calc(${gap}px + ${gap}px)`)
  action copy:
    rows = [current]
  action shift:
    saved = match first(rows) { case some(entry) => entry.word, case none => saved }
  action restore:
    current = Entry(word=saved, label="restored")
  view:
    column:
      button "Enable" press=enable
      button "Copy" press=copy
      button "Shift" press=shift
      button "Restore" press=restore
      view padding-top=saved
"#;
    let emit = |text: &str| exact_core_link::emit(&contract::compile(text).unwrap());
    for value in ["current.word", "entry.word"] {
        let links = emit(&source.replace("entry.word", value)).unwrap();
        assert!(links.contains("Op::InputPx"), "{value}");
        assert!(links.contains("BODY_READERS"));
    }
    let invalid = source.replace("entry.word", "entry.label");
    assert!(emit(&invalid).unwrap_err().contains("padding-top"));
}

#[test]
fn returned_component_props_use_the_callers_row_and_argument_index() {
    let source = r#"type Entry = { edge: string, label: string }
component App:
  state gap = 8
  state rows = [Entry(edge="calc(env(safe-area-inset-top) + 19px)", label="caption")]
  view:
    column:
      for row in rows key=row.label:
        Panel(label=`calc(${gap}px + ${gap}px)`, edge=row.edge)
      Panel(label="caption", edge=`max(${gap}px, env(safe-area-inset-top))`)
component Panel(label: string, edge: string):
  state saved = edge
  view:
    view padding-top=saved:
      text label
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.component_uses.len(), 2);
    let links = exact_core_link::emit(&plan).unwrap();
    assert!(links.contains(" + 19px)"));
    assert!(links.contains("Op::InputPx"));
}

#[test]
fn forwarded_inset_arguments_follow_curried_positions_and_caller_rows() {
    let source = r#"type Entry = { id: string, word: string }
component App:
  state gap = 12
  state saved = "4px"
  state rows = [Entry(id="fixed", word="calc(env(safe-area-inset-top) + 19px)")]
  action choose(label: string, value: string):
    saved = value
  action ignore(label: string, value: string):
    gap = 9
  view:
    column:
      for row in rows key=row.id:
        Relay(id=row.id, edge=row.word, forward=choose(`calc(${gap}px + ${gap}px)`))
      Relay(id="enable", edge=`calc(env(safe-area-inset-top) + ${gap}px)`, forward=choose("ok"))
      Relay(id="skip", edge=`calc(${gap}px + ${gap}px)`, forward=ignore("skip"))
      view padding-top=saved
component Relay(id: string, edge: string, forward: action(string)):
  view:
    column:
      Choice(id=id, edge=edge, pick=forward)
      Choice(id="other", edge="4px", pick=forward)
component Choice(id: string, edge: string, pick: action(string)):
  view:
    button "Pick" appearance="none" press=pick(edge) testId=id
"#;
    let emit = |text: &str| {
        let plan = contract::compile(text).unwrap();
        assert_eq!(plan.component_use_frames.len(), 5);
        exact_core_link::emit(&plan)
    };
    let links = emit(source).unwrap();
    assert!(links.contains(" + 19px)") && links.contains("Op::InputPx"));
    assert!(links.contains("BODY_READERS"));
    let empty = source.replace("pick(edge)", r#"pick(edge + "")"#);
    assert!(emit(&empty).unwrap().contains("Op::InputPx"));
    let trim = source.replace("pick(edge)", "pick(edge.trim())");
    assert!(emit(&trim).unwrap_err().contains("padding-top calculation"));
    let invalid = source.replace("saved = value", "saved = label");
    assert!(emit(&invalid).unwrap_err().contains("padding-top"));
    let curried = invalid.replace(
        "forward=choose(`calc(${gap}px + ${gap}px)`)",
        "forward=choose(row.word)",
    );
    let links = emit(&curried).unwrap();
    assert!(links.contains(" + 19px)") && !links.contains("Op::InputPx"));
}

#[test]
fn returned_writer_operations_keep_the_selected_projection_until_linking() {
    let source = r#"type Entry = { word: string, label: string }
component App:
  state gap = 12
  state current = Entry(word="6px", label="seed")
  state rows = [current]
  state saved = "4px"
  action enable:
    current = Entry(word=`calc(env(safe-area-inset-top) + ${gap}px)`, label=`calc(${gap}px + ${gap}px)`)
  action copy:
    rows = [current]
  action shift:
    saved = match first(rows) { case some(item) => item.word + "", case none => saved }
  view:
    column:
      button "Enable" press=enable
      button "Copy" press=copy
      button "Shift" press=shift
      view padding-top=saved
"#;
    let shift = |list: &str, body: &str| {
        let text = source
            .replace("first(rows)", &format!("first({list})"))
            .replace(r#"item.word + """#, body);
        exact_core_link::emit(&contract::compile(&text).unwrap())
    };
    let split = r#"current.word.split("|")"#;
    let error = shift(split, "item").unwrap_err();
    assert!(error.contains("padding-top calculation"), "{error}");
    for (list, body) in [
        (split, r#"item == "x" ? "6px" : "4px""#),
        (r#"saved.split("|")"#, "item"),
        (r#""6px".split(current.word)"#, "item"),
    ] {
        let links = shift(list, body).unwrap();
        assert!(!links.contains("Op::InputPx") && !links.contains("enable_insets"));
    }
    let emit = |body: &str| shift("rows", body);
    for expr in [
        r#"item.word + """#,
        r#""" + item.word"#,
        r#"current.word + """#,
        r#"gap > 1 ? item.word + "" : "6px""#,
    ] {
        let links = emit(expr).unwrap();
        assert!(
            links.contains("Op::InputPx") && links.contains("BODY_READERS"),
            "{expr}"
        );
    }
    for expr in [
        "current.word.trim()",
        r#"current.word + " ""#,
        "item.word.trim()",
        "item.word.slice(0, 4)",
        "(gap > 1 ? item.word : saved).trim()",
        r#"" " + item.word"#,
        r#"item.label + """#,
        r#"gap > 1 ? item.word + "" : item.word.trim()"#,
        r#"gap > 1 ? item.label.trim() : "4px""#,
    ] {
        assert!(
            emit(expr).is_err_and(|e| e.contains("padding-top calculation")),
            "{expr}"
        );
    }
    for expr in [
        "saved.trim()",
        r#"saved + " ""#,
        r#"item.label.trim() == "x" ? "6px" : "4px""#,
    ] {
        let links = emit(expr).unwrap();
        assert!(
            !links.contains("Op::InputPx") && !links.contains("enable_insets"),
            "{expr}"
        );
    }
}

#[test]
fn returned_geometry_dimensions_are_numeric_pixel_inputs() {
    let source = r#"component App:
  state saved = "4px"
  action change:
    saved = `calc(8px + ${frame("card").height}px)`
  view:
    main:
      button "Measure" press=change
      view id="card" width=80 height=20
      view padding-top=saved
"#;
    for op in ["frame", "measure"] {
        for field in ["x", "y", "width", "height", "provisional", "unavailable"] {
            let text = source
                .replace("frame(", &format!("{op}("))
                .replace(".height}", &format!(".{field}}}"));
            let plan = contract::compile(&text).unwrap();
            let links = exact_core_link::emit(&plan);
            if matches!(field, "provisional" | "unavailable") {
                assert!(links.unwrap_err().contains("padding-top"));
            } else {
                assert!(links.unwrap().contains("Op::InputPx"), "{op}.{field}");
            }
        }
    }
}

#[test]
fn grouped_pixel_overflow_preserves_the_term_before_or_after_a_live_value() {
    for expression in [
        "calc(env(safe-area-inset-top) + (1e308px + 1e308px) + ${gap}px)",
        "calc(env(safe-area-inset-top) + ${gap}px + (1e308px + 1e308px))",
        "calc(env(safe-area-inset-top) + ${gap}px - (1e308px + 1e308px))",
    ] {
        let source = format!(
            r#"component App:
  state gap = 12
  view:
    main viewport-fit="cover":
      view padding-top=`{expression}`
"#
        );
        let links = exact_core_link::emit(&contract::compile(&source).unwrap()).unwrap();
        assert!(links.contains("Op::PixelSum"), "{expression}");
        assert!(!links.contains(" + inf") && !links.contains(" + -inf"));
    }
}

#[test]
fn splitting_a_rem_unit_after_a_transformed_string_keeps_body_readers() {
    let source = r#"component App:
  state text = "2r"
  view:
    main:
      view width=(text.trim() + "em")
"#;
    for expression in [
        r#"text.trim() + "eM ""#,
        r#"(text + "e").trim() + "M""#,
        r#"text.trim() + "e" + "m""#,
        r#"text.trim() + ("e" + "m")"#,
    ] {
        let text = source.replace(r#"text.trim() + "em""#, expression);
        let emitted = exact_core_link::emit(&contract::compile(&text).unwrap()).unwrap();
        assert!(emitted.contains("BODY_READERS"), "{expression}");
    }
}

#[test]
fn large_open_strings_remain_usable_without_guessing_a_calculation() {
    let source = r#"component App:
  state gap = 12
  state text = "24px"
  view:
    main viewport-fit="cover":
      view height=`calc(env(safe-area-inset-top) + ${gap}px)` width=(EXPR)
"#;
    let emit = |expr: &str| {
        let text = source.replace("EXPR", expr);
        exact_core_link::emit(&contract::compile(&text).unwrap())
    };
    let trim = ".trim()".repeat(65);
    let long = format!("text{trim}");
    let joined = format!(r#"`${{gap}}`{} + "px""#, r#" + "0""#.repeat(65));
    for expr in [
        long.clone(),
        joined,
        format!(r#"{long} == "calc(" ? 8 : 12"#),
    ] {
        assert!(emit(&expr).unwrap().contains("Op::InputPx"));
    }
    assert!(emit(&long).unwrap().contains("BODY_READERS"));
    for expr in [
        format!(r#"gap > 4 ? `calc(${{gap}}px)` : {long}"#),
        format!(r#"`calc(${{gap}}px)`{trim}"#),
        format!(r#""calc" + "(4px)"{trim}"#),
    ] {
        assert!(emit(&expr).unwrap_err().contains("width"), "{expr}");
    }
}
