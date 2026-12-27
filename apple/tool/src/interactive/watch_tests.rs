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
    write("App.app/Watch/App.app/watch.plan", "");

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

    write("App.app/Info.plist", &info("Two"));
    assert_eq!(save(), (None, String::new()));
    write("watch.contract", &screen("Set 2"));
    assert_eq!(save().1, install);
    write("app.json", &manifest(r#","sync":{"state":["sets"]}"#));
    assert_eq!(save().1, install);

    // The watch app stops, as after a crash.
    pid.set(2);
    write("watch.contract", &screen("Set 3"));
    assert_eq!(save().1, install);
    pid.set(1);
    assert_eq!(save().1, launch);
    assert_eq!(save(), (None, String::new()));
}
