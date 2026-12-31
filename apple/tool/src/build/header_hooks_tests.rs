//! What a header, its search field and an inspector link.
use super::*;

#[test]
fn bar_faces_need_both_native_chrome_and_box_paint() {
    for (chrome, appearance, selected) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        let mut hooks = SwiftHooks {
            appearance,
            ..Default::default()
        };
        let mut sources = vec![];
        hooks.select_chrome_badges(chrome, &mut sources);
        let mut out = String::new();
        hooks.emit(&mut out);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("ChromeBadge.swift")),
            selected
        );
        for name in ["func projectChromeBadge(", "func refreshChromeBadges("] {
            assert_eq!(out.contains(name), !selected);
        }
    }
}

#[test]
fn only_header_candidates_link_pinning() {
    for (style, selected) in [
        ("", false),
        (r#"position="relative" top=0"#, false),
        (r#"position="sticky" top=0"#, true),
        (r#"position=(pin ? "sticky" : "static") top=0"#, true),
    ] {
        let plan = contract::compile(&format!(
            r#"
component App:
  state pin = true
  view:
    list listStyle="inset-grouped":
      section:
        header {style}:
          text "Title"
        row:
          text "First"
"#
        ))
        .unwrap();
        let hooks = SwiftHooks {
            appearance: true,
            pinned_headers: crate::selection::pinned_headers(&plan),
            ..Default::default()
        };
        let mut out = String::new();
        hooks.emit(&mut out);
        assert_eq!(
            out.contains("SceneScrollBase = SectionScroll"),
            selected,
            "{style}"
        );
        assert_eq!(
            out.contains("func applySectionHeaders"),
            !selected,
            "{style}"
        );
    }
}

#[test]
fn header_search_selects_the_uikit_editor_only_for_routed_search_fields() {
    let body = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  view:
    main navigationBack="back":
      input type="search" aria-label="Filter"
"#,
    )
    .unwrap();
    assert!(!crate::selection::header_search(&body));
    assert!(!super::super::owner_policy(&body).owner_keyboard);
    for (routes, kind, selected) in [
        ("", "search", false),
        ("routes nav:\n  home \"/\"\n", "text", false),
        ("routes nav:\n  home \"/\"\n", "search", true),
    ] {
        let plan = contract::compile(&format!(
            "{routes}component App:\n  view:\n    main:\n      header:\n        input type=\"{kind}\" aria-label=\"Find\"\n"
        )).unwrap();
        let mut sources = vec![];
        let mut links = String::new();
        let mut hooks = SwiftHooks {
            field: true,
            window_host: true,
            ..Default::default()
        };
        hooks.select_editors(crate::selection::header_search(&plan), true, &mut sources);
        hooks.emit(&mut links);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("HeaderSearch.swift")),
            selected
        );
        assert_eq!(links.contains("func prepareHeaderSearch("), !selected);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("SearchFont.swift")),
            selected
        );
        assert_eq!(links.contains("func preserveSearchFont("), !selected);
        let stack = contract::compile(&format!(
            "routes nav:\n  home \"/\"\ncomponent App:\n  view:\n    main navigationBack=\"back\":\n      header:\n        input type=\"{kind}\" aria-label=\"Find\"\n"
        )).unwrap();
        let policy = super::super::owner_policy(&stack);
        assert_eq!(
            policy.owner_keyboard && policy.keep_height,
            kind == "search"
        );
    }
}

#[test]
fn detail_search_links_the_result_controller_only_when_requested() {
    for (request, selected) in [("", false), ("searchResultsPlacement=\"detail\"", true)] {
        let plan = contract::compile(&format!(
            r#"
routes nav:
  home "/"
component App:
  view:
    main navigationBack="back":
      header:
        input type="search" aria-label="Find" aria-controls="matches" {request}
      column id="matches":
        text "Results"
"#
        ))
        .unwrap();
        let mut hooks = SwiftHooks {
            owner: super::super::owner_policy(&plan),
            field: true,
            window_host: true,
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.select_editors(crate::selection::header_search(&plan), true, &mut sources);
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("SearchResults.swift")),
            selected
        );
        assert_eq!(links.contains("func resultParent("), !selected);
        assert!(links.contains("func usesOwnerKeyboard("));
    }
}

#[test]
fn inspector_adds_a_split_container_and_owner_sampling_only_when_requested() {
    for (attr, split, selected) in [
        ("", true, false),
        ("navigationInspector=true", true, true),
        ("navigationInspector=true", false, false),
    ] {
        let source = format!(
            r#"
routes nav:
  home "/":
    detail "/detail"
    info "/info" detents="large"
component App:
  view:
    main navigationBack="back" navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${{e.id}}` navigationSplit="split":
            text "Home"
        if e.name == "info":
          column navigationKey=`${{e.id}}` navigationPresentation="modal" {attr}:
            text "Info"
"#
        );
        let source = match split {
            true => source,
            false => source.replace(r#" navigationSplit="split""#, ""),
        };
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.route_splits.len(), usize::from(split));
        assert_eq!(
            super::super::window_hooks::route_detent_specs(&plan),
            [(3, vec!["large".to_string()])]
        );
        assert_eq!(plan.route_inspectors.len(), usize::from(!attr.is_empty()));
        if !attr.is_empty() {
            assert_eq!(plan.route_inspectors[0].route.0, 2);
        }
        assert!(crate::selection::inspector_widths(&plan).is_empty());
        if !attr.is_empty() {
            let sized = contract::compile(
                &source.replace("detents=", "width=320 minPane=260 maxPane=420 detents="),
            )
            .unwrap();
            assert_eq!(
                crate::selection::inspector_widths(&sized)
                    .contains("case 3: return (320, 260, 420)"),
                selected
            );
            for window_host in [false, true] {
                let hooks = SwiftHooks {
                    inspector_widths: crate::selection::inspector_widths(&sized),
                    window_host,
                    ..Default::default()
                };
                let mut out = String::new();
                hooks.emit(&mut out);
                assert_eq!(
                    out.contains("func inspectorWidth("),
                    selected && window_host
                );
            }
            assert_eq!(
                exact_apple_stamp::classify::unlinked_inspector_width(&sized).is_some(),
                selected
            );
        }
        let invalid = source.replace(r#"detents="large""#, r#"detents="bogus""#);
        assert_eq!(contract::compile(&invalid).unwrap_err().id, "route-detents");
        let implicit = source.replace(r#" detents="large""#, "");
        let default_plan = contract::compile(&implicit).unwrap();
        assert!(super::super::window_hooks::route_detent_specs(&default_plan).is_empty());
        let mut hooks = SwiftHooks {
            owner: super::super::owner_policy(&plan),
            window_host: true,
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.select_editors(false, false, &mut sources);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("Inspector.swift")),
            selected
        );
        assert_eq!(hooks.owner.enabled && hooks.owner.owner_keyboard, selected);
        for (chrome, appearance) in [(true, true), (true, false), (false, true)] {
            let mut sources = Vec::new();
            hooks.appearance = appearance;
            hooks.select_chrome_badges(chrome, &mut sources);
            assert_eq!(
                sources.iter().any(|p| p.ends_with("InspectorPaint.swift")),
                selected && chrome && appearance
            );
        }
    }
}

#[test]
fn only_single_choices_without_fixed_groups_need_the_bar_popup() {
    for (choice, linked) in [
        ("select:\n  option \"One\" value=\"one\"", true),
        ("select multiple change=choose:\n  option \"One\" value=\"one\" selected=checked", false),
        ("select:\n  optgroup label=\"Modes\":\n    option \"One\" value=\"one\"", false),
        ("select:\n  if checked:\n    optgroup label=\"Modes\":\n      option \"One\" value=\"one\"", true),
    ] {
        let choice = choice.replacen("select", "select aria-label=\"Mode\"", 1).replace('\n', "\n        ");
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
component App:
  state checked = true
  action choose(ids: string[]):
    checked = ids.includes("one")
  view:
    column navigationKey="1":
      header:
        h2 "Style"
        {choice}
"#)).unwrap();
        let controls = crate::selection::headers::controls(&plan);
        assert_eq!(controls.select, linked, "{choice}");
    }
}

#[test]
fn bottom_action_links_prominence_without_a_header() {
    let (hooks, linked) = bottom_action_hooks(PROMINENT, r#"image "symbol:sf/archivebox""#);
    let mut links = String::new();
    hooks.emit(&mut links);
    assert!(links.contains("ButtonFaceOverride.borderedProminent"));
    assert!(linked);
}

const PROMINENT: &str = r#" buttonStyle="bordered-prominent""#;

#[test]
fn bottom_action_links_skip_raster_images() {
    assert!(!bottom_action_hooks("", r#"image "assets/card.png" aria-hidden=true"#).1);
}

#[test]
fn bottom_action_links_skip_spinners() {
    assert!(!bottom_action_hooks(PROMINENT, r#"progress aria-label="Saving""#).1);
}

fn bottom_action_hooks(style: &str, source: &str) -> (SwiftHooks, bool) {
    use crate::selection;
    let plan = contract::compile(&format!(
        r#"routes nav:
  home "/"
component App:
  state saved = false
  action archive:
    saved = true
  view:
    main navigationBack="back":
      row role="toolbar" toolbarPlacement="bottom":
        button press=archive{style}:
          {source}
          text "Archive"
"#
    ))
    .unwrap();
    let mut hooks = SwiftHooks {
        button: selection::native(&plan, "Button"),
        native_hints: true,
        ..Default::default()
    };
    let mut sources = Vec::new();
    hooks.select_chrome_extras(true, &plan, false, &mut sources);
    (
        hooks,
        sources.iter().any(|p| p.ends_with("BottomAction.swift")),
    )
}
