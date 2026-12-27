//! Features that need a link of their own instead of the shared host.
use super::*;

fn frame_health_app(dir: &Path, mode: &str) {
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.health", "name": "Health"},
        "host": {"ios": {"minimumOS": "18.0"}},
        "frame_health": {"mode": mode}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_frame_health_requires_a_mac_for_the_build_only() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    frame_health_app(dir, "core");
    let build = mobile(dir, "build ios --profile Direct", false);
    assert_eq!(build["findings"][0]["id"], "build.host-unavailable");
    let plan = mobile(dir, "build ios --profile Direct --plan", false);
    assert_eq!(plan["exit_code"], 0, "{plan}");
    assert_eq!(plan["result"]["state"], "blocked");
    assert_eq!(
        plan["result"]["blockers"][0],
        build["findings"][0]["message"]
    );

    fs::write(dir.join("app.contract"), "component").unwrap();
    let invalid = mobile(dir, "build ios --plan", false);
    assert_eq!(invalid["exit_code"], 1, "{invalid}");
}

#[test]
fn frame_health_selects_a_standalone_link_only_for_core() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    for mode in ["core", "off"] {
        frame_health_app(dir, mode);
        let build = exact_cli::run(
            &["build", "ios", "--plan", "--sdk", "simulator"].map(String::from),
            dir,
        );
        assert!(build.findings.is_empty(), "{:?}", build.findings);
        assert_eq!(build.result["stampable"], mode == "off");
        if mode == "core" {
            assert_eq!(build.result["build_mode"], "local-xcode");
            let dmg = mobile(dir, "build ios --sdk simulator --dmg", false);
            assert_eq!(dmg["exit_code"], 1, "{dmg}");
            assert_eq!(
                dmg["findings"][0]["fixes"][0]["action"]["argv"],
                dmg["receipt"]["argv"]
            );
            for command in [
                "check --strict",
                "check ios --host-pack pack",
                "check ios --release --profile app-store",
                "build ios --release --profile app-store --plan",
                "build ios --release --profile app-drop --plan",
                #[cfg(not(windows))]
                "build ios --sdk device --sign-identity test --provisioning-profile test.mobileprovision",
            ] {
                let args = command.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
                let out = exact_cli::run(&args, dir);
                assert!(
                    out.findings
                        .iter()
                        .any(|f| f.message.contains("frame_health")
                            && f.message.contains("standalone iOS")
                            && f.message.contains("off")),
                    "{args:?}: {:?}",
                    out.findings
                );
            }
            let err =
                exact_apple_tool::build::resident::Resident::preflight("health", dir).unwrap_err();
            assert!(err.outcome().findings[0].message.contains("frame_health"));
        }
    }
}

#[test]
fn an_account_collection_needs_a_standalone_ios_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    for name in ["app.contract", "app.json"] {
        fs::copy(notes.join(name), dir.join(name)).unwrap();
    }
    let plan = |args: &str| mobile(dir, &format!("build ios --plan {args}"), false);
    for sdk in ["simulator", "device --unsigned"] {
        let build = plan(&format!("--sdk {sdk}"));
        assert_eq!(build["exit_code"], 0, "{build}");
        assert_eq!(build["result"]["build_mode"], "local-xcode");
        assert_eq!(build["findings"], serde_json::json!([]));
    }
    // A plain check also serves a store build, so it asks for no standalone link.
    let checked = mobile(dir, "check ios --sdk device", false);
    assert_eq!(checked["exit_code"], 0, "{checked}");
    // No prebuilt host links sign-in, so naming one is refused before a build.
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    for verb in ["check", "build"] {
        let args = format!("{verb} ios --host-pack pack --sdk simulator");
        let packed = mobile(dir, &args, false);
        assert_eq!(packed["exit_code"], 1, "{packed}");
        let message = packed["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("auth needs a standalone iOS"), "{message}");
    }

    // The app can carry a watch app, which gets no state from it.
    let manifest = fs::read_to_string(dir.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let watch = "component Wrist\n  view\n    text \"Notes\"\n";
    fs::write(dir.join("watch.contract"), watch).unwrap();
    manifest["watch"] = serde_json::json!({"source": "watch.contract", "component": "Wrist"});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let build = plan("--sdk simulator");
    assert_eq!(build["exit_code"], 0, "{build}");
    let mut synced = manifest.clone();
    synced["watch"]["sync"] = serde_json::json!({"state": ["selected"]});
    fs::write(dir.join("app.json"), synced.to_string()).unwrap();
    for refused in [mobile(dir, "check ios", false), plan("--sdk simulator")] {
        assert_eq!(refused["exit_code"], 1, "{refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("remove watch.sync"), "{message}");
    }
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();

    // Without its account partition the app is refused as `exact check ios` refuses it.
    let source = fs::read_to_string(dir.join("app.contract")).unwrap();
    let shared = source.replace("  partition account keep-sealed\n", "");
    assert_ne!(shared, source);
    fs::write(dir.join("app.contract"), shared).unwrap();
    let refused = plan("--sdk simulator");
    assert_eq!(refused["exit_code"], 1, "{refused}");
    let message = refused["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains("account"), "{message}");
}

#[test]
fn a_websocket_source_needs_its_grant_and_a_filled_header() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let check = |url: &str, header: &str, grant: &str| {
        let source = format!(
            r#"source updates() -> string:
  url "{url}/updates"
{header}component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${{count}} ${{value}}`
"#
        );
        fs::write(dir.join("app.contract"), source).unwrap();
        let manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "grants": [grant],
            "event_streams": {"value": {"on_event": "record"}}
        });
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
        ["check ios", "check macos"].map(|command| mobile(dir, command, false))
    };
    let (feed, grant) = ("wss://feed.example", "net.websocket wss://feed.example");
    let token = "  header \"Authorization\" \"Bearer key\"\n";
    // `exact check` admits what a development build opens.
    let (local, local_grant) = ("ws://127.0.0.1", "net.websocket ws://127.0.0.1");
    for (url, grant) in [(feed, grant), (local, local_grant)] {
        for run in check(url, token, grant) {
            assert_eq!(run["exit_code"], 0, "{run}");
        }
    }
    let secret = "  header \"Authorization\" \"Bearer {secret:feed.key}\"\n";
    for (url, header, grant, why) in [
        (
            feed,
            "",
            "net.fetch https://feed.example",
            "Add `net.websocket wss://feed.example`",
        ),
        (
            "ws://feed.example",
            "",
            "net.websocket ws://feed.example",
            "needs wss://",
        ),
        (
            feed,
            secret,
            grant,
            "cannot fill the kept secret `feed.key`",
        ),
    ] {
        for run in check(url, header, grant) {
            assert_eq!(run["exit_code"], 1, "{run}");
            assert!(run["findings"].to_string().contains(why), "{run}");
        }
    }
}

#[test]
fn an_event_stream_needs_a_standalone_app_without_a_sign_in_or_a_world() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = r#"source updates() -> string:
  url "https://example.test/updates"
component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${count} ${value}`
"#;
    fs::write(dir.join("app.contract"), source).unwrap();
    let write = |key: &str, value: serde_json::Value| {
        let mut manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "event_streams": {"value": {"on_event": "record"}}
        });
        if !key.is_empty() {
            manifest[key] = value;
        }
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    };
    write("", serde_json::Value::Null);
    for command in [
        "check ios",
        "check macos",
        "build ios --plan --sdk simulator",
    ] {
        let run = mobile(dir, command, false);
        assert_eq!(run["exit_code"], 0, "{command}: {run}");
    }
    let refused = |command: &str, why: &str| {
        let run = mobile(dir, command, false);
        assert_eq!(run["exit_code"], 1, "{command}: {run}");
        assert!(
            run["findings"].to_string().contains(why),
            "{command}: {run}"
        );
    };
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    for verb in ["check", "build"] {
        let command = format!("{verb} ios --host-pack pack --sdk simulator");
        refused(&command, "event_streams needs a standalone iOS");
    }
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release/app.json");
    let notes: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(notes).unwrap()).unwrap();
    for (key, value) in [
        ("auth", notes["auth"].clone()),
        (
            "worlds",
            serde_json::json!({"world": "exact-game-plant-life"}),
        ),
    ] {
        write(key, value);
        for host in ["ios", "macos"] {
            refused(
                &format!("check {host}"),
                "event_streams needs a standalone app",
            );
        }
    }
}

#[test]
fn a_module_that_runs_at_launch_needs_a_standalone_ios_link() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures");
    let probe = fixtures.join("track-probe");
    for probe in [&probe, &fixtures.join("sleep-probe")] {
        for sdk in ["simulator", "device --unsigned"] {
            let build = mobile(probe, &format!("build ios --plan --sdk {sdk}"), false);
            assert_eq!(build["result"]["state"], "prepared", "{build}");
        }
        let checked = mobile(probe, "check ios --sdk device", false);
        assert_eq!(checked["exit_code"], 0, "{checked}");
    }
    let pack = TempDir::new().unwrap();
    make_host_pack(pack.path(), SdkTarget::Simulator);
    let args = format!(
        "build ios --host-pack {} --sdk simulator",
        pack.path().display()
    );
    let packed = mobile(&probe, &args, false);
    assert_eq!(packed["exit_code"], 1, "{packed}");
    let message = packed["findings"][0]["message"].as_str().unwrap();
    let expected = "app.launch needs a standalone iOS";
    assert!(message.contains(expected), "{message}");
}

#[test]
fn an_app_with_its_own_widget_bundle_needs_a_standalone_ios_link() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures");
    let shelf = fixtures.join("widget-bundle");
    for sdk in ["simulator", "device --unsigned"] {
        let build = mobile(&shelf, &format!("build ios --plan --sdk {sdk}"), false);
        assert_eq!(build["result"]["state"], "prepared", "{build}");
    }
    let pack = TempDir::new().unwrap();
    make_host_pack(pack.path(), SdkTarget::Simulator);
    let args = format!(
        "build ios --host-pack {} --sdk simulator",
        pack.path().display()
    );
    let packed = mobile(&shelf, &args, false);
    let message = packed["findings"][0]["message"].as_str().unwrap();
    let expected = "host.ios.widgetBundle needs a standalone iOS";
    assert!(message.contains(expected), "{message}");
}

#[test]
fn a_text_share_needs_a_standalone_ios_link_and_a_readable_parameter() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = dir.join("app.contract");
    let original = r#"routes nav:
  home "/"
  share "/share"
  box "/box/:id" render=build pages=["saved"]
  notfound
component App:
  view:
    main:
      text searchParam(top(nav), "score")
"#;
    fs::write(&source, original).unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.league", "name": "League"},
        "share_target": {"action": "/share", "method": "GET", "params": {"text": "score"}}
    });
    let run = |cmd: &str| {
        let args = cmd
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        exact_cli::run(&args, dir)
    };
    let refuses = |cmd: &str, remedy: &str| {
        let out = run(cmd);
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("share_target") && f.message.contains(remedy)),
            "{cmd}: {:?}",
            out.findings
        );
    };
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let cmd = "build ios --plan --sdk simulator";
    let out = run(cmd);
    assert_eq!(
        out.result["build_mode"], "local-xcode",
        "{:?}",
        out.findings
    );
    let release = run("build ios --release --unsigned --plan");
    assert!(release.result["entitlements"]
        .as_str()
        .unwrap()
        .contains("<string>group.org.example.league.share</string>"));
    refuses("check ios --host-pack pack", "standalone");
    for host in ["android", "macos", "windows", "linux"] {
        refuses(&format!("check {host}"), "Remove");
        refuses(&format!("build {host} --plan"), "Remove");
    }
    for profile in ["app-store", "app-drop"] {
        let release = run(&format!("build ios --release --profile {profile} --plan"));
        assert_eq!(release.result["state"], "blocked", "{:?}", release.findings);
        assert_eq!(release.result["profile"], profile);
    }
    assert!(run("check --strict").findings.is_empty());
    assert!(
        exact_apple_tool::build::resident::Resident::preflight("share", dir)
            .unwrap_err()
            .to_string()
            .contains("share_target")
    );
    let mut handled = manifest.clone();
    handled["share_target"]["handle"] = "submitShared".into();
    fs::write(dir.join("app.json"), handled.to_string()).unwrap();
    for command in ["check", "check --strict", "check ios", cmd, "check web"] {
        refuses(command, "share_target.handle");
    }
    refuses("build web", "share_target.handle");
    for host in ["android", "macos", "windows", "linux"] {
        refuses(&format!("check {host}"), "share_target.handle");
        refuses(&format!("build {host} --plan"), "share_target.handle");
    }
    fs::write(
        dir.join("share.ts"),
        "export function submitShared() {return false}",
    )
    .unwrap();
    assert_eq!(run(cmd).result["build_mode"], "local-xcode");
    refuses("check ios", "share.ts");
    refuses("check --strict", "share.ts");
    manifest["worlds"] = serde_json::json!({"world": "exact-game-plant-life"});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "worlds");
    }
    manifest.as_object_mut().unwrap().remove("worlds");
    fs::create_dir(dir.join("data")).unwrap();
    fs::write(dir.join("data/Cargo.toml"), "").unwrap();
    fs::write(
        &source,
        format!("{original}      canvas surface=rectangle(2) width=12 height=12\n"),
    )
    .unwrap();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "Canvas");
    }
    fs::write(source, original).unwrap();
    manifest["share_target"]["params"]["text"] = "unread".into();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "searchParam");
    }
    manifest["share_target"] =
        serde_json::json!({"action": "/box/missing", "params": {"text": "score"}});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    refuses("check ios", "action");
}

#[test]
fn an_app_that_keeps_secrets_needs_a_standalone_ios_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  resource kept = load() as shape string else empty()\n  view:\n    text kept\n",
    )
    .unwrap();
    let module = |import: &str| {
        let text =
            format!("{import}\nexport async function load(): Promise<string> {{ return \"\" }}\n");
        fs::write(dir.join("app.ts"), text).unwrap();
    };
    let keep = r#"import { read } from "exact:secrets"
export const grants = "secret.keep totp.entries"
void read"#;
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    module(keep);
    // Two apps without an identity would share one Keychain service.
    for command in [
        "check ios",
        "build ios --sdk simulator --plan",
        "build ios --sdk simulator",
        "build ios --release --unsigned --plan",
    ] {
        let refused = mobile(dir, command, false);
        assert_eq!(refused["exit_code"], 1, "{command}: {refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        let line = r#"`{ "app": { "id": "com.example.app""#;
        assert!(message.contains(line), "{command}: {message}");
    }
    let manifest = r#"{"app": {"id": "org.example.vault", "name": "Vault"}}"#;
    fs::write(dir.join("app.json"), manifest).unwrap();
    for sdk in ["simulator", "device --unsigned"] {
        let checked = mobile(dir, &format!("check ios --sdk {sdk}"), false);
        assert_eq!(checked["exit_code"], 0, "{checked}");
        let build = mobile(dir, &format!("build ios --plan --sdk {sdk}"), false);
        assert_eq!(build["exit_code"], 0, "{build}");
        assert_eq!(build["result"]["build_mode"], "local-xcode");
    }
    let expected = "exact:secrets needs a standalone iOS";
    for command in [
        "check ios --host-pack pack --sdk simulator",
        "check ios --profile app-drop",
        "check ios --profile app-store",
        "build ios --host-pack pack --sdk simulator",
        "build ios --host-pack pack --sdk simulator --plan",
        "build ios --allow-unpinned-host-pack --sdk simulator",
        "build ios --profile app-drop --sdk device --unsigned",
        #[cfg(not(windows))]
        "build ios --sdk device --sign-identity test --provisioning-profile test.mobileprovision",
    ] {
        let refused = mobile(dir, command, false);
        assert_eq!(refused["exit_code"], 1, "{command}: {refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains(expected), "{command}: {message}");
    }
    let installed = Command::new(exact_bin())
        .current_dir(dir)
        .env("EXACT_TOOLCHAIN_ROOT", dir)
        .args(["check", "ios", "--json"])
        .output()
        .unwrap();
    let refused: serde_json::Value = serde_json::from_slice(&installed.stdout).unwrap();
    let message = refused["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains(expected), "{refused}");
    // A device build has to say who signs it, and the check says so too.
    for verb in ["check", "build"] {
        let refused = mobile(dir, &format!("{verb} ios --sdk device"), false);
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("--unsigned"), "{verb}: {refused}");
    }
    let group = |release: &serde_json::Value| {
        let signed = release["result"]["entitlements"].as_str().unwrap();
        signed.contains("<key>keychain-access-groups</key>")
            && signed.contains("$(AppIdentifierPrefix)org.example.vault")
    };
    let plan = "build ios --release --unsigned --plan";
    let release = mobile(dir, plan, false);
    assert!(group(&release), "{release}");
    module("");
    let release = mobile(dir, plan, false);
    let signed = release["result"]["entitlements"].as_str().unwrap();
    assert!(!signed.contains("keychain-access-groups"), "{release}");
}

#[test]
fn a_precompiled_module_is_held_to_its_grants_before_the_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.vault", "name": "Vault"},
        "auth": {
            "kind": "oauth2-pkce", "issuer": "https://id.example.test",
            "authorizationEndpoint": "https://id.example.test/authorize",
            "tokenEndpoint": "https://id.example.test/token", "clientId": "vault",
            "scopes": ["openid"], "callback": "org.example.vault:/oauth", "secret": "auth.session"
        }
    });
    let source = "component App:\n  resource kept = load() as shape string else empty()\n  view:\n    text kept\n";
    fs::write(dir.join("app.contract"), source).unwrap();
    let commands = [
        "check ios",
        "build ios --sdk simulator --plan",
        "build ios --release --unsigned --plan",
    ];
    for (grant, reason) in [
        ("secret.keep totp.entries", None),
        (
            "secret.keep auth.session",
            Some("reserved by app.json auth.secret"),
        ),
        (
            "secret.keep totp.entries user-presence",
            Some("`user-presence` policy of `totp.entries`"),
        ),
        ("secret.hold totp.entries", Some("held for one launch")),
    ] {
        let mut app = manifest.clone();
        if !grant.ends_with("auth.session") {
            app.as_object_mut().unwrap().remove("auth");
        }
        fs::write(dir.join("app.json"), app.to_string()).unwrap();
        let code = "export function load() { return ''; }";
        let module = exact_js_ibex_compile::compile_module("app.bundle.mjs", code).unwrap();
        let bytes = module.with_secret_grants(&[grant.to_owned()]).bytes;
        fs::write(dir.join("app.ibc"), bytes).unwrap();
        for command in commands {
            let out = mobile(dir, command, false);
            let message = out["findings"][0]["message"].as_str().unwrap_or_default();
            match reason {
                None => assert_eq!(out["exit_code"], 0, "{command}: {out}"),
                Some(reason) => assert!(
                    out["exit_code"] == 1 && message.contains(reason),
                    "{command}, {grant}: {out}"
                ),
            }
        }
    }
}
