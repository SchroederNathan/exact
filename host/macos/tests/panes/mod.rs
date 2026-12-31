use super::*;

fn exercise(app: impl AsRef<Path>, name: &str, checks: &str) -> tempfile::TempDir {
    let home = build_pane_window(app, name, checks);
    run_window(&home, name, []);
    home
}

fn build_pane_window(app: impl AsRef<Path>, name: &str, checks: &str) -> tempfile::TempDir {
    build_window_fixture(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join(app),
        &workspace_root().join(format!("target/macos-{}", name.to_lowercase())),
        name,
        &[include_str!("PaneChecks.swift"), checks].concat(),
        WindowMode::Visible,
    )
}

#[test]
#[ignore = "hides the library of one Mac window with the menu, its shortcut and the app"]
fn each_window_hides_its_own_pane() {
    let home = exercise("tests/panes", "Panes", include_str!("PaneWindows.swift"));
    for (directory, relaunch) in [("first", false), ("second", false), ("first", true)] {
        let args = [
            "--exact-background",
            "--exact-probe",
            "layout.json",
            "--exact-settings-dir",
            directory,
        ];
        run_window(
            &home,
            "Panes",
            args.into_iter().chain(relaunch.then_some("--relaunch")),
        );
    }
    run_window(&home, "Panes", ["--relaunch"]);
    check_split_failures(home.path());
}

fn check_split_failures(root: &Path) {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let probe = |directory: &str, save: bool, reason: &str| {
        let args = [
            "--exact-background",
            "--exact-probe",
            "probe.json",
            "--exact-settings-dir",
            directory,
            "--exact-exit-after-probe",
        ];
        let result = launch_window(
            root,
            "Panes",
            args.into_iter().chain(save.then_some("--save-width")),
        );
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{directory}: {stderr}");
        assert!(stderr.contains(reason), "{directory}: {stderr}");
        assert!(
            !root.join("probe.json").try_exists().unwrap(),
            "{directory}"
        );
    };

    fs::write(root.join("file"), "").unwrap();
    probe("file", false, "choose a directory for --exact-settings-dir");

    for directory in ["linked", "malformed", "locked"] {
        fs::create_dir(root.join(directory)).unwrap();
    }
    for entry in fs::read_dir(root.join("second")).unwrap() {
        let entry = entry.unwrap();
        symlink(entry.path(), root.join("linked").join(entry.file_name())).unwrap();
        fs::write(root.join("malformed").join(entry.file_name()), "invalid").unwrap();
    }
    for directory in ["linked", "malformed"] {
        probe(directory, false, "could not read --exact-settings-dir");
    }

    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o500)).unwrap();
    probe("locked", true, "could not save --exact-settings-dir");
}

#[test]
#[ignore = "switches between a tab with a split and one without in a Mac window"]
fn the_menu_hides_the_pane_of_its_tab_alone() {
    exercise(
        "tests/panes/tabs",
        "PaneTabs",
        include_str!("PaneTabs.swift"),
    );
}

#[test]
#[ignore = "narrows a Mac window with two drawing views until one page covers the other"]
fn a_covered_view_takes_no_frames() {
    exercise(
        "../../apple/tool/tests/native_views/frames",
        "Frames",
        include_str!("FramesWindow.swift"),
    );
}

#[test]
#[ignore = "moves a split route's detail toolbar in an AppKit window"]
fn book_toolbar() {
    exercise(
        "tests/panes/book",
        "LibraryBook",
        include_str!("Book.swift"),
    );
}

#[test]
#[ignore = "centers the default detail's wordmark in a Mac split"]
fn default_toolbar() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(
        dir.join("assets/mark.png"),
        include_bytes!("../../../../game/fixtures/easel/assets/art/tiles.png"),
    )
    .unwrap();
    fs::write(dir.join("app.json"), r#"{"app":{"name":"Decks","id":"org.exact.decks"},"host":{"macos":{"workerEngine":false}}}"#).unwrap();
    fs::write(dir.join("app.contract"), include_str!("decks.contract")).unwrap();
    exercise(dir, "Decks", include_str!("Decks.swift"));
}

#[test]
#[ignore = "compares a split route with a system sidebar in two Mac windows"]
fn sidebar_window() {
    let home = build_pane_window(
        "tests/panes/sidebar",
        "Study",
        include_str!("Sidebar.swift"),
    );
    for size in ["1", "2", "3"] {
        let mut args = vec!["-NSTableViewDefaultSizeMode", size];
        if size == "2" {
            args.extend(["-AppleAccentColor", "4"]);
        }
        run_window(&home, "Study", args);
    }
}

#[test]
#[ignore = "answers a native sheet in an offscreen AppKit window"]
fn confirm_leave() {
    let root = workspace_root();
    exercise_window(
        &root.join("apple/tool/tests/navigation/departure"),
        &root.join("target/macos-departure"),
        "Departure",
        include_str!("Departure.swift"),
        false,
    );
}

#[test]
#[ignore = "answers the same AppKit sheet with a worker-owned editor"]
fn worker_confirm_leave() {
    let root = workspace_root();
    let app = root.join("apple/tool/tests/navigation/departure");
    let directory = tempfile::tempdir_in(root.join("target")).unwrap();
    let fixture = directory.path();
    fs::copy(app.join("app.json"), fixture.join("app.json")).unwrap();
    let mut source = fs::read_to_string(app.join("app.contract")).unwrap();
    source.push_str(
        r#"      list virtualized=true height=100 estimated-item-height=20:
        for n in range(50) key=n:
          row height=20:
            text `${n}`
"#,
    );
    fs::write(fixture.join("app.contract"), source).unwrap();
    let (plan, _) = exact_macos::build::compile_app_plan(fixture).unwrap();
    let config = exact_macos::MacosAppConfig::load(fixture).unwrap();
    assert!(exact_macos::select::select_for_plan(&plan, &config, true).worker_engine);
    exercise_window(
        fixture,
        &root.join("target/macos-departure-worker"),
        "Departure",
        include_str!("Departure.swift"),
        false,
    );
}

#[test]
fn only_editors_that_ask_link_the_departure_sheet() {
    use exact_macos::build::{emit_links, select_for_plan};
    let source = include_str!("../../../../apple/tool/tests/navigation/departure/app.contract");
    let plain = source.replace(r#" -exact-confirm-leave=(draft != "")"#, "");
    let config = exact_macos::MacosAppConfig::load(
        &workspace_root().join("apple/tool/tests/navigation/departure"),
    )
    .unwrap();
    for (app, expected) in [(source, true), (plain.as_str(), false)] {
        let plan = contract::compile(app).unwrap();
        let (header, swift) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(header.contains("answer_departure"), expected);
        assert_eq!(swift.contains("class MacDeparture"), expected);
        assert_eq!(swift.contains("var departure: MacDeparture?"), expected);
    }
}

#[test]
#[ignore = "saves a routed draft through its workspace button in an offscreen window"]
fn workspace_confirm_leave() {
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/panes/save"),
        &workspace_root().join("target/macos-departure-save"),
        "Save",
        include_str!("save/Window.swift"),
        false,
    );
}
