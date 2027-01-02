use super::*;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles the AirPlay guide's Swift provider"]
fn airplay_picker_guide() {
    let app = root().join("apple/tool/tests/airplay");
    let guide = fs::read_to_string(root().join("modules/AUTHORING.md")).unwrap();
    let (_, recipe) = guide
        .split_once("### Put the AirPlay button beside a player")
        .unwrap();
    let (recipe, _) = recipe.split_once("\n### ").unwrap();
    for file in [
        "app.json",
        "app.contract",
        "modules/route-picker/module.contract",
        "modules/route-picker/ios/RoutePicker.swift",
    ] {
        let source = fs::read_to_string(app.join(file)).unwrap();
        assert!(
            recipe.contains(&source),
            "the AirPlay guide differs from {file}"
        );
    }
    compile("ios", &packages_for(&app, "ios"));
}

#[test]
fn seeded_ios_call_modes_follow_the_selected_transport() {
    use exact_apple_stamp::classify::{classify, ClassifyRequest, Target};
    use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let provider = app.join("modules/transport");
    fs::create_dir_all(provider.join("ios")).unwrap();
    fs::write(provider.join("ios/Transport.swift"), "").unwrap();
    let mut doc = serde_json::json!({
        "app":{"id":"org.example.calls","name":"Calls"},
        "packages":["local/transport"],
        "grants":["media.microphone"],
        "apple":{"permissions":{"NSMicrophoneUsageDescription":"Talk during calls."}}
    });
    let contract = r#"use start from "local/transport"
component App:
  mutation reply as shape bool
  action connect:
    send reply = start()
  view:
    column:
      button "Call" press=connect
"#;
    let entry = app.join("app.contract");
    let classify_sdk = |sdk| {
        classify(&ClassifyRequest {
            app_dir: app,
            overrides: Default::default(),
            sdk,
            host_target: Target::MacArm64,
            host_env: Default::default(),
            development_host: None,
            keeps_secrets: false,
        })
    };
    let classify_app = || classify_sdk(exact_apple_stamp::SdkTarget::Simulator);
    fs::write(&entry, contract).unwrap();
    for calls in [false, true] {
        let extra = if calls {
            doc["grants"] = serde_json::json!(["media.microphone", "device.calls"]);
            "  requires device.calls\n"
        } else {
            ""
        };
        fs::write(
            provider.join("module.contract"),
            format!("module:\n  requires media.microphone\n{extra}  present start() -> bool\n"),
        )
        .unwrap();
        fs::write(app.join("app.json"), doc.to_string()).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        crate::admit_ios_plan(&plan, app, false).unwrap();
        assert!(!classify_app()
            .unwrap()
            .entitlements
            .contains("aps-environment"));
        let pkg = ios(&plan, app).unwrap();
        let mut opts = PlistOptions::minimal("org.example.calls", "Calls");
        pkg.apply_plist(&mut opts);
        let xml = render_info_plist(&opts);
        assert_eq!(xml.contains("UIBackgroundModes"), calls);
        assert!(!xml.contains("BGTaskSchedulerPermittedIdentifiers"));
        assert!(!pkg.push_notifications());
        if calls {
            assert!(xml.contains("<key>UIBackgroundModes</key><array><string>audio</string><string>voip</string></array>"));
            opts.add_background_modes(["fetch".into(), "audio".into()]);
            assert_eq!(opts.background_modes, ["audio", "fetch", "voip"]);
        }
    }
    fs::write(
        &entry,
        format!("{contract}      audio \"https://example.org/call.mp3\"\n"),
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    ios(&plan, app).unwrap();
    classify_app().unwrap();
    doc["audio_session"] = "playback".into();
    fs::write(app.join("app.json"), doc.to_string()).unwrap();
    for error in [
        ios(&plan, app).err(),
        classify_app().err().map(|e| e.message),
    ] {
        let error = error.expect("audio_session competes with device.calls");
        assert!(
            error.contains("audio_session") && error.contains("device.calls"),
            "{error}"
        );
    }
    doc.as_object_mut().unwrap().remove("audio_session");
    fs::write(app.join("app.json"), doc.to_string()).unwrap();
    fs::create_dir(app.join("assets")).unwrap();
    fs::write(app.join("assets/call.mp4"), []).unwrap();
    fs::write(
        &entry,
        format!("{contract}      video \"assets/call.mp4\"\n"),
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let error = ios(&plan, app).err().unwrap();
    assert!(
        error.contains("AVAudioSession") && error.contains("device.calls"),
        "{error}"
    );
    fs::write(&entry, "component App:\n  view:\n    text \"Idle\"\n").unwrap();
    let error = classify_app().unwrap_err();
    assert_eq!(error.code, "stamp.manifest-invalid");
    assert!(error.message.contains("device.calls"), "{error:?}");

    // A platform package that leaves the audio session alone stays beside the transport.
    let translation = local::translation::PACKAGE_ID;
    doc["packages"]
        .as_array_mut()
        .unwrap()
        .push(translation.into());
    fs::write(app.join("app.json"), doc.to_string()).unwrap();
    let status = contract.replace(
        "  view:",
        "  mutation pair as shape string\n  action check:\n    send pair = translationStatus(source=\"ja\", target=\"en\")\n  view:",
    );
    fs::write(&entry, format!("use translationStatus from \"{translation}\"\n{status}      button \"Check\" press=check\n")).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!("expected an ordinary app")
    };
    classify_app().unwrap();
    ios(&plan, app).unwrap();

    let mut incoming = doc.clone();
    let calls = local::calls::PACKAGE_ID;
    incoming["packages"][1] = calls.into();
    fs::write(app.join("app.json"), incoming.to_string()).unwrap();
    let events = contract.replace(
        "  view:",
        "  resource events = callEvents() as shape CallEvent\n  view:",
    );
    fs::write(
        &entry,
        format!("use callEvents, CallEvent from \"{calls}\"\n{events}      text events.kind\n"),
    )
    .unwrap();
    for grant in [local::LAUNCH, local::calls::PUSH] {
        let errors = contract::compile_path_ported_for_target(&entry, "ios")
            .err()
            .unwrap();
        assert!(errors.iter().any(|error| error.message.contains(grant)));
        incoming["grants"]
            .as_array_mut()
            .unwrap()
            .push(grant.into());
        fs::write(app.join("app.json"), incoming.to_string()).unwrap();
    }
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let pkg = ios(&plan, app).unwrap();
    assert!(pkg.launches() && !pkg.push_notifications());
    use crate::build::resident::{links_whole_apps, InteractiveHost, Resident};
    if links_whole_apps() {
        let preview = Resident::preflight_interactive("calls", app).unwrap();
        assert!(
            matches!(preview.host, InteractiveHost::Standalone(_)),
            "{preview:?}"
        );
    }
    assert!(!pkg.can_register());
    for (sdk, value) in [
        (exact_apple_stamp::SdkTarget::Device, "production"),
        (exact_apple_stamp::SdkTarget::Simulator, "development"),
    ] {
        let planned = classify_sdk(sdk).unwrap().entitlements;
        assert!(
            planned.contains("aps-environment") && planned.contains(value),
            "{planned}"
        );
        let entitlements =
            pkg.ios_entitlements(&Default::default(), "org.example.calls", sdk, false, false);
        assert_eq!(entitlements.aps_environment.as_deref(), Some(value));
    }

    let media = local::media::PACKAGE_ID;
    doc["packages"][1] = media.into();
    for grant in ["fs.read app:/tmp", "fs.write app:/tmp"] {
        doc["grants"].as_array_mut().unwrap().push(grant.into());
    }
    fs::write(app.join("app.json"), doc.to_string()).unwrap();
    let record = contract.replace(
        "  view:",
        "  action record:\n    startAudioRecording()\n  view:",
    );
    fs::write(&entry, format!("use startAudioRecording from \"{media}\"\n{record}      button \"Record\" press=record\n")).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    for error in [
        ios(&plan, app).err().unwrap(),
        classify_app().unwrap_err().message,
    ] {
        assert!(
            error.contains(media) && error.contains("device.calls"),
            "{error}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn ios_calls_push_before_a_view_and_after_shutdown() {
    let folder = root().join("modules/packages/calls");
    let fixture = fs::read_to_string(folder.join("tests/Doubles.swift")).unwrap()
        + &fs::read_to_string(folder.join("tests/Receiver.swift")).unwrap();
    let source = fs::read_to_string(folder.join("swift/Calls.swift")).unwrap();
    let provider = source
        .lines()
        .filter(|line| !line.starts_with("import "))
        .collect::<Vec<_>>()
        .join("\n");
    run_provider(&fixture, &provider);
    for (from, to, caught) in [
        (
            "guard open?(failed) != false",
            "guard open?(failed) != false || live",
            "without a session",
        ),
        (
            "if account == nil { describe(",
            "if live { describe(",
            "Caller shown before checking the login",
        ),
        (
            "account?.reporting.contains(key) != true,",
            "",
            "A retry reused the UUID",
        ),
        (
            "let login = account.current()",
            "let login = account.current().flatMap({ _ in account.registration })",
            "A delayed CallKit reply outlived the committed login",
        ),
        (
            "account.busy = true",
            "verify(\"\")",
            "A busy lease decided a call",
        ),
        (
            "pending.isEmpty || account?.busy == true",
            "pending.isEmpty",
            "A busy reader delivered another login's events",
        ),
    ] {
        assert_eq!(provider.matches(from).count(), 1, "{from}");
        let (_dir, mut seeded) = build_provider(&fixture, &provider.replace(from, to));
        let output = seeded.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{from}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(caught),
            "{output:?}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "launches a standalone app in the iOS Simulator"]
fn ios_answer_before_scene() -> crate::Result<()> {
    run_incoming(
        "calls",
        &root().join("modules/packages/calls/tests/ios/app.contract"),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "launches a collection app in the iOS Simulator"]
fn ios_answer_before_scene_with_history() -> crate::Result<()> {
    let dir = history_app()?;
    run_incoming("call-history", &dir.path().join("app.contract"))
}

#[test]
fn collection_call_events_do_not_enable_clipboard_reads() -> crate::Result<()> {
    let clipboard = local::clipboard::PACKAGE_ID;
    let dir = history_app()?;
    let entry = dir.path().join("app.contract");
    let path = dir.path().join("app.json");
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    manifest["packages"]
        .as_array_mut()
        .unwrap()
        .push(clipboard.into());
    manifest["grants"]
        .as_array_mut()
        .unwrap()
        .push("clipboard.read".into());
    fs::write(path, manifest.to_string())?;
    let source = fs::read_to_string(&entry)?
        .replace(
            "component App:",
            r#"component App:
  mutation linked as shape bool
  action menu:
    send linked = hasProbableWebURL()"#,
        )
        .replace("  view:", "  view:\n    button \"Import\" press=menu");
    fs::write(
        &entry,
        format!("use hasProbableWebURL from \"{clipboard}\"\n{source}"),
    )?;
    let errors = contract::CompileSession::new()
        .compile_path_ported_for_target(&entry, "ios")
        .err()
        .unwrap();
    assert!(
        errors.iter().any(|e| e
            .message
            .contains(&format!("hasProbableWebURL from {clipboard}"))
            && e.message.contains("standalone")),
        "{errors:?}"
    );
    Ok(())
}

#[test]
fn account_call_events_use_the_login() -> crate::Result<()> {
    let dir = history_app()?;
    let entry = dir.path().join("app.contract");
    let manifest = dir.path().join("app.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    let fixture = root().join("contract/tests/fixtures/account/app.json");
    let account: serde_json::Value = serde_json::from_slice(&fs::read(fixture)?)?;
    doc["auth"] = account["auth"].clone();
    doc["app"] = account["app"].clone();
    fs::write(manifest, doc.to_string())?;
    let history = fs::read_to_string(&entry)?.replace(
        "  order (id)",
        "  order (id)\n  partition account keep-sealed",
    );
    let signed =
        fs::read_to_string(root().join("modules/packages/calls/tests/ios/account.contract"))?;
    fs::write(&entry, &signed)?;
    let compile = || {
        let contract::PortCompiled::Collection(app) =
            contract::compile_path_ported_for_target(&entry, "ios").unwrap()
        else {
            panic!()
        };
        app
    };
    let app = compile();
    let plan = app.plan.plan();
    contract::check_plan_target(plan, "ios", Some(&app.map), &entry).unwrap();
    crate::admit::check_ios_product(plan, dir.path(), true, true, true, false).unwrap();
    let packages = ios(plan, dir.path()).unwrap();
    assert!(packages.launches());
    let launch = packages.call_launch;
    assert!(
        launch.contains("requireCallRegistration(module)")
            && launch.contains("accountCallHost(host)"),
        "{launch}"
    );

    refuse_call_windows(&entry, "signOut", true)?;

    fs::write(&entry, history)?;
    let errors = contract::compile_path_ported_for_target(&entry, "ios")
        .err()
        .unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.id == "type-account-partition" && e.message.contains("exactAccount()")),
        "{errors:?}"
    );
    Ok(())
}

#[test]
fn local_call_events_require_one_window() -> crate::Result<()> {
    let dir = history_app()?;
    let entry = dir.path().join("app.contract");
    refuse_call_windows(&entry, "forward", false)
}

fn refuse_call_windows(entry: &std::path::Path, action: &str, account: bool) -> crate::Result<()> {
    let windows = fs::read_to_string(entry)?
        .replace("Entry", "CallEntry")
        .replace(
            "component App:",
            "routes nav:\n  home \"/\":\n    detail \"/detail\"\ncomponent App:",
        )
        .replace(
            &format!("  action {action}:"),
            &format!("  action {action}:\n    openWindow(\"/detail\")"),
        );
    fs::write(entry, windows)?;
    let contract::PortCompiled::Collection(app) =
        contract::compile_path_ported_for_target(entry, "ios").unwrap()
    else {
        panic!()
    };
    let why = "callEvents requires one iOS window";
    let errors = crate::admit::check_ios_product(
        app.plan.plan(),
        entry.parent().unwrap(),
        true,
        account,
        true,
        false,
    )
    .unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains(why)
            && e.guidance
                .as_deref()
                .is_some_and(|g| g.contains("openWindow"))),
        "{errors:?}"
    );
    let error = crate::build::origin::admit_ios_collection(entry, app)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains(why) && error.contains("openWindow"),
        "{error}"
    );
    Ok(())
}

#[test]
fn collection_call_transport_admission() -> crate::Result<()> {
    let dir = history_app()?;
    let app = dir.path();
    let entry = app.join("app.contract");
    let compile = || {
        let contract::PortCompiled::Collection(app) = contract::CompileSession::new()
            .compile_path_ported_for_target(&entry, "ios")
            .unwrap()
        else {
            panic!("expected the history collection")
        };
        app
    };
    let compiled = compile();
    contract::check_plan_target(compiled.plan.plan(), "ios", Some(&compiled.map), &entry).unwrap();
    let check = || crate::admit::check_ios_plan(compiled.plan.plan(), app, true, true);
    let advice = check().unwrap();
    let path = app.join("app.json");
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    let apple = manifest.as_object_mut().unwrap().remove("apple").unwrap();
    fs::write(&path, manifest.to_string())?;
    let missing = check();
    manifest["apple"] = apple;
    manifest["packages"]
        .as_array_mut()
        .unwrap()
        .push("local/other".into());
    fs::write(&path, manifest.to_string())?;
    fs::create_dir_all(app.join("modules/other/ios"))?;
    fs::write(app.join("modules/other/ios/Other.swift"), "")?;
    fs::write(
        app.join("modules/other/module.contract"),
        "module:\n  requires media.microphone\n  requires device.calls\n  async second() -> unit\n",
    )?;
    let source =
        fs::read_to_string(&entry)?.replace("  action forward:", "  action forward:\n    second()");
    fs::write(&entry, format!("use second from \"local/other\"\n{source}"))?;
    let two = compile();
    let duplicate = crate::admit_ios_plan(two.plan.plan(), app, true);
    assert!(
        advice.unused.is_empty() && missing.is_err() && duplicate.is_err(),
        "{advice:?} missing={missing:?} duplicate={duplicate:?}"
    );
    let missing = missing.unwrap_err();
    assert!(missing
        .iter()
        .any(|e| e.message.contains("NSMicrophoneUsageDescription")));
    assert!(
        !missing.iter().any(|e| e
            .message
            .contains("cannot run in an iOS app with a collection")),
        "{missing:?}"
    );
    assert!(duplicate
        .unwrap_err()
        .iter()
        .any(|e| e.message.contains("device.calls")));
    fs::write(
        app.join("modules/other/module.contract"),
        "module:\n  async second() -> unit\n",
    )?;
    let other = compile();
    let plan = other.plan.plan();
    let refusals = crate::admit_ios_plan(plan, app, true).unwrap_err();
    assert!(
        refusals.iter().any(|e| e.message.contains("local/other")),
        "{refusals:?}"
    );
    let mut product = crate::build::core_product::Selected::of(&crate::build::BuildAction::Link);
    let error = product
        .select_plan_providers(plan, &manifest, app, (false, false, true))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Local Swift providers require a standalone UIKit app"),
        "{error}"
    );
    Ok(())
}

fn history_app() -> crate::Result<tempfile::TempDir> {
    let app = root().join("modules/packages/calls/tests/ios");
    let dir = tempfile::tempdir_in(&app)?;
    let history = dir.path();
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(app.join("app.json"))?)?;
    manifest.as_object_mut().unwrap().remove("intents");
    manifest["host"]["ios"]["appTransportSecurity"] =
        serde_json::json!({"allowsLocalNetworking": true});
    fs::write(history.join("app.json"), manifest.to_string())?;
    fs::create_dir_all(history.join("modules/transport/ios"))?;
    for file in [
        "modules/transport/module.contract",
        "modules/transport/ios/Transport.swift",
    ] {
        fs::copy(app.join(file), history.join(file))?;
    }
    let entry = history.join("app.contract");
    fs::copy(app.join("history.contract"), &entry)?;
    Ok(dir)
}

#[cfg(target_os = "macos")]
fn run_incoming(name: &str, entry: &std::path::Path) -> crate::Result<()> {
    use std::io::{BufRead, BufReader, Write};
    use std::time::{Duration, Instant};
    let server = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = server.local_addr()?.port().to_string();
    if name == "call-history" {
        let source = fs::read_to_string(entry)?.replace(":1/fresh", &format!(":{port}/fresh"));
        fs::write(entry, source)?;
    }
    let product = crate::build::build_path(
        crate::build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        name,
        entry,
        true,
    )?;
    server.set_nonblocking(true)?;
    let mut device = crate::simulator::Simulator::fresh_named("f3-ios-collection-http-pictures")?;
    let mut child = None;
    let result = (|| -> crate::Result<()> {
        device.install(&product)?;
        if name == "call-history" {
            // Launch without SpringBoard's foreground scene request. The fixture
            // mounts the window only after the server receives Decline.
            let bundle = crate::sdk_tool(
                "xcrun",
                &[
                    "simctl".into(),
                    "get_app_container".into(),
                    device.id.clone(),
                    product.identifier.clone(),
                    "app".into(),
                ],
            )?;
            let executable =
                std::path::Path::new(bundle.trim()).join(product.executable.file_name().unwrap());
            let home = device.documents(&product)?;
            use base64::Engine;
            let plan =
                &exact_plan::Plan::decode(&fs::read(product.bundle.join("hello.plan"))?).unwrap();
            let i = plan.resources.iter().position(|r| r.keep).unwrap();
            let key = exact_core_plan::kept::request_key(plan, i, &[]).unwrap();
            let mut answers = exact_core_plan::kept::KeptImage::default();
            assert!(answers.record(plan, i, key, exact_plan::Value::str("Saved")));
            let saved = base64::engine::general_purpose::STANDARD.encode(answers.encode());
            child = Some(
                crate::tool_command("xcrun")
                    .args(["simctl", "spawn", &device.id])
                    .arg(executable)
                    .args(["--call-history", &saved, &port])
                    .env("SIMCTL_CHILD_HOME", home.parent().unwrap())
                    .spawn()?,
            );
        } else {
            device.start(&product, &[&port])?;
        }
        // On a fresh simulator, UIKit can still be waiting for the device configuration
        // after bootstatus returns. Allow the boot interval only until the first request.
        let calls = Duration::from_secs(20);
        let mut deadline = Instant::now()
            + if child.is_some() {
                Duration::from_secs(20 * 60)
            } else {
                calls
            };
        let mut expected = [
            ("incoming", 29, 0),
            ("answer", 29, 0),
            ("incoming", 30, 0),
            ("decline", 30, 0),
            ("end", 29, usize::from(child.is_none())),
        ]
        .into_iter()
        .peekable();
        let mut fresh = false;
        while let Some(&(kind, suffix, scenes)) = expected.peek() {
            let mut socket = loop {
                match server.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        if let Some(child) = child.as_mut() {
                            if let Some(status) = child.try_wait()? {
                                return Err(
                                    format!("call history exited before {kind}: {status}").into()
                                );
                            }
                        }
                        std::thread::sleep(Duration::from_millis(50))
                    }
                    Err(e) => return Err(format!("waiting for {kind}: {e}").into()),
                }
            };
            deadline = deadline.min(Instant::now() + calls);
            socket.set_nonblocking(false)?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut lines = BufReader::new(&socket).lines();
            let request = lines.next().ok_or("missing HTTP request")??;
            eprintln!("{request}");
            for line in lines {
                if line?.is_empty() {
                    break;
                }
            }
            if name == "call-history" && !fresh && request == "GET /fresh HTTP/1.1" {
                fresh = true;
                socket.write_all(
                    b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 7\r\n\r\n\"Fresh\"",
                )?;
                continue;
            }
            expected.next();
            if request
                != format!(
                    "GET /{kind}/04D6934D-E146-488F-B671-5BB609BFDF{suffix}/{scenes} HTTP/1.1"
                )
            {
                return Err(request.into());
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")?;
        }
        Ok(())
    })();
    device.delete()?;
    if let Some(mut child) = child {
        let _ = child.wait();
    }
    result
}
