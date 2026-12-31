//! Which hosts honour the properties of bars, their items and their titles.
use super::control_roles::app;

#[test]
fn rename_inline_title_is_an_ios_header_field() {
    let source = include_str!("../../../../apps/apple-navigation/title-editor/app.contract");
    let path = app("", "", source);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    check("ios").unwrap();
    for &host in contract::MODULE_TARGETS.iter().filter(|&&h| h != "ios") {
        let errors = check(host).err().expect("unsupported title editor");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains(r#"toolbarPlacement="title""#)
                    && e.message.contains("page")),
            "{host}: {errors:?}"
        );
    }
    let conditional = source.replace(
        "              input",
        "              if saving != \"\":\n                h2 alpine\n              else:\n                input",
    );
    std::fs::write(&path, conditional).unwrap();
    check("ios").unwrap();
    let tabs = source.replace(
        "              input",
        "              row role=\"tablist\":\n                button \"All\" role=\"tab\"\n              input",
    );
    for invalid in [
        tabs,
        source.replace("Deck name", "  "),
        source.replace("Deck name", ""),
        source.replace(r#"aria-label="Deck name""#, ""),
        source.replace("change=rename(e.params.id)", ""),
        source.replace(
            "input type=\"text\"",
            "h2 \"Other\"\n              input type=\"text\"",
        ),
        source.replace(r#"header toolbarPlacement="editor":"#, "column:"),
    ] {
        let tablist = invalid.contains(r#"role="tablist""#);
        std::fs::write(&path, invalid).unwrap();
        let errors = check("ios").err().expect("invalid title field");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains(r#"toolbarPlacement="title""#)
                    && (!tablist || e.message.contains(r#"role="tablist""#))),
            "{errors:?}"
        );
    }
}

#[test]
fn title_menu_needs_an_ios_action_and_a_native_title() {
    let source = r#"routes nav:
  home "/"
component App:
  state count = 0
  action duplicate:
    count = count + 1
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Deck"
            button "Duplicate" toolbarPlacement="title-menu" press=duplicate
"#;
    let path = app("", "", source);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    let (plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    check("ios").unwrap();
    for &host in contract::MODULE_TARGETS.iter().filter(|&&h| h != "ios") {
        let errors = check(host).err().expect("unsupported title menu");
        let built = contract::check_plan_target(&plan, host, Some(&map), &path).unwrap_err();
        let saved = contract::check_plan_target(&plan, host, None, &path).unwrap_err();
        assert_eq!(built[0].span.line, 13);
        assert_eq!(saved[0].message, built[0].message);
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("title-menu") && e.message.contains("popovertarget")),
            "{host}: {errors:?}"
        );
    }
    std::fs::write(&path, source.replace("h2", "h1")).unwrap();
    let errors = check("ios").err().expect("expanded titles have no menu");
    assert!(errors
        .iter()
        .any(|e| e.message.contains("title-menu") && e.message.contains("h2")));
    let choice =
        "if count == 0:\n              h2 \"Deck\"\n            else:\n              h2 \"Copy\"";
    for title in [
        choice,
        "let name = \"Deck\"\n            h2 name",
        "with style(color=\"#6E6A63\"):\n              h2 \"Deck\"",
        "match stack(nav).at(count):\n              case some(entry):\n                h2 entry.name\n              case none:\n                h2 \"Deck\"",
    ] {
        std::fs::write(&path, source.replace("h2 \"Deck\"", title)).unwrap();
        check("ios").unwrap();
    }
    for style in ["editor", "browser"] {
        let styled = source
            .replace("header:", &format!(r#"header toolbarPlacement="{style}":"#))
            .replace("h2", "h1")
            .replace(
                "button",
                "button \"Bold\" toolbarPlacement=\"center\" press=duplicate\n            button",
            );
        std::fs::write(&path, styled).unwrap();
        check("ios").unwrap();
    }
    for invalid in [
        source.replace("h2 \"Deck\"", &choice.replace("h2 \"Copy\"", "h1 \"Copy\"")),
        source.replace(
            "h2 \"Deck\"",
            "text \"Deck\" role=\"heading\" aria-level=(count + 1)",
        ),
        source.replace("header:", "column:"),
        source.replace("header:", "text \"Before\"\n          header:"),
        source.replace("h2 \"Deck\"", ""),
        source.replace("h2 \"Deck\"", "h2 \"Deck\" display=\"none\""),
        source.replace(
            "h2 \"Deck\"",
            "row role=\"tablist\"\n            h2 \"Deck\"",
        ),
        source.replace("h2 \"Deck\"", "h2 \"Deck\" text-align=\"start\""),
        source.replace("press=duplicate", ""),
        source.replace(
            "button \"Duplicate\"",
            "row:\n              button \"Duplicate\"",
        ),
        source.replace("\"title-menu\"", "(count == 0 ? \"title-menu\" : \"\")"),
    ] {
        std::fs::write(&path, &invalid).unwrap();
        let errors = check("ios").err().unwrap_or_else(|| panic!("{invalid}"));
        assert!(
            errors.iter().any(|e| e.message.contains("title-menu")),
            "{errors:?}"
        );
    }
}

#[test]
fn bar_priority_requires_an_apple_bar_button() {
    let view = r#"routes nav:
  home "/"
component App:
  state count = 0
  action undo:
    count = count + 1
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Edit"
            button "Undo" -exact-visibility-priority="high" press=undo
"#;
    let path = app("", "", view);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    for &host in contract::MODULE_TARGETS {
        if matches!(host, "ios" | "macos") {
            check(host).unwrap();
        } else {
            let errors = check(host).err().expect("unsupported priority");
            assert!(
                errors[0].message.contains("-exact-visibility-priority"),
                "{errors:?}"
            );
        }
    }
    let bottom = view.replace(
        "header:\n            h2 \"Edit\"",
        r#"row role="toolbar" toolbarPlacement="bottom":"#,
    );
    std::fs::write(&path, &bottom).unwrap();
    let (plan, _) = contract::compile_path_source_mapped(&path, &bottom).unwrap();
    check("ios").unwrap();
    assert!(check("macos").is_err());
    assert!(contract::check_plan_target(&plan, "macos", None, &path).is_err());
    for &host in contract::MODULE_TARGETS.iter().filter(|&&h| h != "ios") {
        let errors = check(host).err().expect("unsupported bottom priority");
        assert_eq!(errors.len(), 1, "{host}: {errors:?}");
        assert!(!errors[0].message.contains("macOS"), "{host}: {errors:?}");
    }
    let group = view.replace(
        r#"button "Undo" -exact-visibility-priority="high" press=undo"#,
        r#"row role="group" aria-label="Text size" toolbarPlacement="menu":
              button "Smaller" disabled=true press=undo
              button "Reset" press=undo
              button "Larger" press=undo"#,
    );
    std::fs::write(&path, &group).unwrap();
    for &host in contract::MODULE_TARGETS {
        if matches!(host, "ios" | "macos") {
            check(host).unwrap();
        } else {
            let errors = check(host).err().expect("unsupported compact group");
            assert!(errors
                .iter()
                .any(|e| e.message.contains("toolbarPlacement")));
        }
    }
    let busy = group.replace(
        r#"button "Reset" press=undo"#,
        r#"button press=undo:
                if count == 0:
                  progress aria-label="Resetting"
                text "Reset""#,
    );
    std::fs::write(&path, &busy).unwrap();
    let errors = check("macos").err().expect("compact spinner");
    assert!(errors[0].message.contains("progress"), "{errors:?}");
    std::fs::write(&path, busy.replace(r#" toolbarPlacement="menu""#, "")).unwrap();
    check("macos").unwrap();
    let context = group.replace(
        r#"button "Reset" press=undo"#,
        r#"button "Reset" contextPopover="options" press=undo"#,
    ) + r#"          column id="options" role="menu" popover="auto":
            button "Undo" press=undo
"#;
    std::fs::write(&path, &context).unwrap();
    check("ios").unwrap();
    let errors = check("macos").err().expect("compact context menu");
    assert!(errors[0].message.contains("contextPopover"), "{errors:?}");
    let (plan, _) = contract::compile_path_source_mapped(&path, &context).unwrap();
    assert!(contract::check_plan_target(&plan, "macos", None, &path).is_err());
    std::fs::write(&path, context.replace(r#" toolbarPlacement="menu""#, "")).unwrap();
    check("macos").unwrap();
    for invalid in [
        group.replace("header:", "column:"),
        group.replace("row role", r#"row flex-direction="column" role"#),
        format!(
            "style Vertical:\n  flex-direction=\"column\"\n{}",
            group.replace("row role", "row class=Vertical role")
        ),
        group.replace("row role", "column role"),
        group.replace(r#"aria-label="Text size""#, ""),
    ] {
        std::fs::write(&path, invalid).unwrap();
        for host in ["ios", "macos"] {
            assert!(check(host).is_err(), "{host}");
        }
    }
    let centered = view.replace(
        r#"-exact-visibility-priority="high""#,
        r#"toolbarPlacement="center""#,
    );
    for role in ["editor", "browser"] {
        let source = centered.replace("header:", &format!(r#"header toolbarPlacement="{role}":"#));
        std::fs::write(&path, &source).unwrap();
        check("ios").unwrap();
        for &host in contract::MODULE_TARGETS.iter().filter(|&&h| h != "ios") {
            let errors = check(host).err().expect("unsupported header style");
            assert!(
                errors.iter().any(|e| e.message.contains(role)),
                "{host}: {errors:?}"
            );
        }
        std::fs::write(&path, source.replace("header ", "column ")).unwrap();
        assert!(check("ios").is_err());
    }
    std::fs::write(&path, centered).unwrap();
    assert!(check("ios").is_err());
    for placement in ["pinned-trailing", "overflow"] {
        let source = view.replace(
            r#"-exact-visibility-priority="high""#,
            &format!(r#"toolbarPlacement="{placement}""#),
        );
        for invalid in [
            source.replace("header:", "column:"),
            source.replace(
                "header:\n            h2 \"Edit\"",
                r#"row role="toolbar" toolbarPlacement="bottom":"#,
            ),
        ] {
            std::fs::write(&path, invalid).unwrap();
            let errors = check("ios").err().expect("misplaced command");
            assert!(
                errors
                    .iter()
                    .all(|e| e.message.contains("first native header")
                        && !e.message.contains("bottom")),
                "{errors:?}"
            );
        }
        std::fs::write(&path, source).unwrap();
        check("ios").unwrap();
        for &host in contract::MODULE_TARGETS.iter().filter(|&&h| h != "ios") {
            let errors = check(host).err().expect("unsupported placement");
            assert!(
                errors.iter().any(|e| e.message.contains(placement)),
                "{host}: {errors:?}"
            );
        }
    }
    let menu = view.replace(
        r#"-exact-visibility-priority="high" press=undo"#,
        r#"toolbarPlacement="overflow" popovertarget="actions"
          column id="actions" popover="auto" role="menu":
            button "Restore" press=undo"#,
    );
    std::fs::write(&path, menu).unwrap();
    check("ios").unwrap();
    for invalid in [
        view.replace("high", "urgent"),
        view.replace("header:", "column:"),
    ] {
        std::fs::write(&path, invalid).unwrap();
        let errors = check("ios").err().expect("invalid bar priority");
        assert!(
            errors[0].message.contains("-exact-visibility-priority"),
            "{errors:?}"
        );
    }
}

#[test]
fn bar_axis_requires_an_ios_bar_item() {
    let view = r#"routes nav:
  home "/"
component App:
  state reset = false
  action play:
    reset = !reset
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Review"
            button "12 of 40" press=play -exact-bar-axis="horizontal-only"
          row role="toolbar" toolbarPlacement="bottom":
            button "Play" press=play -exact-bar-axis=(reset ? "automatic" : "vertical-preferred")
"#;
    let path = app("", "", view);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    let (plan, map) = contract::compile_path_source_mapped(&path, view).unwrap();
    for &host in contract::MODULE_TARGETS {
        let saved = contract::check_plan_target(&plan, host, None, &path);
        if host == "ios" {
            check(host).unwrap();
            saved.unwrap();
        } else {
            let errors = check(host).err().expect("unsupported bar axis");
            assert!(errors[0].message.contains("-exact-bar-axis"), "{errors:?}");
            let built = contract::check_plan_target(&plan, host, Some(&map), &path).unwrap_err();
            assert_eq!(built[0].span.line, 13);
            assert_eq!(saved.unwrap_err()[0].message, built[0].message);
        }
    }
    for invalid in [
        view.replace("horizontal-only", "vertical-only"),
        view.replace("vertical-preferred", "vertcal-preferred"),
    ] {
        std::fs::write(&path, invalid).unwrap();
        let errors = check("ios").err().expect("invalid bar axis");
        assert!(
            errors[0].message.contains(
                r#"`-exact-bar-axis` takes "automatic", "horizontal-only" or "vertical-preferred""#
            ),
            "{errors:?}"
        );
    }
    for invalid in [
        view.replace("role=\"toolbar\" ", ""),
        view.replace("header:", "text \"Before\"\n          header:"),
        view.replace("button \"12 of 40\" press=play", "button \"12 of 40\""),
        view.replace("button \"Play", "column:\n              button \"Play"),
        view.replace("button \"Play", "text \"Other\"\n            button \"Play"),
        format!("{view}          text \"After\"\n"),
        view.replace("header:", "header appearance=\"none\":"),
        view.replace(
            "button \"12",
            "dialog aria-label=\"Actions\":\n              button \"12",
        ),
        view.replace(
            "button \"12",
            "column popover=\"auto\":\n              button \"12",
        ),
        view.replace("header:", "column:"),
    ] {
        std::fs::write(&path, &invalid).unwrap();
        let errors = check("ios").err().unwrap_or_else(|| panic!("{invalid}"));
        assert!(
            errors.iter().any(|e| e.message.contains("-exact-bar-axis")),
            "{errors:?}"
        );
    }
}

#[test]
fn only_an_ios_route_shows_the_title_of_its_back_control() {
    let path = std::path::Path::new("app.contract");
    let view = r#"type Page = { platform: string }
routes nav:
  home "/":
    edit "/edit"
component App:
  resource page = exactPage() as shape Page
  state draft = false
  action cancel:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBackDisplay="text":
          header:
            button "Cancel" id="back" press=cancel
            h2 "Sentence"
          text "Body"
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, view).unwrap();
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        if host == "ios" {
            built.unwrap();
            saved.unwrap();
            continue;
        }
        let built = built.unwrap_err();
        assert_eq!(built[0].span.line, 13);
        assert!(built[0].message.contains("navigationBackDisplay"));
        assert_eq!(saved.unwrap_err()[0].message, built[0].message);
    }
    let display = r#" navigationBackDisplay="text""#;
    let root = (view.replace(display, "")).replace(
        r#"navigationBack="back""#,
        r#"navigationBack="back" navigationBackDisplay="text""#,
    );
    contract::compile(&root).unwrap();
    for manual in [view, &root] {
        contract::compile(&manual.replace(r#" navigationKey=`${top(nav).id}`"#, "")).unwrap();
    }
    let (prefix, _) = view.split_once("        column").unwrap();
    let arms = format!(
        r#"{prefix}        if page.platform == "ios":
          column navigationKey=`${{e.id}}` navigationBackDisplay="text":
            text "Editor"
        else:
          column navigationKey=`${{e.id}}`:
            text "Editor"
"#
    );
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, arms);
    for host in ["ios", "android", "macos"] {
        let admitted = session.check_target(path, Some(host), &mut Default::default());
        assert!(admitted.is_ok(), "{host}: {:?}", admitted.err());
    }
    let chosen = r#" navigationBackDisplay=(draft ? "text" : "automatic")"#;
    contract::compile(&view.replace(display, chosen)).unwrap();
    for (bad, reason) in [
        (view.replace(r#"="text""#, r#"="title""#), "takes \"text\""),
        (
            view.replace(display, &chosen.replace("automatic", "chevron")),
            "takes \"text\"",
        ),
        (
            (view.replace(display, "")).replace("header:", &format!("header{display}:")),
            "belongs on a route",
        ),
        (
            format!(
                "component App:\n  view:\n    main:\n      column navigationKey=\"1\"{display}\n"
            ),
            "belongs on a route",
        ),
    ] {
        let error = contract::compile(&bad).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn customizable_tabs_require_stable_keys_and_ipad() {
    let source = include_str!("../../../../apps/apple-tabs/custom-v1.contract");
    let path = app("", "", source);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    check("ios").unwrap();
    for host in ["macos", "android", "linux", "windows", "web"] {
        let errors = check(host).err().expect("unsupported editor");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("customizable") && e.message.contains("iPadOS 18")),
            "{errors:?}"
        );
    }
    for policy in [
        "default",
        "movable",
        "pinned",
        "optional hideable",
        "optional\thideable",
        "default  hideable",
        "sidebar-only hidden-by-default",
    ] {
        std::fs::write(&path, source.replace("optional", policy)).unwrap();
        check("ios").unwrap();
    }
    let (root, row) = source.split_once("      row role=").unwrap();
    let nested = format!("{root}        row role={}", row.replace("\n", "\n  "));
    let second = format!(
        "{root}      row role={}      row role={row}",
        row.replace("workspace", "first")
    );
    let tabs = row
        .lines()
        .map(|line| {
            line.split_once(" aria-selected")
                .map_or_else(|| line.to_owned(), |(start, _)| format!("{start}:"))
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace("\n  ", "\n");
    let component = format!("Tabs()\ncomponent Tabs:\n  view:\n    row role={tabs}\n");
    for good in [
        format!("{root}      {component}"),
        second.replacen("row role=", r#"row display="none" role="#, 1),
    ] {
        std::fs::write(&path, good).unwrap();
        check("ios").unwrap();
    }
    for (case, bad) in [
        ("route content", nested),
        ("route component", format!("{root}        {component}")),
        ("second bar", second),
        (
            "expression",
            source
                .replace(r#" toolbarPlacement="fixed""#, "")
                .replace(r#" toolbarPlacement="optional""#, "")
                .replace(
                    r#""sidebar-adaptable customizable""#,
                    r#"(nav.tab == "library" ? "sidebar-adaptable customizable" : "")"#,
                ),
        ),
        (
            "search id",
            source.replace(r#"id="search""#, "id=(nav.tab)"),
        ),
        ("tab id", source.replace(r#"id="stats""#, "id=(nav.tab)")),
    ] {
        std::fs::write(&path, bad).unwrap();
        let errors = check("ios").err().expect(case);
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("customizable") && e.message.contains("literal")),
            "{case} {errors:?}"
        );
    }
    for bad in [
        source.replace("id=\"workspace\"", ""),
        source.replace("optional", "fixed hideable"),
        source.replace("optional", "optional pinned"),
        source.replace("sidebar-adaptable customizable", "sidebar-adaptable"),
        source.replace("id=\"stats\"", "id=\"history\""),
        source.replace("id=\"stats\"", ""),
        source.replace("id=\"history\"", "rel=\"search\""),
    ] {
        std::fs::write(&path, bad).unwrap();
        assert!(check("ios").is_err());
    }
}

#[test]
fn compact_tabs_need_visible_sibling_ids_on_ios() {
    let source = include_str!("../../../../apps/duo-lab/compact.contract");
    let path = app("", "", source);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    check("ios").unwrap();
    let refused = |host| {
        let errors = check(host).err().expect("invalid compact tab");
        assert!(
            errors.iter().any(|e| e.message.contains("compact-in")),
            "{errors:?}"
        );
    };
    for host in ["macos", "web", "linux", "windows", "android"] {
        refused(host);
    }
    let dynamic = source.replace("component App:", "type Page = { platform: string }\n\ncomponent App:\n  resource page = exactPage() as shape Page").replace(
        r#""compact-in(library)""#,
        r#"(page.platform == "ios" ? "compact-in(library)" : "")"#,
    );
    std::fs::write(&path, dynamic).unwrap();
    for host in ["ios", "macos", "web", "linux", "windows", "android", "tvos"] {
        let errors = check(host).err().unwrap_or_default();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("compact-in") && e.message.contains("literal")),
            "{host}: {errors:?}"
        );
    }
    let (prefix, history) = source.split_at(
        source
            .find("        button role=\"tab\" id=\"history\"")
            .unwrap(),
    );
    for region in [
        r#"if nav.tab == "history""#,
        r#"for t in ["history"] key=t"#,
    ] {
        let indented = history
            .lines()
            .map(|line| format!("  {line}\n"))
            .collect::<String>();
        std::fs::write(&path, format!("{prefix}        {region}:\n{indented}")).unwrap();
        check("ios").unwrap();
    }
    for broken in [
        source.replace(
            r#"role="tablist""#,
            r#"role="tablist" aria-orientation="vertical""#,
        ),
        source.replace(r#"role="tablist""#, r#"role="tablist" appearance="none""#),
        source.replace(
            r#"role="tablist""#,
            r#"role="tablist" navigationKey="nested""#,
        ),
        source.replace("compact-in(library)", "compact-in(missing)"),
        source.replace("compact-in(library)", "compact-in(history)"),
        source.replace("id=\"stats\"", "id=\"library\""),
        source.replace("id=\"history\"", ""),
        source.replace(
            "id=\"library\"",
            r#"id="library" toolbarPlacement="compact-in(review)""#,
        ),
        source.replace(
            "id=\"library\"",
            r#"id="library" toolbarPlacement="compact-in(history)""#,
        ),
        source.replace("compact-in(library)", "fixed compact-in(library)"),
    ] {
        std::fs::write(&path, broken).unwrap();
        refused("ios");
    }
}

#[test]
fn window_commands_require_stable_ids_and_appkit() {
    let view = r#"type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state selected = false
  state mode = "icons"
  action archive:
    selected = true
  view:
    main:
      row role="toolbar" toolbarPlacement="window" id="mail":
        button "Archive" id="archive" press=archive
        button "Share" id="share" press=archive
"#;
    let path = app("", "", view);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    check("macos").unwrap();
    for host in ["ios", "windows", "linux", "android", "web"] {
        let errors = check(host).err().expect("window toolbar outside macOS");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("route header") && e.message.contains("window")),
            "{errors:?}"
        );
    }
    for mode in ["both", "labels", "icons", "unknown"] {
        let source = view.replace("id=\"mail\"", &format!(r#"id="mail" value="{mode}""#));
        std::fs::write(&path, source).unwrap();
        if mode == "unknown" {
            let errors = check("macos").err().expect("unknown toolbar mode");
            assert!(errors.iter().any(|e| e.message.contains("icons")));
        } else {
            check("macos").unwrap();
        }
    }
    let chosen = view.replace(
        r#"toolbarPlacement="window""#,
        r#"toolbarPlacement=(page.platform == "macos" ? "window" : "")"#,
    );
    for source in [view, &chosen] {
        let dynamic = source.replace(r#"id="mail""#, r#"id="mail" value=mode"#);
        std::fs::write(&path, dynamic).unwrap();
        if source == chosen {
            // A host-neutral compile leaves the placement for platform selection.
            contract::compile_path_ported(&path).unwrap();
        }
        let errors = check("macos").err().expect("dynamic toolbar mode");
        assert!(
            errors.iter().any(|e| e.message.contains("literal value")),
            "{errors:?}"
        );
    }
    std::fs::write(&path, chosen).unwrap();
    for host in ["ios", "windows", "linux", "android", "web", "macos"] {
        let contract::PortCompiled::Ordinary(plan, _) = check(host).unwrap() else {
            unreachable!()
        };
        use exact_core_plan::BindingKey;
        assert_eq!(
            plan.bindings
                .iter()
                .any(|b| b.is_prop(exact_kernel_style::PropId::ToolbarPlacement)
                    && b.direct_text(&plan) == Some("window")),
            host == "macos"
        );
    }
    for invalid in [
        view.replace(
            r#"toolbarPlacement="window""#,
            r#"toolbarPlacement=(selected ? "window" : "")"#,
        ),
        view.replace(r#"role="toolbar""#, ""),
        view.replace(" id=\"mail\"", ""),
        view.replace(" id=\"archive\"", ""),
        view.replace("id=\"share\"", "id=\"archive\""),
        view.replace("    main:", "    main:\n      column:")
            .replace("      row", "        row")
            .replace("        button", "          button"),
    ] {
        std::fs::write(&path, invalid).unwrap();
        let errors = check("macos").err().expect("unstable window toolbar");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("toolbarPlacement")),
            "{errors:?}"
        );
    }
}

#[test]
fn aside_custom_sidebar_compiles_for_all_hosts() {
    let view = r#"component App:
  view:
    row width="100%" height="100%":
      aside toolbarPlacement="sidebar" aria-label="Sidebar":
        text "Sidebar"
      column flex=1:
        text "Body"
"#;
    let path = app("", "", view);
    for host in ["macos", "linux", "windows", "web", "ios"] {
        if let Err(errors) = contract::compile_path_ported_for_target(&path, host) {
            panic!("{host}: {errors:?}");
        }
    }
}
#[test]
fn customizable_header_needs_a_native_bar_and_stable_ids() {
    let source = r#"routes nav:
  home "/"
component App:
  state locked = false
  action toggle:
    locked = !locked
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header id="editor" toolbarPlacement="customizable":
            head title="Editor"
            h2 "Document"
            dialog id="options" aria-label="Options"
            column id="tools" popover="auto"
            button "Share" id="share" press=toggle
            button "Annotate" id="mark" disabled=locked press=toggle
            button "Print" id="print" press=toggle
"#;
    let path = app("", "", source);
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    check("ios").unwrap();
    let refused = |host| {
        let errors = check(host).err().expect("invalid customizable header");
        assert!(
            errors.iter().any(|e| e.message.contains("customizable")),
            "{host}: {errors:?}"
        );
    };
    for &host in contract::MODULE_TARGETS.iter().filter(|&&h| h != "ios") {
        refused(host);
    }
    for invalid in [
        source.replace(r#"id="editor""#, ""),
        source.replace(r#"id="share""#, r#"id="mark""#),
        source.replace(r#"id="print""#, r#"id=(locked ? "print" : "other")"#),
        source.replace(r#"id="mark""#, ""),
        source.replace("header id", "text \"Before\"\n          header id"),
        source.replace("header id", "header appearance=\"none\" id"),
        source.replace("header id", "row id"),
        source.replace("\"customizable\"", r#"(locked ? "customizable" : "")"#),
        source.replace(
            "button \"Print\"",
            "if !locked:\n              button \"Print\"",
        ),
    ] {
        std::fs::write(&path, invalid).unwrap();
        refused("ios");
    }
}

#[test]
fn customizable_header_counts_invokers_and_keeps_back_separate() {
    let source = r#"routes nav:
  home "/":
    edit "/edit"
component App:
  action leave:
    nav = back(nav)
  view:
    main navigationBack="cancel" navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header id="editor" toolbarPlacement="customizable":
            button "Cancel" id="cancel" press=leave
            h2 "Document"
            BUTTON
          dialog id="options" aria-label="Options"
          column id="tools" popover="auto"
"#;
    let path = app("", "", source);
    let check = |item| {
        std::fs::write(&path, source.replace("BUTTON", item)).unwrap();
        contract::compile_path_ported_for_target(&path, "ios")
    };
    check(r#"button "Tools" id="show" popovertarget="tools""#).unwrap();
    check(r#"button "Options" id="open" commandfor="options" command="show-modal""#).unwrap();
    let errors = check("").err().expect("only the system Back button");
    assert!(
        errors.iter().any(|e| e.message.contains("navigationBack")),
        "{errors:?}"
    );
}
