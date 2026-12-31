use exact_macos::{
    build::{emit_links, select_for_plan},
    MacosAppConfig,
};

#[test]
fn only_plans_with_selectable_plain_tabs_or_radios_link_a_strip() {
    let cfg = MacosAppConfig::defaults_for("tabs");
    let tabs = r#"component App:
  view:
    row role="tablist":
      button role="tab" aria-selected=true:
        text "Day"
      button role="tab" aria-selected=false:
        text "Week"
"#;
    let selects_segments = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let selected = select_for_plan(&plan, &cfg, true);
        let links = emit_links(&selected).1;
        assert_eq!(
            links.contains("class MacChoiceBox:"),
            selected.choice_states
        );
        assert_eq!(
            links.contains("typealias MacChoiceBox = MacDisclosureBox"),
            !selected.choice_states
        );
        links.contains("MacTabStrip")
    };
    assert!(!selects_segments(
        "component App:\n  view:\n    text \"Hello\"\n"
    ));
    assert!(selects_segments(tabs));
    let radios = tabs
        .replace("tablist", "radiogroup")
        .replace("role=\"tab\"", "role=\"radio\"")
        .replace("aria-selected", "aria-checked");
    assert!(selects_segments(&radios));
    assert!(!selects_segments(
        &radios.replace("aria-checked", "aria-selected")
    ));
    assert!(!selects_segments(&radios.replace("radiogroup", "group")));
    let custom = radios.replace(r#"role="radio""#, r#"role="radio" appearance="none""#);
    assert!(!selects_segments(&custom));
    for source in [tabs, &radios] {
        let (view, group) = source.split_once("view:\n").unwrap();
        let group: String = group.lines().map(|l| format!("  {l}\n")).collect();
        let own = group.replace("row ", "row appearance=\"none\" ");
        assert!(selects_segments(&format!(
            "{view}view:\n    column:\n{group}{own}"
        )));
    }
    let mixed = r#"component App:
  view:
    column:
      row role="tablist":
        button role="tab" aria-selected=true:
          text "Day"
        button role="tab" aria-selected=false:
          text "Week"
      row role="radiogroup" appearance="none":
        button role="radio" aria-checked=true:
          text "All"
        button role="radio" aria-checked=false:
          text "Open"
"#;
    let selected = select_for_plan(&contract::compile(mixed).unwrap(), &cfg, true);
    assert!(selected.tab_strips && !selected.radio_strips);
    assert!(!selects_segments(&tabs.replace("tablist", "group")));
    assert!(!selects_segments(&tabs.replace(
        r#"role="tablist""#,
        r#"role="tablist" appearance="none""#
    )));
}

#[test]
fn a_sidebar_links_the_menus_and_drops_that_its_tabs_use() {
    let cfg = MacosAppConfig::defaults_for("tabs");
    let links = |adaptive: bool, page: &str, tab: &str| {
        let place = match adaptive {
            true => " toolbarPlacement=\"sidebar-adaptable\"",
            false => "",
        };
        let source = format!(
            r#"routes nav:
  tab library "/"
  tab review "/review"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main height="100%" navigationKey=`${{top(nav).id}}`:
      column {page} flex=1 navigationKey=`${{top(nav).id}}`:
        link href="/review" draggable=true dataTransfer=DataTransfer(text="Rain", type="x-exact/card", data="c1"):
          text "Rain"
      column id="options" popover="auto" role="menu":
        button "Settings" press=pick("review") popovertarget="options" popovertargetaction="hide"
      row role="tablist"{place}:
        button role="tab" aria-selected=(nav.tab == "library") press=pick("library"):
          image "symbol:book"
          text "Library"
        button role="tab" aria-selected=(nav.tab == "review") press=pick("review") {tab}:
          image "symbol:star"
          text "Review"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let links = emit_links(&select_for_plan(&plan, &cfg, true)).1;
        [
            "extension MacTabList {\n  override func rightMouseDown",
            "validateDrop",
        ]
        .map(|code| links.contains(code))
    };
    let menu = "contextPopover=\"options\"";
    let drop = "dropAccept=\"x-exact/card\" drop=pick(\"review\")";
    let action = r#"contextmenu=pick("review")"#;
    assert_eq!(
        links(true, &format!("{menu} {action} {drop}"), ""),
        [false, false]
    );
    assert_eq!(links(true, "", action), [true, false]);
    assert_eq!(links(true, "", ""), [false, false]);
    assert_eq!(links(true, "", menu), [true, false]);
    assert_eq!(links(true, "", drop), [false, true]);
    assert_eq!(links(false, "", &format!("{menu} {drop}")), [false, false]);
}

#[test]
fn only_plans_with_an_expanded_state_link_it() {
    let cfg = MacosAppConfig::defaults_for("disclosure");
    let speaks = |view: &str| {
        let source =
            format!("component App:\n  state more = false\n  action flip:\n    more = !more\n  view:\n{view}");
        let plan = contract::compile(&source).unwrap();
        let links = emit_links(&select_for_plan(&plan, &cfg, true)).1;
        let linked = links.contains("class MacDisclosureBox:");
        assert_eq!(links.contains("let macExpandedMask:"), linked);
        assert_eq!(
            links.contains("typealias MacDisclosureBox = SceneBoxView"),
            !linked
        );
        linked
    };
    assert!(speaks(
        "    button \"More\" press=flip aria-expanded=more\n"
    ));
    assert!(speaks(
        "    details open=more toggle=flip:\n      summary \"More\"\n      text \"Body\"\n"
    ));
    assert!(!speaks("    button \"More\" press=flip\n"));
}

#[test]
fn only_plans_that_ask_for_a_sidebar_link_one() {
    let cfg = MacosAppConfig::defaults_for("tabs");
    let mut hover = cfg.clone();
    hover.window.auto_hide_toolbar = true;
    let presentation = "willUseFullScreenPresentationOptions";
    for (placement, linked) in [
        ("", false),
        (r#" toolbarPlacement="sidebar-adaptable""#, true),
    ] {
        let source = format!(
            r#"routes nav:
  tab home "/"
  tab more "/more"

component App:
  action go(name: string):
    nav = select(nav, name)
  view:
    column:
      for t in nav.tabs key=t.name:
        column role="tabpanel" id=`panel-${{t.name}}`:
          text t.name
      row role="tablist"{placement}:
        for name in ["home", "more"] key=name:
          button role="tab" aria-controls=`panel-${{name}}` aria-selected=(nav.tab == name) press=go(name):
            image "symbol:star" width=16 height=16
            text name
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &cfg, true);
        assert!(!selected
            .archive_plan
            .product_rustflags()
            .contains(&"exact_mac_sidebar_sections"));
        let links = emit_links(&selected).1;
        assert_eq!(links.contains("class MacTabSidebar"), linked, "{placement}");
        assert!(!links.contains("class SidebarHeading"));
        assert!(!links.contains(presentation));
        let selected = select_for_plan(&plan, &hover, true);
        assert!(selected.router && !selected.nav_chrome);
        let links = emit_links(&selected).1;
        assert_eq!(links.contains(presentation), linked);
    }
    let plan = contract::compile(include_str!("sections/app.contract")).unwrap();
    let selected = select_for_plan(&plan, &cfg, true);
    assert!(selected
        .archive_plan
        .product_rustflags()
        .contains(&"exact_mac_sidebar_sections"));
    let links = emit_links(&selected).1;
    assert!(links.contains("class SidebarHeading"));
    assert!(!links.contains("list.enclosingScrollView?.superview?.needsLayout"));
    assert!(!links.contains("class SidebarContent"));
    assert!(!selected
        .archive_plan
        .product_rustflags()
        .contains(&"exact_sidebar_content"));
    let plan =
        contract::compile(include_str!("../../../../apps/duo-lab/favorites.contract")).unwrap();
    let selected = select_for_plan(&plan, &cfg, true);
    assert!(selected
        .archive_plan
        .product_rustflags()
        .contains(&"exact_sidebar_content"));
    assert!(!selected
        .archive_plan
        .product_rustflags()
        .contains(&"exact_custom_sidebar"));
    let mut content = selected;
    content.native_chain = true;
    let links = emit_links(&content).1;
    assert!(links.contains("class SidebarContent"));
    assert!(links.contains("list.enclosingScrollView?.superview?.needsLayout"));
    assert!(links.contains("content.splitOwner != nil && content.split == nil"));
    let mut origin = content;
    origin.origin = true;
    assert!(!emit_links(&origin).1.contains("class SidebarContent"));
}

#[test]
fn inspector_geometry_requires_a_sheet_sample_without_sidebar_content() {
    let cfg = MacosAppConfig::defaults_for("inspector");
    let plan = contract::compile(include_str!("../mail/inspector.contract")).unwrap();
    let selected = select_for_plan(&plan, &cfg, true);
    assert!(selected.native_chain && selected.route_inspectors);
    let links = emit_links(&selected).1;
    assert!(links.contains("allocation.hierarchy.submit("));
    assert!(!links.contains("content.splitOwner != nil && content.split == nil"));
}

#[test]
fn only_a_tab_reader_moves_a_sidebar_list_off_the_worker() {
    let cfg = MacosAppConfig::defaults_for("tabs");
    let source = concat!(
        include_str!("sidebar/app.contract"),
        r#"
      list virtualized=true width=320 height=80:
        for i in range(30) key=i:
          row height=40:
            text `Entry ${i}`
"#
    );
    let reader = source.replace(
        "component Sidebar:",
        r#"type Bars = { tabBarPlacement: string? }
component Sidebar:
  resource bars = exactGeometry("panel-library") as shape Bars"#,
    );
    for (source, reads) in [(source, false), (reader.as_str(), true)] {
        let plan = contract::compile(source).unwrap();
        let selected = select_for_plan(&plan, &cfg, true);
        assert!(selected.tab_sidebar && selected.virtual_lists);
        assert_eq!(selected.tab_presentation, reads);
        assert_eq!(selected.worker_engine, !reads);
        let (header, swift) = emit_links(&selected);
        assert_eq!(swift.contains("func sampleTabPresentation("), reads);
        for entry in ["next_view_geometry", "update_view_geometry"] {
            assert_eq!(header.contains(entry), reads, "{entry}");
            assert_eq!(
                swift.contains(&format!("let exact_session_{entry} =")),
                reads,
                "{entry}"
            );
        }
    }
}

#[test]
fn only_section_disclosures_link_the_indicator() {
    let cfg = MacosAppConfig::defaults_for("disclosure");
    let button = r#"button "More" press=flip aria-expanded=more"#;
    let list = format!("list listStyle=\"inset-grouped\":\n      section:\n        header:\n          {button}\n        if more:\n          text \"Body\"");
    for (view, section) in [(button, false), (list.as_str(), true)] {
        let source = format!("component App:\n  state more = true\n  action flip:\n    more = !more\n  view:\n    {view}");
        let plan = contract::compile(&source).unwrap();
        let mut selected = select_for_plan(&plan, &cfg, true);
        let indicator = "class SectionIndicator:";
        assert_eq!(emit_links(&selected).1.contains(indicator), section);
        selected.disclosures = false;
        assert!(!emit_links(&selected).1.contains(indicator));
    }
}

#[test]
fn only_a_custom_sidebar_aside_links_custom_sidebar_projection() {
    let config = MacosAppConfig::defaults_for("Sidebar");
    for (attrs, expected) in [
        ("", false),
        (r#"toolbarPlacement="sidebar" appearance="none""#, false),
        (r#"toolbarPlacement="sidebar""#, true),
    ] {
        let source = format!(
            r#"component App:
  view:
    row width="100%" height="100%":
      aside {attrs} aria-label="Sidebar":
        text "Custom"
      column flex=1:
        text "Body"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.custom_sidebar, expected, "{attrs}");
        assert!(!selected.archive_plan.mac_sidebar_sections, "{attrs}");
        assert_eq!(selected.tab_sidebar, expected, "{attrs}");
        let flags = selected.archive_plan.product_rustflags();
        assert_eq!(flags.contains(&"exact_custom_sidebar"), expected, "{attrs}");
        assert!(!flags.contains(&"exact_sidebar_content"), "{attrs}");
        let (_, links) = emit_links(&selected);
        assert_eq!(
            links.contains("private final class MacCustomSidebarHost"),
            expected,
            "{attrs}"
        );
        assert_eq!(
            links.contains("let exact_session_update_owner ="),
            expected,
            "{attrs}"
        );
        assert_eq!(
            links.contains("final class AppRoutePane"),
            expected,
            "{attrs}"
        );
    }
}
