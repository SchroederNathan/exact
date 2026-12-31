use super::*;

#[test]
fn apple_visibility_selects_only_hosts_that_can_empty_the_whole_box() {
    for (element, projects) in [
        (r#"text "Measure" visibility="hidden""#, Some(false)),
        (
            r#"text "Label" visibility=(open ? "visible" : "hidden")"#,
            Some(true),
        ),
        (
            r#"button "Go" visibility=(open ? "visible" : "hidden")"#,
            Some(true),
        ),
        (
            r#"column visibility=(open ? "visible" : "hidden"):
      button "Status" press=toggle -exact-menu="status""#,
            None,
        ),
        (
            r#"column visibility=(open ? "visible" : "hidden"):
      row role="toolbar" toolbarPlacement="bottom":
        button "Close" press=toggle"#,
            None,
        ),
        (
            r#"column visibility=(open ? "visible" : "hidden"):
      column navigationScroll="content""#,
            None,
        ),
        (
            r#"row role="toolbar" toolbarPlacement="bottom":
      button "Close" press=toggle visibility=(open ? "visible" : "hidden")"#,
            None,
        ),
        (
            r#"button visibility=(open ? "visible" : "hidden"):
      text "Caption" visibility="visible""#,
            None,
        ),
        (
            r#"column visibility="hidden":
      input aria-label="Name""#,
            None,
        ),
        (
            r#"text:
      text "Run" visibility=(open ? "visible" : "hidden")"#,
            None,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state open = true\n  action toggle:\n    open = !open\n  view:\n    {element}\n"
        ))
        .unwrap();
        for emit in [emit_uikit, emit_appkit] {
            let result = emit(&plan, false, false, true, false);
            if let Some(expected) = projects {
                assert_eq!(
                    result.unwrap().contains("with_apple_visibility"),
                    expected,
                    "{element}"
                );
            } else {
                assert!(result.is_err_and(|e| e.contains("visibility")), "{element}");
            }
        }
    }
}

#[test]
fn apple_visibility_keeps_native_tab_items_together() {
    let source = r#"routes nav:
  tab inbox "/"
  tab settings "/settings"
component App:
  state open = true
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}`:
      column flex=1 navigationKey=`${top(nav).id}`:
        text "Page"
      row role="tablist":
        row role="tab" press=pick("inbox"):
          image "symbol:home"
          text "Inbox"
        row role="tab" press=pick("settings"):
          image "symbol:settings"
          text "Settings"
"#;
    for target in [
        r#"role="tablist""#,
        r#"role="tab""#,
        r#"image "symbol:home""#,
    ] {
        let bound = source.replacen(
            target,
            &format!(r#"{target} visibility=(open ? "visible" : "hidden")"#),
            1,
        );
        let plan = contract::compile(&bound).unwrap();
        assert!(crate::plan_uses_native_tab_bar(&plan));
        let result = emit_uikit(&plan, true, false, true, false);
        assert!(result.is_err_and(|e| e.contains("visibility")), "{target}");
        emit_appkit(&plan, true, false, true, false).unwrap();
        let drawn = bound.replace(r#"role="tablist""#, r#"role="tablist" appearance="none""#);
        let plan = contract::compile(&drawn).unwrap();
        emit_uikit(&plan, true, false, true, false).unwrap();
    }
}
