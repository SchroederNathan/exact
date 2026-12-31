//! Installed packages that need a desktop provider and its grants.

use super::*;

#[test]
fn seeded_focused_text_needs_both_grants_and_a_mac() {
    check_mac_module(
        "desktop-accessibility",
        "focusedTextContext",
        include_str!(
            "../../../modules/schema/src/local/install/desktop-accessibility/example.contract"
        ),
        &["device.desktop-accessibility", "device.global-shortcuts"],
    );
}

#[test]
fn desktop_commands_require_a_mac_and_both_grants() {
    let guide = include_str!("../../../modules/AUTHORING.md");
    let (_, section) = guide.split_once("### Choose a menu command").unwrap();
    let (_, example) = section.split_once("```contract\n").unwrap();
    check_mac_module(
        "desktop-accessibility",
        "menuCommands",
        example.split_once("```").unwrap().0,
        &["device.desktop-accessibility", "device.global-shortcuts"],
    );
}

#[test]
fn seeded_global_pointer_needs_a_desktop_provider_and_its_own_grant() {
    let dir = check_mac_module(
        "global-pointer",
        "presses",
        include_str!("../../../modules/schema/src/local/install/global-pointer/example.contract"),
        &["device.global-pointer"],
    );
    let app = dir.path();
    fs::write(app.join("app.test.contract"), r#"test "Two buttons can go down at the same time":
  answer call "startListening" with true
  answer events "edge" with [at 1 {"kind":"down","screenX":2,"screenY":4,"button":0,"shiftKey":false,"ctrlKey":false,"altKey":false,"metaKey":false,"time":1800000000000}, at 1 {"kind":"down","screenX":2,"screenY":4,"button":2,"shiftKey":false,"ctrlKey":false,"altKey":false,"metaKey":false,"time":1800000000000}]
  tap "record"
  clock +1
  clock +0
  expect state steps == 2
  expect no failures
"#).unwrap();
    for target in ["macos", "windows"] {
        let out = exact_cli::run(&["test".into(), "--target".into(), target.into()], app);
        assert_eq!(out.verdict, Verdict::Pass, "{target}: {:?}", out.findings);
    }
}

#[test]
fn seeded_shortcut_holds_need_a_mac_and_a_grant() {
    check_mac_module(
        "shortcut-holds",
        "shortcutHolds",
        include_str!("../../../modules/schema/src/local/install/shortcut-holds/example.contract"),
        &["device.global-shortcuts"],
    );
}

fn check_mac_module(name: &str, operation: &str, page: &str, grants: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest = app.join("app.json");
    let mut doc = serde_json::json!({"app":{"id":"example.dictation","name":"Dictation"}});
    fs::write(&manifest, doc.to_string()).unwrap();
    let install = ["module", "install", name].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    assert!(include_str!("../../../modules/AUTHORING.md").contains(page));
    fs::write(app.join("app.contract"), page).unwrap();
    doc = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let check = |host: &str| exact_cli::run(&["check".into(), host.into()], app);
    let supported = if name == "global-pointer" {
        &["macos", "windows"][..]
    } else {
        &["macos"][..]
    };
    for &missing in grants {
        let given: Vec<_> = grants.iter().copied().filter(|&g| g != missing).collect();
        doc["grants"] = serde_json::json!(given);
        fs::write(&manifest, doc.to_string()).unwrap();
        for &host in supported {
            let out = check(host);
            assert_ne!(out.verdict, Verdict::Pass, "{host}");
            assert!(
                format!("{:?}", out.findings).contains(missing),
                "{host}: {:?}",
                out.findings
            );
        }
    }
    doc["grants"] = serde_json::json!(grants);
    fs::write(&manifest, doc.to_string()).unwrap();
    for host in ["macos", "web", "ios", "android", "linux", "windows"] {
        let out = check(host);
        let why = format!("{:?}", out.findings);
        if supported.contains(&host) {
            assert_eq!(out.verdict, Verdict::Pass, "{host}: {why}");
            continue;
        }
        assert_ne!(out.verdict, Verdict::Pass, "{host}");
        if name == "global-pointer" {
            let reason = match host {
                "linux" => "Wayland",
                _ => "outside the app",
            };
            assert!(why.contains(reason), "{host}: {why}");
        }
        assert!(
            why.contains(operation) && why.contains("macos"),
            "{host}: {why}"
        );
    }
    dir
}

#[test]
fn login_item_installs_for_each_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.login","name":"Login"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        include_str!("../../../modules/packages/login-item/tests/app.contract"),
    )
    .unwrap();
    let run = |line: &str| {
        let args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        exact_cli::run(&args, app)
    };
    for line in [
        "module install login-item",
        "check macos",
        "check windows",
        "check linux",
    ] {
        let out = run(line);
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    }
    assert!(!app.join("modules").exists());
    for host in ["ios", "android", "web"] {
        let out = run(&format!("check {host}"));
        assert_ne!(out.verdict, Verdict::Pass);
        assert!(
            format!("{:?}", out.findings).contains("@exact/login-item"),
            "{host}: {:?}",
            out.findings
        );
    }
    let typo = run("module install login-typo");
    assert!(format!("{:?}", typo.findings).contains("login-item"));
    for version in ["14.0", "13.0"] {
        let path = app.join("app.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["host"] = serde_json::json!({"macos":{"minimumOS":version}});
        fs::write(path, manifest.to_string()).unwrap();
        let out = run("check macos");
        if version == "14.0" {
            assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        } else {
            assert_ne!(out.verdict, Verdict::Pass);
            let error = format!("{:?}", out.findings);
            assert!(error.contains("requires macOS 14.0"), "{error}");
        }
    }
}
