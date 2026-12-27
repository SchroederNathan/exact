use super::*;
use exact_module_schema::local::{media, scanner, MAPS, NOTIFICATIONS};

/// Compiles an app for iOS. `leaf` is one line of its view and may press `go`.
fn compiled(
    app: &Path,
    package: &str,
    canvas: bool,
    (names, state, go, leaf): (&str, &str, &str, &str),
) -> exact_plan::Plan {
    let uses = if names.is_empty() {
        String::new()
    } else {
        format!("use {names} from \"{package}\"")
    };
    let mut source = format!(
        "{uses}\ncomponent App:\n  state done = false\n{state}  action go:\n    {go}\n  view:\n    column:\n      {leaf}\n"
    );
    if canvas {
        source.push_str("      canvas surface=rectangle(2) width=9 height=9\n");
    }
    let entry = app.join("app.contract");
    fs::write(&entry, source).unwrap();
    match contract::compile_path_ported_for_target(&entry, "ios").unwrap() {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        _ => panic!("expected an ordinary app"),
    }
}

#[test]
fn the_check_and_the_build_refuse_the_same_swift_beside_rust_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::create_dir_all(app.join("modules/ping/ios")).unwrap();
    fs::write(app.join("modules/ping/ios/Ping.swift"), "").unwrap();
    let interface = "module:\n  async read() -> string\n";
    fs::write(app.join("modules/ping/module.contract"), interface).unwrap();
    let button = r#"button "Go" press=go"#;
    let send = "  mutation reply as shape string\n";
    let set = "done = true";
    let push = "  mutation reply as shape PushSubscription\n";
    let level = "  resource level = audioLevel() as shape number\n";
    let map = r#"map center=MapCenter(latitude=1, longitude=2) zoom=12 width=9 height=9"#;
    let scanner = r#"barcode-scanner active=done formats=["qr_code"] width=9 height=9"#;
    for (package, call, app_text) in [
        (
            "local/ping",
            "`read`",
            ("read", send, "send reply = read()", button),
        ),
        (
            media::PACKAGE_ID,
            "`startAudioRecording`",
            ("startAudioRecording", "", "startAudioRecording()", button),
        ),
        (
            media::PACKAGE_ID,
            "`audioLevel`",
            ("audioLevel", level, set, "text `${level}`"),
        ),
        (
            NOTIFICATIONS,
            "`scheduleLocal`",
            (
                "scheduleLocal",
                "",
                "scheduleLocal(id=\"a\", title=\"Read\")",
                button,
            ),
        ),
        (
            NOTIFICATIONS,
            "`subscribePush`",
            (
                "subscribePush, PushSubscription",
                push,
                "send reply = subscribePush()",
                button,
            ),
        ),
        (
            NOTIFICATIONS,
            "`setAppBadge`",
            ("setAppBadge", "", "setAppBadge(count=2)", button),
        ),
        (MAPS, "the `map` view", ("Map, MapCenter", "", set, map)),
        (
            scanner::PACKAGE_ID,
            "the `barcode-scanner` view",
            ("barcode-scanner", "", set, scanner),
        ),
        ("", "", ("", "", set, button)),
    ] {
        let mut manifest = serde_json::json!({
            "app": {"id": "org.example.beside", "name": "Beside"},
            "packages": [package],
            "grants": ["media.microphone", "media.camera", "notifications.deliver", "notifications.push"],
            "apple": {"permissions": {"NSMicrophoneUsageDescription": "Notes", "NSCameraUsageDescription": "Scan"}},
        });
        if package.is_empty() {
            manifest["packages"] = serde_json::json!([]);
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let plain = compiled(app, package, false, app_text);
        let build = |plan: &exact_plan::Plan, manifest: &serde_json::Value, standalone| {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            own.select_app_providers(plan, manifest, standalone)
        };
        crate::admit_ios_plan(&plain, app, false).unwrap();
        build(&plain, &manifest, true).unwrap();
        let plan = compiled(app, package, true, app_text);
        for (drawing, value, remedy) in [
            ("surfaces", "meter_view::Meter", "`surfaces` from app.json"),
            (
                "worlds",
                "exact-game-vector-swarm",
                "`worlds` from app.json",
            ),
            ("data", "", "each `canvas` that `data/` draws"),
        ] {
            let mut drawn = manifest.clone();
            let crate_file = app.join("data/Cargo.toml");
            if drawing == "data" {
                fs::create_dir_all(app.join("data")).unwrap();
                fs::write(&crate_file, "").unwrap();
            } else {
                drawn[drawing] = serde_json::json!({"rectangle": value});
            }
            fs::write(app.join("app.json"), drawn.to_string()).unwrap();
            let check = crate::admit_ios_plan(&plan, app, false);
            let selected = build(&plan, &drawn, false);
            let case = format!("{package} {call} {drawing}");
            assert_eq!(
                check.is_ok(),
                selected.is_ok(),
                "{case}: {check:?} {selected:?}"
            );
            assert_eq!(check.is_ok(), package.is_empty(), "{case}: {check:?}");
            if let Err(refusals) = check {
                let [refusal] = &refusals[..] else {
                    panic!("{case}: {refusals:?}");
                };
                let what = format!("{call} from `{package}`");
                assert!(refusal.message.contains(&what), "{case}: {refusal:?}");
                assert_eq!(
                    refusal.guidance,
                    Some(format!("Remove {call} or {remedy}."))
                );
                assert_eq!(refusal.sites().count(), 1, "{case}: {refusal:?}");
            }
            if drawing == "data" {
                fs::remove_file(crate_file).unwrap();
            }
        }
    }
}
