//! Hosts that show a scroll's shadows past its clip, and the refusal on the others.

#[test]
fn hosts_that_cannot_widen_a_scrolls_clip_refuse_it() {
    let source = r#"component App:
  view:
    scroll overflow-x="scroll" overflow-y="hidden" -exact-scroll-clip-margin=8:
      view width=175 height=120
"#;
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if matches!(host, "web" | "android" | "ios" | "macos") {
            built.unwrap();
            saved.unwrap();
            checked.unwrap();
            continue;
        }
        let refusal = &checked.err().unwrap()[0];
        assert_eq!(refusal.span.line, 3);
        for part in [host, "`-exact-scroll-clip-margin`", "padding-bottom=8"] {
            assert!(refusal.message.contains(part), "{refusal}");
        }
        assert_eq!(saved.unwrap_err()[0].message, refusal.message);
        assert_eq!(built.unwrap_err()[0].message, refusal.message);
    }
}

#[test]
fn the_margin_belongs_to_a_scroll_with_one_axis() {
    let sideways = r#"overflow-x="scroll" overflow-y="hidden""#;
    let page = |tag: &str, words: &str| {
        format!("component App:\n  view:\n    {tag} {words}:\n      text \"Card\"\n")
    };
    let margin = |value: &str| format!("{sideways} -exact-scroll-clip-margin={value}");
    for value in ["0", "8", "64"] {
        contract::compile(&page("scroll", &margin(value))).unwrap();
    }
    for (tag, words) in [
        ("scroll", margin("-1")),
        ("scroll", margin("65")),
        ("scroll", margin("\"8px\"")),
        ("scroll", format!("{} border-radius=4", margin("8"))),
        ("column", margin("8")),
        (
            "scroll",
            r#"overflow="scroll" -exact-scroll-clip-margin=8"#.into(),
        ),
    ] {
        let said = contract::compile(&page(tag, &words)).unwrap_err();
        let said = format!("{said:?}");
        assert!(
            said.contains("-exact-scroll-clip-margin"),
            "{tag} {words}: {said}"
        );
    }
}

#[test]
fn scroller_style_is_a_macos_scroll_preference() {
    let path = std::path::Path::new("app.contract");
    let source = "component App\n  view\n    scroll height=120 -exact-scroller-style=\"overlay\"\n      text \"Notes\"\n";
    for value in ["overlay", "system"] {
        let source = source.replace("overlay", value);
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        for &host in contract::MODULE_TARGETS {
            for locations in [None, Some(&map)] {
                let result = contract::check_plan_target(&plan, host, locations, path);
                if host == "macos" {
                    result.unwrap();
                } else {
                    let error = &result.unwrap_err()[0];
                    assert!(
                        error.message.contains("Remove `-exact-scroller-style`"),
                        "{error}"
                    );
                    if locations.is_some() {
                        assert_eq!(error.span.line, 3);
                    }
                }
            }
        }
    }
    for bad in [
        source.replace("overlay", "legacy"),
        source.replace("scroll ", "column "),
    ] {
        assert!(contract::compile(&bad).is_err());
    }
}

#[test]
fn bottom_bar_names_the_scroll_and_the_hosts_that_reserve_it() {
    let source = r##"component App:
  state compact = true
  state computed = "bottom #books"
  view:
    column position="relative" height=160:
      scroll id=(compact ? "books" : "detail-books") flex=1
      row position="absolute" bottom=0:
        -exact-scroll-content-inset=(compact ? "bottom #books 8px" : "bottom #detail-books 8px")
        text "Review"
"##;
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if matches!(host, "ios" | "macos") {
            built.unwrap();
            saved.unwrap();
            checked.unwrap();
        } else {
            let refusal = &checked.err().unwrap()[0];
            assert_eq!(refusal.span.line, 8);
            for part in [host, "-exact-scroll-content-inset", "below"] {
                assert!(refusal.message.contains(part), "{refusal}");
            }
            assert_eq!(built.unwrap_err()[0].message, refusal.message);
            assert_eq!(saved.unwrap_err()[0].message, refusal.message);
        }
    }
    for invalid in [
        "bottom",
        "bottom #",
        "bottom #books -3px",
        "bottom #books 2",
        "bottom #books 3px 4px",
    ] {
        assert!(contract::compile(&source.replace("bottom #books 8px", invalid)).is_err());
    }
    for invalid in [r#""bottom #detail-books -1px""#, "computed"] {
        let bad = source.replace(r#""bottom #detail-books 8px""#, invalid);
        assert_eq!(
            contract::compile(&bad).err().unwrap().id,
            "lower-attr-value"
        );
    }
}

#[test]
fn a_bottom_bar_takes_a_template_for_its_id() {
    let source = |value: &str| {
        format!(
            r##"component App:
  state visit = 1
  state gap = "8px"
  state wide = true
  view:
    column:
      Items(visit=`${{visit}}`, gap=gap, wide=wide)
      Items(visit="first", gap=gap, wide=wide)
component Items(visit: string, gap: string, wide: bool):
  view:
    column position="relative" height=160:
      list id=`items-${{visit}}` flex=1:
        section:
          row:
            text "Item"
      row position="absolute" bottom=0 -exact-scroll-content-inset={value}:
        text "Add"
"##
        )
    };
    let path = std::path::Path::new("app.contract");
    for value in [
        "`bottom #items-${visit} 8px`",
        "`bottom #items-${visit}`",
        "`bottom #${visit}`",
        "`bottom #${visit}-${visit}-items 0px`",
        "`bottom #items-${wide ? visit : \"all\"} 8px`",
        "`bottom #items ${8}px`",
        "(wide ? `bottom #items-${visit} 8px` : \"bottom #items\")",
    ] {
        let (plan, map) = contract::compile_path_source_mapped(path, &source(value)).expect(value);
        for &host in contract::MODULE_TARGETS {
            let result = contract::check_plan_target(&plan, host, Some(&map), path);
            assert_eq!(result.is_ok(), matches!(host, "ios" | "macos"), "{host}");
        }
    }
    for value in [
        "`${visit}`",
        "`#items-${visit}`",
        "`top #items-${visit}`",
        "`bottom items-${visit}`",
        "`bottom # ${visit}`",
        "`bottom ${visit} 8px`",
        "`bottom #items-${visit} 8`",
        "`bottom #items-${visit} -3px`",
        "`bottom #items-${visit} 8px 4px`",
        "`bottom #items-${visit} ${gap}`",
        "`bottom #items-${visit} 1${visit}px`",
        "`bottom #items ${-3}px`",
        "`bottom #`",
        "(wide ? `bottom #items-${visit} 8` : \"bottom #items\")",
    ] {
        let error = contract::compile(&source(value)).err().expect(value);
        assert_eq!(error.id, "lower-attr-value", "{value}");
        assert!(error.message.contains("`bottom #books-${visit} 8px`"));
    }
}

#[test]
fn a_bottom_bar_accepts_a_template_through_a_defaulted_prop() {
    let source = r##"component App:
  state visit = 1
  view:
    column:
      scroll id=`items-${visit}` flex=1
      Bar(inset=`bottom #items-${visit} 8px`)
      Bar(inset="bottom #other")
component Bar(inset: string = "bottom #items"):
  view:
    row -exact-scroll-content-inset=inset
"##;
    contract::compile(source).unwrap();
    let bad = source.replace("8px", "8");
    assert_eq!(contract::compile(&bad).unwrap_err().id, "lower-attr-value");
}

#[test]
fn a_bottom_bar_checks_the_gap_at_each_call() {
    let source = r##"component App:
  state visit = "first"
  view:
    column:
      Bar(visit=visit, gap=8)
      Bar(visit="other", gap=12)
component Bar(visit: string, gap: number):
  view:
    row -exact-scroll-content-inset=`bottom #items-${visit} ${gap}px`
"##;
    contract::compile(source).unwrap();
    let bad = source.replace("gap=12", "gap=-1");
    assert_eq!(contract::compile(&bad).unwrap_err().id, "lower-attr-value");
}

#[test]
fn macos_refuses_a_bottom_bar_over_a_native_view() {
    let source = r##"use results-table from "local/results"
type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state table = true
  view:
    column:
      column position="relative" height=160:
        row flex=1:
          if table:
            results-table id="results" flex=1
          else:
            scroll id="results" flex=1
        row position="absolute" bottom=0:
          -exact-scroll-content-inset="bottom #results 8px"
          text "Review"
      results-table id="elsewhere" height=40
"##;
    let app = tempfile::tempdir().unwrap();
    let module = app.path().join("modules/results");
    std::fs::create_dir_all(module.join("apple")).unwrap();
    std::fs::write(
        module.join("module.contract"),
        "module:\n  view results-table:\n    prop kind: string?\n",
    )
    .unwrap();
    std::fs::write(module.join("apple/Results.swift"), "class Results {}").unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.results","name":"Results"},"packages":["local/results"]}"#,
    )
    .unwrap();
    let path = &app.path().join("app.contract");
    let refusal = |source: &str, target, mapped: bool| {
        let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
        contract::check_plan_target(&plan, target, mapped.then_some(&map), path)
            .err()
            .map(|errors| errors[0].clone())
    };
    let boundary = source.replace("row position", r#"row navigationKey="2" position"#);
    let named = source.replace("state table", "state name = \"rows\"\n  state table");
    let choice = named.replace(
        r#"results-table id="results""#,
        r#"results-table id=(name.includes("row") ? "results" : "more")"#,
    );
    let conditional = named.replace(
        r##""bottom #results 8px""##,
        r##"(name.includes("row") ? "bottom #results" : "bottom #elsewhere")"##,
    );
    for mapped in [true, false] {
        assert!(refusal(source, "ios", mapped).is_none());
        let refused = refusal(source, "macos", mapped).unwrap();
        for part in ["macos", "`#results`", "below"] {
            assert!(refused.message.contains(part), "{refused}");
        }
        for dynamic in [&conditional, &choice] {
            assert_eq!(
                refusal(dynamic, "macos", mapped).unwrap().message,
                refused.message
            );
        }
        assert!(refusal(&boundary, "macos", mapped).is_none());
        // A template names the view when both read the same value.
        let pane = |id: &str, bar: &str| {
            let source = named.replace(r#"id="results" flex=1"#, &format!("id={id} flex=1"));
            source.replace(r##""bottom #results 8px""##, bar)
        };
        for (id, bar) in [
            ("`table-${name}`", "`bottom #table-${name} 8px`"),
            ("`table-${name}`", "`bottom #table-${name} ${8}px`"),
            (
                "`table-${name}`",
                r#"(some(name) != none ? `bottom #table-${name}` : "bottom #more")"#,
            ),
            (
                "`table-${page.platform}`",
                "`bottom #table-${page.platform} 8px`",
            ),
            (
                "`table-${name}`",
                "(table ? `bottom #table-${name}` : \"bottom #more\")",
            ),
        ] {
            let source = pane(id, bar);
            assert!(refusal(&source, "ios", mapped).is_none());
            let refused = refusal(&source, "macos", mapped).expect(bar);
            assert!(refused.message.contains("`#table-…`"), "{refused}");
        }
        for (id, bar) in [
            ("`table-${name}`", "`bottom #list-${name} 8px`"),
            ("`table-${table}`", "`bottom #table-${name} 8px`"),
        ] {
            assert!(refusal(&pane(id, bar), "macos", mapped).is_none());
        }
        // The item of an inner loop is another value, though both read the nearest item.
        let looped = |id: &str| {
            format!(
                r##"use results-table from "local/results"
component App:
  state names = ["a", "b"]
  view:
    column:
      for name in names key=name:
        column position="relative" height=160:
          for inner in names key=inner:
            results-table id=`table-${{{id}}}` flex=1
          if names.length > 1:
            results-table id=`only-${{name}}` flex=1
          row position="absolute" bottom=0 -exact-scroll-content-inset=`bottom #table-${{name}}`
"##
            )
        };
        assert!(refusal(&looped("inner"), "macos", mapped).is_none());
        let only = looped("inner").replace("bottom #table-", "bottom #only-");
        assert!(refusal(&only, "macos", mapped).is_some());
        // A component that reads its argument twice keeps the value in a local.
        for (value, ty) in [("`${visit}`", "string"), ("visit + 1", "number")] {
            let twice = format!(
                r##"use results-table from "local/results"
component App:
  state visit = 1
  view:
    Pane(visit={value}, gap=8)
component Pane(visit: {ty}, gap: number):
  view:
    column position="relative" height=160:
      results-table id=`${{visit}}-${{visit}}` flex=1
      row position="absolute" bottom=0 -exact-scroll-content-inset=`bottom #${{visit}}-${{visit}} ${{gap}}px`
"##
            );
            let refused = refusal(&twice, "macos", mapped).expect(ty);
            assert!(refused.message.contains("`#…-…`"), "{refused}");
        }
        // The same name outside the bar's parent is no target.
        let apart = source
            .replace("results-table id=\"results\"", "results-table id=\"rows\"")
            .replace("elsewhere", "results");
        assert!(refusal(&apart, "macos", mapped).is_none());
        let nested = source
            .replace(
                "          if table:",
                "          scroll id=\"results\" flex=1\n          column navigationKey=\"2\":",
            )
            .replace(
                "          else:\n            scroll id=\"results\" flex=1\n",
                "",
            );
        assert!(refusal(&nested, "macos", mapped).is_none());
    }
}
