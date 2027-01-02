use super::*;

/// The paths `choose` gives for a directory that says it is this SDK.
fn with_sdk<T>(settings: &str, choose: impl FnOnce(&str) -> T) -> T {
    let sdk = tempfile::tempdir().unwrap();
    fs::write(sdk.path().join("SDKSettings.json"), settings).unwrap();
    choose(sdk.path().to_str().unwrap())
}

fn version(version: &str) -> String {
    format!(r#"{{"Version":"{version}"}}"#)
}

#[test]
fn fold_source_matches_the_selected_sdk() {
    for (sdk, file) in [
        ("26.5", "FoldContinuous.swift"),
        ("27.0.2", "FoldContinuous.swift"),
        ("27.1", "FoldHinge.swift"),
        ("27.10.1", "FoldHinge.swift"),
        ("28", "FoldHinge.swift"),
    ] {
        let source = with_sdk(&version(sdk), fold_sdk_source).unwrap();
        assert!(source.is_file() && source.ends_with(file), "{sdk}");
    }
    for bad in ["{", "{}", r#"{"Version":"27.x"}"#] {
        assert!(with_sdk(bad, fold_sdk_source).is_err(), "{bad}");
    }
    assert!(fold_sdk_source("/no such sdk").is_err());
}

#[test]
fn a_reader_joins_only_a_build_that_uses_it_with_an_sdk_that_has_its_names() {
    for (source, first) in [
        ("fold/BarGuide", "27.2"),
        ("panes/ReservedRegions", "27.1"),
        ("panes/TabSidebar", "27.0"),
        ("resource-usage/ResourceUsage", "27.0"),
        ("swift/ControllerBar", "27.1"),
        ("tool/tests/navigation/WalkBars", "27.1"),
        ("tool/tests/navigation/WalkSheet", "27.0"),
    ] {
        let mut sources = Vec::new();
        sources.sdk_swift(true, source, "").unwrap();
        assert!(sources.is_empty(), "{source} without an SDK");
        for sdk in ["26.4", "27.0", "27.1", "27.2", "28"] {
            let has = sdk >= first;
            for used in [false, true] {
                let mut sources = Vec::new();
                with_sdk(&version(sdk), |sdk| sources.sdk_swift(used, source, sdk)).unwrap();
                assert_eq!(
                    sources.len(),
                    usize::from(used && has),
                    "{source} {sdk} {used}"
                );
                assert!(sources.iter().all(|path| path.is_file()));
            }
        }
    }
}

const DISCLOSURE: &str = "@property (getter=isCollapsedByDefault) BOOL collapsedByDefault;";

/// The hooks and files of a host that uses every reader, with this SDK and `UITabGroup.h`.
fn readers(sdk: &str, header: &str, live: bool) -> (String, Vec<PathBuf>) {
    let plan = contract::compile(
        r#"
routes nav:
  home "/":
    edit "/edit" modal detents="large 300" edgeAttached=true -exact-sheet-placement="trailing"
component App:
  view:
    main:
      text "Home"
"#,
    )
    .unwrap();
    let mut hooks = swift_hooks::SwiftHooks::default();
    hooks.tab_placement = true;
    hooks.bar_axis = true;
    hooks.bar_priority = true;
    hooks.owner.reloadable = live;
    hooks.configure_window_hosts(&plan, true, false, false, false, live);
    let mut sources = vec![root().join("apple/tabs/SidebarSections.swift")];
    if sdk.is_empty() {
        sdk_readers(&mut hooks, &mut sources, "").unwrap();
    } else {
        with_sdk(&version(sdk), |path| {
            let headers = Path::new(path).join("System/Library/Frameworks/UIKit.framework/Headers");
            fs::create_dir_all(&headers).unwrap();
            fs::write(headers.join("UITabGroup.h"), header).unwrap();
            sdk_readers(&mut hooks, &mut sources, path).unwrap();
        });
    }
    let mut links = String::new();
    hooks.emit(&mut links);
    (links, sources)
}

fn linked(sources: &[PathBuf], name: &str) -> bool {
    sources.iter().any(|source| source.ends_with(name))
}

#[test]
fn uikit_readers_join_only_an_sdk_that_declares_their_names() {
    // A runtime guard does not hide a name from the compiler.
    assert!(!include_str!("../../../tabs/SidebarSections.swift").contains("isCollapsedByDefault"));
    for (sdk, header, ios27, axis) in [
        ("", "", false, false),
        ("26.4", "", false, false),
        ("27.0", DISCLOSURE, true, false),
        ("27.1", DISCLOSURE, true, true),
        ("28", DISCLOSURE, true, true),
    ] {
        for live in [false, true] {
            let (links, sources) = readers(sdk, header, live);
            let case = format!("{sdk} {live}");
            assert_eq!(links.contains("item.visibilityPriority ="), ios27, "{case}");
            assert_eq!(links.contains("item.axisBehavior ="), axis, "{case}");
            let placed = links.contains("sheet.preferredPlacement = .trailing");
            assert_eq!(placed, ios27 && !live, "{case}");
            assert!(
                !live || !links.contains("sheet.preferredPlacement"),
                "{case}"
            );
            assert!(
                links.contains("sheet.prefersEdgeAttachedInCompactHeight = true"),
                "{case}"
            );
            assert_eq!(linked(&sources, "tabs/SeparateTab.swift"), ios27, "{case}");
            assert_eq!(
                linked(&sources, "tabs/SidebarCollapse.swift"),
                !header.is_empty(),
                "{case}"
            );
            assert_eq!(
                linked(&sources, "swift/SheetPlacement.swift"),
                ios27 && live,
                "{case}"
            );
            assert!(sources.iter().all(|source| source.is_file()), "{case}");
        }
    }
}

#[test]
fn seeded_one_changed_sdk_fact_flips_only_its_reader() {
    let (links, sources) = readers("27.1", DISCLOSURE, true);

    let renamed = DISCLOSURE.replace("isCollapsedByDefault", "isCollapsed");
    let (same_links, without) = readers("27.1", &renamed, true);
    assert!(linked(&sources, "tabs/SidebarCollapse.swift"));
    assert!(!linked(&without, "tabs/SidebarCollapse.swift"));
    assert_eq!(without.len() + 1, sources.len());
    assert_eq!(same_links, links);

    let (older, same_sources) = readers("27.0", DISCLOSURE, true);
    assert!(links.contains("item.axisBehavior =") && !older.contains("item.axisBehavior ="));
    assert!(older.contains("item.visibilityPriority ="));
    assert_eq!(same_sources, sources);
}

#[test]
fn a_hatch_names_the_sdk_it_needs() {
    let policy = |arrangement, route_bar| swift_hooks::window_hooks::OwnerPolicy {
        arrangement,
        route_bar,
        ..Default::default()
    };
    admit_hatches(&policy(true, true), "").unwrap();
    for sdk in ["26.4", "27.0", "27.1"] {
        for (panes, bar) in [(false, false), (true, false), (false, true), (true, true)] {
            let admitted = with_sdk(&version(sdk), |sdk| admit_hatches(&policy(panes, bar), sdk));
            let refused = (panes || bar) && sdk != "27.1";
            assert_eq!(admitted.is_err(), refused, "{sdk} {panes} {bar}");
            let Err(error) = admitted else { continue };
            let message = error.to_string();
            assert_eq!(message.contains("`arranged-panes`"), panes, "{message}");
            assert_eq!(message.contains("`navigation-bar`"), bar, "{message}");
            assert!(
                message.contains("iOS 27.1 SDK") && message.contains(sdk),
                "{message}"
            );
        }
    }
}
