use super::*;
use std::fs;

fn phone() -> HumanSimulator {
    HumanSimulator {
        udid: "PHONE".into(),
        name: "iPhone 17".into(),
        runtime: String::new(),
        state: "Booted".into(),
        device_type: String::new(),
    }
}

fn pairs(rows: &[(&str, &str, &str)]) -> String {
    let rows = rows.iter().enumerate().map(|(at, (phone, watch, state))| {
        let row = serde_json::json!({
            "watch": {"name": format!("Watch {watch}"), "udid": watch, "state": state},
            "phone": {"name": "iPhone 17", "udid": phone, "state": "Booted"},
            "state": "(active, connected)",
        });
        (at.to_string(), row)
    });
    let rows: serde_json::Map<_, _> = rows.collect();
    serde_json::json!({ "pairs": rows }).to_string()
}

#[test]
fn the_watch_is_the_booted_one_that_is_paired_with_the_phone() {
    let find = |rows: &[_]| paired(&pairs(rows), &phone()).unwrap();
    let other = ("OTHER", "A", "Booted");
    let asleep = ("PHONE", "B", "Shutdown");
    let found = find(&[other, asleep, ("PHONE", "C", "Booted")]);
    assert_eq!(found.unwrap().udid, "C");
    let two = [("PHONE", "D", "Booted"), ("PHONE", "C", "Booted")];
    assert_eq!(find(&two).unwrap().udid, "C");
    let active = pairs(&two).replacen("(active", "(inactive", 2);
    let active = active.replacen("(inactive", "(active", 1);
    assert_eq!(paired(&active, &phone()).unwrap().unwrap().udid, "D");
    let gone = pairs(&[asleep]).replace("(active, connected)", "(unavailable)");
    let none = paired(&gone, &phone()).unwrap().unwrap_err();
    assert!(none.contains("simctl pair"), "{none}");
    let boot = find(&[other, asleep]).unwrap_err();
    assert!(boot.contains("`xcrun simctl boot B`"), "{boot}");
    let pair = find(&[other]).unwrap_err();
    assert!(
        pair.contains("`xcrun simctl pair <watch udid> PHONE`"),
        "{pair}"
    );
    assert!(paired("[]", &phone()).is_err());
}

#[test]
fn an_app_without_a_watch_app_asks_nothing_of_the_simulators() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.app","name":"App"}}"#,
    )
    .unwrap();
    let none = Path::new("/none");
    assert_eq!(
        WatchApp::default().follow(app.path(), &phone(), none, none, |_| true),
        None
    );
}

/// An iPhone app that carries its watch app needs no build of it.
#[test]
#[cfg(target_os = "macos")]
fn the_watch_app_starts_once_and_again_after_an_edit_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let manifest = |sync: &str| {
        format!(
            r#"{{"app":{{"id":"org.example.app","name":"App"}},
               "watch":{{"source":"watch.contract","component":"Wrist"{sync}}}}}"#
        )
    };
    let screen = |text: &str| {
        format!("component Wrist:\n  state sets = 0 persist\n  view:\n    column:\n      text \"{text}\"\n")
    };
    let info = |title: &str| {
        format!(
            r#"{{"CFBundleIdentifier":"org.example.app.dev","CFBundleName":"App","CFBundleExecutable":"App",
               "CFBundleShortVersionString":"1.0","CFBundleVersion":"1","Shortcut":"{title}"}}"#
        )
    };
    write(
        "app.contract",
        "component App:\n  state sets = 0 persist\n  view:\n    text \"Phone\"\n",
    );
    write("app.json", &manifest(""));
    write("watch.contract", &screen("Set 1"));
    write("App.app/Info.plist", &info("One"));
    write("App.app/Watch/App.app/App", "first build");

    let state = std::cell::RefCell::new("Shutdown");
    let calls = std::cell::RefCell::new(Vec::new());
    let pid = std::cell::Cell::new(1);
    let simctl = |args: &[&str]| {
        if args[0] == "list" {
            return Ok(pairs(&[("PHONE", "W", *state.borrow())]));
        }
        calls.borrow_mut().push(args.join(" "));
        Ok(match args[0] {
            "launch" => format!("{}: {}", args[3], pid.get()),
            _ => String::new(),
        })
    };
    let mut session = WatchApp::default();
    let phone_app = dir.path().join("App.app");
    let mut save = || {
        calls.borrow_mut().clear();
        let line = session.run(
            dir.path(),
            &phone(),
            &phone_app,
            dir.path(),
            |pid| pid == 1,
            &simctl,
        );
        (line.unwrap(), calls.borrow().join("\n"))
    };

    let (line, sent) = save();
    assert!(line.unwrap().contains("simctl boot W"));
    assert_eq!((sent.as_str(), save()), ("", (None, String::new())));

    *state.borrow_mut() = "Booted";
    let launch = "launch --terminate-running-process W org.example.app.dev.watchkitapp";
    let bundle = phone_app.join("Watch/App.app");
    let install = format!("bootstatus W\ninstall W {}\n{launch}", bundle.display());
    let (line, sent) = save();
    let line = line.unwrap();
    assert!(
        line.contains("org.example.app.dev.watchkitapp on Watch W"),
        "{line}"
    );
    assert_eq!(sent, install);

    write("App.app/Watch/App.app/App", "edited crate");
    assert_eq!(save().1, install);
    assert_eq!(save(), (None, String::new()));
    write("App.app/Info.plist", &info("Two"));
    assert_eq!(save(), (None, String::new()));
    write("watch.contract", &screen("Set 2"));
    assert_eq!(save().1, install);
    write("app.json", &manifest(r#","bundleIdSuffix":"watch""#));
    assert_eq!(save().1, install.replace(".watchkitapp", ".watch"));
    write("app.json", &manifest(r#","sync":{"state":["sets"]}"#));
    assert_eq!(save().1, install);

    write("app.json", &manifest(""));
    assert_eq!(save().1, install);
    write("app.json", &manifest(r#","sync":{"watchState":["sets"]}"#));
    assert_eq!(save().1, install);
    assert_eq!(save(), (None, String::new()));

    // The watch app stops, as after a crash.
    pid.set(2);
    write("watch.contract", &screen("Set 3"));
    assert_eq!(save().1, install);
    pid.set(1);
    assert_eq!(save().1, launch);
    assert_eq!(save(), (None, String::new()));
}

#[test]
#[ignore = "builds and links the watch simulator product with Xcode"]
fn a_watch_reinstalls_when_only_its_data_crate_changes() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.app","name":"App"},"watch":{"source":"watch.contract","component":"Wrist"}}"#).unwrap();
    let screen =
        "component Wrist:\n  resource name = station() as shape string\n  view:\n    text name\n";
    for file in ["app.contract", "watch.contract"] {
        fs::write(app.join(file), screen).unwrap();
    }
    let data = app.join("app.rs");
    let source = r#"exact_app::export!(App: station);
#[derive(Default)]
struct App;
impl App {
    async fn station(&self) -> Result<String, exact_app::Error> {
        Ok("Mountain View".into())
    }
}
"#;
    fs::write(&data, source).unwrap();
    let phone_app = app.join("App.app");
    fs::create_dir(&phone_app).unwrap();
    fs::write(phone_app.join("Info.plist"), r#"{"CFBundleIdentifier":"org.example.app","CFBundleName":"App","CFBundleExecutable":"App","CFBundleShortVersionString":"1.0","CFBundleVersion":"1"}"#).unwrap();
    let installs = std::cell::Cell::new(0);
    let mut session = WatchApp::default();
    let mut save = || {
        session
            .run(app, &phone(), &phone_app, app, |_| true, &|args| {
                match args[0] {
                    "list" => return Ok(pairs(&[("PHONE", "W", "Booted")])),
                    "install" => installs.set(installs.get() + 1),
                    _ => {}
                }
                Ok(String::new())
            })
            .unwrap();
        installs.get()
    };
    assert_eq!(save(), 1);
    assert_eq!(save(), 1);
    fs::write(&data, source.replace("Mountain View", "Other station")).unwrap();
    assert_eq!(save(), 2);
    assert_eq!(save(), 2);
    fs::write(app.join("Cargo.toml"), "[dependencies]\n").unwrap();
    assert_eq!(save(), 3);
    assert_eq!(save(), 3);
}

#[test]
fn installed_toolchain_explains_the_missing_companion() {
    if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.app","name":"App"},
            "watch":{"source":"watch.contract","component":"Wrist","sync":{"state":["sets"]}}}"#,
    )
    .unwrap();
    let path = app.path();
    let mut watch = WatchApp::default();
    let line = watch.follow(path, &phone(), path, path, |_| true).unwrap();
    assert!(line.contains("Exact checkout"), "{line}");
    assert!(watch.follow(path, &phone(), path, path, |_| true).is_none());
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "checks watchos.ts with the TypeScript tools"]
fn a_watch_reinstalls_when_only_its_typescript_changes() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let phone_app = app.join("App.app");
    let watch = phone_app.join("Watch/App.app");
    fs::create_dir_all(&watch).unwrap();
    fs::write(watch.join("App"), "same interpreter").unwrap();
    fs::write(phone_app.join("Info.plist"), r#"{"CFBundleIdentifier":"org.example.app","CFBundleName":"App","CFBundleExecutable":"App","CFBundleShortVersionString":"1.0","CFBundleVersion":"1"}"#).unwrap();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.app","name":"App"},"watch":{"source":"watch.contract","component":"Wrist"}}"#).unwrap();
    fs::write(
        app.join("watch.contract"),
        "component Wrist:\n  resource title = title() as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    let mut session = WatchApp::default();
    let mut manifest = contract::Manifest::read(app).unwrap().json;
    for (title, placement, expected) in [
        ("First", "main", true),
        ("First", "main", false),
        ("Next", "main", true),
        ("Next", "worker", true),
        ("Next", "worker", false),
    ] {
        manifest["typescript"] =
            serde_json::json!({"platforms":{"watchos":{"placement":placement}}});
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(
            app.join("watchos.ts"),
            format!("export function title(): string {{ return '{title}'; }}"),
        )
        .unwrap();
        let installed = std::cell::Cell::new(false);
        session
            .run(app, &phone(), &phone_app, app, |_| true, &|args| {
                match args[0] {
                    "list" => return Ok(pairs(&[("PHONE", "W", "Booted")])),
                    "install" => installed.set(true),
                    "launch" => return Ok(format!("{}: 1", args[3])),
                    _ => {}
                }
                Ok(String::new())
            })
            .unwrap();
        assert_eq!(installed.get(), expected);
    }
}
