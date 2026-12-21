use exact_apple_tool::simulator::{simctl, Simulator};
use exact_apple_tool::{root, run_swift, sdk_tool, strings, Result};
use std::fs;
use std::path::{Path, PathBuf};

fn compile_sim_swift(sdk: &str, files: &[&Path], defines: &[&str], out: &Path) -> Result<()> {
    let mut args: Vec<String> = strings(&[
        "swiftc",
        "-parse-as-library",
        "-sdk",
        sdk,
        "-target",
        "arm64-apple-ios16.0-simulator",
        "-swift-version",
        "5",
    ]);
    for define in defines {
        args.push("-D".into());
        args.push((*define).into());
    }
    for file in files {
        args.push(file.display().to_string());
    }
    args.push("-o".into());
    args.push(out.display().to_string());
    run_swift(&args, out.parent().unwrap_or_else(|| Path::new("."))).map(|_| ())
}

fn reveal_sources(tmp: &Path) -> Result<[PathBuf; 7]> {
    let applier = include_str!("../../../swift/Applier.swift");
    let nav = include_str!("../../../swift/Navigation.swift");
    let helpers = super::applier_helpers::extract_applier_animation_helpers(applier);
    let host = &nav[nav.find("  func hostViewController(").unwrap()
        ..nav.find("  func modalEntryController(").unwrap()];
    let top = &nav[nav.find("  func settledTop(").unwrap()..nav.find("  func stagePop(").unwrap()];
    let path = tmp.join("RevealHelpers.swift");
    fs::write(
        &path,
        format!("{helpers}\nextension SessionView {{\n{host}{top}}}\n"),
    )
    .map_err(|e| e.to_string())?;
    let probes = root().join("apple/tool/tests/navigation");
    let swift = root().join("apple/swift");
    Ok([
        path,
        probes.join("BackTransition.swift"),
        probes.join("BarRevealProbe.swift"),
        swift.join("MeasuredPane.swift"),
        swift.join("ArrangementBar.swift"),
        swift.join("ArrangementHost.swift"),
        swift.join("RouteBar.swift"),
    ])
}

#[test]
#[ignore = "exercises passive header readout lifecycle, announcements, pruning, bar layout, and W1 seeds on an iOS simulator"]
fn readout_applier_lifecycle_and_refuses_seeds() -> Result<()> {
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let r = root();
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let links = tmp.path().join("ReadoutLinks.swift");
    fs::write(&links, exact_apple_tool::build::emit_readout_hooks()).map_err(|e| e.to_string())?;
    let files = [
        r.join("apple/swift/ApplierApply.swift"),
        r.join("apple/swift/Chrome.swift"),
        r.join("apple/swift/ChromeReadout.swift"),
        r.join("apple/swift/Accessibility.swift"),
        r.join("apple/swift/ChromeBadge.swift"),
        r.join("apple/swift/NoTestIdentifiers.swift"),
        r.join("apple/tool/tests/navigation/ReadoutApplierProbe.swift"),
        links,
    ];
    let base_defines = ["NAVIGATION", "NAV_CHROME", "ACCESSIBILITY"];
    let hidden_defines = [
        "NAVIGATION",
        "NAV_CHROME",
        "ACCESSIBILITY",
        "ACCESSIBILITY_HIDDEN",
    ];
    let status_defines = [
        "NAVIGATION",
        "NAV_CHROME",
        "ACCESSIBILITY",
        "STATUS_ANNOUNCEMENTS",
        "STATUS_OBSERVATION",
    ];
    let bin = tmp.path().join("readout_applier");
    let bin_hidden = tmp.path().join("readout_applier_hidden");
    let bin_status = tmp.path().join("readout_applier_status");
    let refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    compile_sim_swift(&sdk, &refs, &base_defines, &bin)?;
    compile_sim_swift(&sdk, &refs, &hidden_defines, &bin_hidden)?;
    compile_sim_swift(&sdk, &refs, &status_defines, &bin_status)?;
    let reveal_defines = [
        "NAVIGATION",
        "NAV_CHROME",
        "ACCESSIBILITY",
        "VIEWPORT",
        "SCROLL",
    ];
    let extra = reveal_sources(tmp.path())?;
    let mut reveal = refs.clone();
    reveal.extend(extra.iter().map(PathBuf::as_path));
    let bin_reveal = tmp.path().join("bar_reveal");
    compile_sim_swift(&sdk, &reveal, &reveal_defines, &bin_reveal)?;

    // Also confirm a non-status navigation build (without ChromeReadout.swift) compiles cleanly.
    let no_readout_refs: Vec<&Path> = files
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != 2)
        .map(|(_, p)| p.as_path())
        .collect();
    let no_readout_bin = tmp.path().join("no_readout_compile_check");
    compile_sim_swift(&sdk, &no_readout_refs, &base_defines, &no_readout_bin)?;

    #[derive(Clone, Copy)]
    enum Mode {
        Base,
        Hidden,
        Status,
        Reveal,
    }
    use Mode::*;
    let seeds: &[(&str, &str, Mode, &str, &str, &str)] = &[
        (
            "unrelated-column",
            "ApplierApply.swift",
            Reveal,
            "prevAnim, !whole, !insetBarChanges.isEmpty",
            "prevAnim, !navChanged, !insetBarChanges.isEmpty",
            "another column blocked the page reveal",
        ),
        (
            "prior-column",
            "ApplierApply.swift",
            Reveal,
            "prior?[entry.outlet]?.last { $0.column == entry.column }",
            "prior?[entry.outlet]?.last",
            "another column blocked the page reveal",
        ),
        (
            "search-cover",
            "ApplierApply.swift",
            Reveal,
            "&& coveredSearchRoots(self)?.contains(entry.node) != true",
            "",
            "the detail behind search results animated its bar",
        ),
        (
            "queued-dialog",
            "ApplierApply.swift",
            Reveal,
            "&& !hasActiveDialog(self)",
            "",
            "a queued dialog let the page animate",
        ),
        (
            "replaced-viewport",
            "ApplierApply.swift",
            Reveal,
            "self.viewportCover && ",
            "",
            "a changing viewport joined the bar reveal",
        ),
        (
            "ending-refresh",
            "ApplierApply.swift",
            Reveal,
            " || list.refreshControl?.isRefreshing == true",
            "",
            "a finishing refresh joined the bar reveal",
        ),
        (
            "first-bar-refresh",
            "ApplierApply.swift",
            Reveal,
            "if row.bar != 2, row.scroll != 0,",
            "if old != nil, row.bar != 2, row.scroll != 0,",
            "a first bar animated during refresh completion",
        ),
        (
            "search-title",
            "ApplierApply.swift",
            Reveal,
            "&& (page?.navigationItem.searchController == nil || self.chrome(entry.node)?.large != 1)",
            "",
            "a large search title joined the bar reveal",
        ),
        (
            "packed-removal",
            "ApplierApply.swift",
            Reveal,
            "UInt32(truncatingIfNeeded: $0.key)",
            "UInt32(exactly: $0.key)",
            "a packed node removal left its view mounted",
        ),
        (
            "route-settings",
            "ApplierApply.swift",
            Reveal,
            "syncRouteBarSettings(self, revision, navChanged)",
            "",
            "the page revealed before its bar settings applied",
        ),
        (
            "route-removal",
            "RouteBar.swift",
            Reveal,
            "routeBarItems.contains(item)",
            "routeBarItems.contains(item) && !removed.contains(node)",
            "removing the route hatch kept a stale bar setting",
        ),
        (
            "arrangement-route-recovery",
            "RouteBar.swift",
            Reveal,
            "routeBarItems.contains(item)",
            "routeBarItems.contains(item) && revision.header.whole == 0",
            "a whole revision kept the omitted route setting under a pane",
        ),
        (
            "arrangement-retag",
            "ArrangementHost.swift",
            Reveal,
            "pair.ownerNode != entry.node || ",
            "",
            "a retained visit kept bar settings from its previous root",
        ),
        (
            "arrangement-unbound-item",
            "RouteBar.swift",
            Reveal,
            "routeBarItems.contains(item)",
            "true",
            "recovery reset a navigation item without a route binding",
        ),
        (
            "arrangement-recovery",
            "ArrangementHost.swift",
            Reveal,
            " || revision.header.whole != 0",
            "",
            "pane release restored a route omitted by recovery",
        ),
        (
            "arrangement-inherit",
            "ArrangementBar.swift",
            Reveal,
            "next.apply(to: item, inheriting: original?.1)",
            "next.apply(to: item)",
            "a pane lost the route safe area",
        ),
        (
            "arrangement-route-removal",
            "ArrangementHost.swift",
            Reveal,
            "routes.contains(entry.node)",
            "changed.contains(entry.node)",
            "pane teardown resurrected a removed route",
        ),
        (
            "arrangement-change",
            "ApplierApply.swift",
            Reveal,
            "&& !paneChanges.contains(entry.node)",
            "",
            "a new arrangement animated the old reader",
        ),
        (
            "arrangement-sibling",
            "ApplierApply.swift",
            Reveal,
            "!paneChanges.contains(entry.node)",
            "paneChanges.isEmpty",
            "a sibling arrangement blocked the page reveal",
        ),
        (
            "arrangement-retry",
            "ArrangementHost.swift",
            Reveal,
            ".union(state.bindings.keys)",
            ".union(changed)",
            "unchanged binding lost the returning panes",
        ),
        (
            "arrangement-first-title",
            "ArrangementHost.swift",
            Reveal,
            "!claimed.insert(entry.visit).inserted",
            "false",
            "the surviving arrangement did not inherit the bar and route settings",
        ),
        (
            "arrangement-teardown",
            "ArrangementHost.swift",
            Reveal,
            "changes.insert(pair.ownerNode)",
            "",
            "the bar animated during pane teardown",
        ),
        (
            "arrangement-replacement",
            "ArrangementHost.swift",
            Reveal,
            "!children.elementsEqual(pair.panes.map(\\.node))",
            "false",
            "the bar animated across replacement panes",
        ),
        (
            "arrangement-reader",
            "ArrangementHost.swift",
            Reveal,
            "Arrangements.sync(host, scene, revision, &changes, routeBars)",
            "if revision.scroll_positions.isEmpty { Arrangements.sync(host, scene, revision, &changes, routeBars) }",
            "the bar revealed before selecting the incoming pane",
        ),
        (
            "arrangement-owner",
            "ArrangementHost.swift",
            Reveal,
            "var bars: [(Pair, NavigationBarSettings)] = []",
            "routeBars(); let routeBars = {}; var bars: [(Pair, NavigationBarSettings)] = []",
            "retiring panes restored stale route settings",
        ),
        (
            "arrangement-retained-settings",
            "ArrangementBar.swift",
            Reveal,
            "next.apply(to: item, inheriting: original?.1)",
            "if next.minimization != settings?.minimization || next.adjustment != settings?.adjustment { next.apply(to: item, inheriting: original?.1) }",
            "a sibling push replaced the pane settings",
        ),
        (
            "arranged-bar",
            "Chrome.swift",
            Reveal,
            "!arrangementOwnsBar(self, page)",
            "true",
            "an arranged bar animated the outgoing reader",
        ),
        (
            "covered-bar",
            "ApplierApply.swift",
            Reveal,
            "!snapshot.inert(entry.node) && self.modalEntryGroups().isEmpty",
            "self.modalEntryGroups().isEmpty",
            "a covered page animated its bar",
        ),
        (
            "reparent-owned-readout",
            "ApplierApply.swift",
            Base,
            "if let snapshot, chromeOwnsReadoutView(self, id, object),\n        chromeReadoutRoute(self, id, snapshot) != nil\n      {\n        return target\n      }",
            "if let snapshot { let _ = chromeOwnsReadoutView(self, id, object) }",
            "subsequent mount reparented bar-owned readout into header",
        ),
        (
            "drop-replacement-reproject",
            "ApplierApply.swift",
            Base,
            "itemRoutes.formUnion(readoutRoutes)",
            "_ = readoutRoutes",
            "recreated readout did not update the bar item",
        ),
        (
            "keep-readout-hidden",
            "ApplierApply.swift",
            Base,
            "let readoutHidden = chromeReadoutInert(self, id, snapshot)",
            "let readoutHidden: Bool? = nil",
            "mounted passive readout stayed accessibilityElementsHidden under covered header",
        ),
        (
            "present-access-ignores-readout",
            "Accessibility.swift",
            Base,
            "(inert() ?? chromeReadoutInert(self, id, snapshot) ?? snapshot.inert(id))",
            "(inert() ?? snapshot.inert(id))",
            "presentAccess on readout text update must keep accessibilityElementsHidden false",
        ),
        (
            "project-hidden-ignores-readout",
            "Accessibility.swift",
            Hidden,
            "(inert?(id) ?? chromeReadoutInert(self, id, scene) ?? scene.inert(id))",
            "(inert?(id) ?? scene.inert(id))",
            "mounted passive readout stayed accessibilityElementsHidden under covered header",
        ),
        (
            "status-ignores-readout",
            "Accessibility.swift",
            Status,
            "statusExposed(id, role, in: scene)",
            "accessExposed(id, in: scene)",
            "Frame 1 must announce visible header status readout once",
        ),
        (
            "drop-uncover-remount",
            "Chrome.swift",
            Base,
            "remountReleasedReadoutsHook(self, s)",
            "let _ = s",
            "uncovering header must remount live readout into headerView at its scene frame",
        ),
        (
            "prune-skips-readout-release",
            "Chrome.swift",
            Base,
            "if trackReadouts, item.customView != nil {",
            "if false && trackReadouts, item.customView != nil {",
            "controller pruning must remount surviving readout into headerView at its scene frame",
        ),
        (
            "notify-during-search-restore",
            "Chrome.swift",
            Base,
            "if let nav, cache.restoredBars?.insert(nav) != nil { return }",
            "",
            "search restoration must notify once after layout",
        ),
        (
            "drop-restored-bars",
            "ApplierApply.swift",
            Base,
            "for nav in bars ?? [] { refreshChromeTitles(nil, restored: nav) }",
            "_ = bars",
            "search restoration must notify once after layout",
        ),
        (
            "keep-stale-readout",
            "Chrome.swift",
            Base,
            "chromeReadoutRoute(ui, id, scene) == row.route",
            "true",
            "inactive bar kept the view after a role change",
        ),
        (
            "keep-retired-view",
            "Chrome.swift",
            Base,
            "ui.views[id] === item.customView && ",
            "",
            "inactive bar kept the view after a view replacement",
        ),
        (
            "leave-retired-item",
            "Chrome.swift",
            Base,
            "bar.rightBarButtonItems = remaining(right)",
            "_ = right",
            "inactive bar kept an empty item after a role change",
        ),
        (
            "share-transferred-view",
            "Chrome.swift",
            Base,
            "(cache.itemsByNode[id] as? ProjectedBarButton)?.detachReadout()",
            "",
            "previous controller still owns the transferred view",
        ),
        (
            "hide-custom-view",
            "Chrome.swift",
            Base,
            "view.isUserInteractionEnabled = false",
            "view.isUserInteractionEnabled = false; view.isHidden = true",
            "must be visible with non-empty bounds inside navigation bar",
        ),
        (
            "drop-node-removal-route",
            "Chrome.swift",
            Base,
            "r.table == SceneTable.node.rawValue || ",
            "",
            "node-only removal missed the readout route",
        ),
        (
            "pool-bar-readout",
            "ApplierApply.swift",
            Base,
            "&& (chromeOwnsReadoutView(self, id, view) || !poolRemovedView(id, view))",
            "&& !poolRemovedView(id, view)",
            "bar-owned readout view was pooled",
        ),
    ];
    let mut mutants = Vec::new();
    for &(name, file, mode, old, new, failure) in seeds {
        let (mut seed_refs, defines): (_, &[&str]) = match mode {
            Base => (refs.clone(), &base_defines),
            Hidden => (refs.clone(), &hidden_defines),
            Status => (refs.clone(), &status_defines),
            Reveal => (reveal.clone(), &reveal_defines),
        };
        let target = seed_refs.iter_mut().find(|p| p.ends_with(file)).unwrap();
        let src = fs::read_to_string(*target).map_err(|e| e.to_string())?;
        assert_eq!(src.matches(old).count(), 1, "seed {name}: {old}");
        let seed_path = tmp.path().join(format!("Seed-{name}.swift"));
        fs::write(&seed_path, src.replacen(old, new, 1)).map_err(|e| e.to_string())?;
        *target = &seed_path;
        let mutant = tmp.path().join(format!("readout_applier_{name}"));
        compile_sim_swift(&sdk, &seed_refs, defines, &mutant)?;
        mutants.push((name, mutant, failure));
    }

    let mut sim = Simulator::fresh_named("readout-applier")?;
    let spawn = |p: &Path| simctl(&["spawn", &sim.id, p.to_str().unwrap()]);
    let mut availability = String::new();
    for (label, binary) in [
        ("base", &bin),
        ("hidden", &bin_hidden),
        ("status", &bin_status),
        ("bar reveal", &bin_reveal),
    ] {
        let stdout = spawn(binary)?;
        assert!(
            stdout.contains("READOUT_APPLIER_PASSED"),
            "readout applier probe ({label}) failed:\n{stdout}"
        );
        if label == "bar reveal" {
            availability = stdout;
        }
    }
    for (name, mutant, failure) in mutants {
        if (name.starts_with("route-") && availability.contains("ROUTE_BAR_REQUIRES_IOS_27"))
            || ((name == "arranged-bar" || name.starts_with("arrangement-"))
                && availability.contains("BAR_REVEAL_REQUIRES_IOS_27_1"))
        {
            eprintln!("{name} requires a newer UIKit runtime");
            continue;
        }
        let err = spawn(&mutant)
            .expect_err(&format!("seed {name} must fail"))
            .to_string();
        assert!(
            err.contains(failure),
            "seed {name} should fail with {failure:?}: {err}"
        );
    }
    sim.delete()
}
