use super::*;

#[test]
fn services_need_is_empty_when_compiled_code_uses_no_service() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("Cargo.toml"),
        "[dependencies]\nitoa = \"1\"\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("assets")).unwrap();
    fs::write(app.path().join("assets/logo.txt"), "hello").unwrap();
    fs::write(
        app.path().join("app.ts"),
        "export function tsRefresh() { return 'ok'; }\n",
    )
    .unwrap();
    // Comments and string literals mentioning services must not pull any host service in.
    fs::write(
        app.path().join("app.rs"),
        r##"use exact_app::Error;

// secrets::read("tok") files::dirs() sleep(1) background::register("x") life::state()
/* exact_app::life() EXACT_SECRET_READ */
exact_app::export!(PureApp: greet);

#[derive(Default)]
struct PureApp;

impl PureApp {
    async fn greet(&self) -> Result<String, Error> {
        let _note = "secrets::read files::dirs sleep(1) background::register life::state";
        let _raw = r#"exact_app::secrets exact_app::background"#;
        Ok("plain".into())
    }
}
"##,
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": { "id": "dev.exact.pure", "name": "Pure" },
        "grants": ["secret.keep ts_token", "background.sync"],
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "tsRefresh" }]
    });
    assert_eq!(
        services_need(app.path(), &manifest),
        ServicesNeed::default()
    );
    check_service_grants(app.path(), &serde_json::Value::Null, Some(Host::Ios)).unwrap();
    check_service_grants(app.path(), &serde_json::Value::Null, Some(Host::Android)).unwrap();
    check_service_grants(app.path(), &serde_json::Value::Null, Some(Host::Web)).unwrap();
}

#[test]
fn services_need_detects_each_service_precisely_across_languages() {
    let manifest = serde_json::json!({});

    // Rust helper module under src/ activates only the service it calls.
    let rs = tempfile::tempdir().unwrap();
    fs::write(
        rs.path().join("app.rs"),
        "mod helper;\nexact_app::export!(A: ping);\n#[derive(Default)] struct A;\n",
    )
    .unwrap();
    fs::create_dir_all(rs.path().join("src")).unwrap();
    fs::write(
        rs.path().join("src/helper.rs"),
        "pub async fn go() { let _ = exact_app::files::dirs().await; }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(rs.path(), &manifest),
        ServicesNeed {
            files: true,
            ..Default::default()
        }
    );

    // Exported background_tasks handler activates background even without calling background::*.
    let bg_manifest = serde_json::json!({
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "ping" }]
    });
    assert!(services_need(rs.path(), &bg_manifest).background);

    // C, Swift, and Kotlin each activate only the service they use.
    let c = tempfile::tempdir().unwrap();
    fs::write(
        c.path().join("app.c"),
        "/* EXACT_SECRET_READ */\nEXACT_EXPORT(A, t);\nint f() { return EXACT_TIMER_SET; }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(c.path(), &manifest),
        ServicesNeed {
            timers: true,
            ..Default::default()
        }
    );

    // Multi-language app unions services and grant checks across all compiled files.
    let mixed = tempfile::tempdir().unwrap();
    fs::write(
        mixed.path().join("app.rs"),
        "exact_app::export!(R: r);\nasync fn f() { let _ = exact_app::files::private::read(\"a\").await; }\n",
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.c"),
        "EXACT_EXPORT(C, c);\nvoid g() { exact_secret_send(0, EXACT_SECRET_READ, \"tok\", 0, 0, 0, 0, 0, 0, 0); }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(mixed.path(), &manifest),
        ServicesNeed {
            secrets: true,
            files: true,
            ..Default::default()
        }
    );
    let err = check_service_grants(mixed.path(), &manifest, Some(Host::Ios)).unwrap_err();
    assert!(err.contains("secret.keep"), "{err}");

    let swift = tempfile::tempdir().unwrap();
    fs::write(
        swift.path().join("app.swift"),
        "let exactApp = exactExport(A.self, \"s\")\nfunc f() async throws { _ = try await Secrets.read(\"k\") }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(swift.path(), &manifest),
        ServicesNeed {
            secrets: true,
            ..Default::default()
        }
    );

    let kt = tempfile::tempdir().unwrap();
    fs::write(
        kt.path().join("app.kt"),
        "val exactApp = exactExport(::A, \"l\")\nsuspend fun f() { Life.state() }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(kt.path(), &manifest),
        ServicesNeed {
            life: true,
            ..Default::default()
        }
    );
}

#[test]
fn check_service_grants_names_every_missing_grant_and_setting() {
    let dir = tempfile::tempdir().unwrap();
    let write_rs = |body: &str| {
        fs::write(
            dir.path().join("app.rs"),
            format!("exact_app::export!(A: run);\n{body}\n"),
        )
        .unwrap();
    };
    let empty = serde_json::json!({});

    // Missing net.fetch
    write_rs("async fn f() { let _ = exact_app::http::get(\"https://a.test\").send().await; }");
    let err = check_service_grants(dir.path(), &empty, None).unwrap_err();
    assert!(err.contains("net.fetch"), "{err}");
    let with_fetch = serde_json::json!({ "grants": ["net.fetch https://a.test"] });
    check_service_grants(dir.path(), &with_fetch, Some(Host::Ios)).unwrap();

    // Missing secret.keep + Web refusal
    write_rs("async fn f() { let _ = exact_app::secrets::read(\"tok\").await; }");
    let err = check_service_grants(dir.path(), &empty, Some(Host::Android)).unwrap_err();
    assert!(err.contains("secret.keep"), "{err}");
    let web_err = check_service_grants(dir.path(), &empty, Some(Host::Web)).unwrap_err();
    assert!(web_err.to_lowercase().contains("web"), "{web_err}");
    let with_secret = serde_json::json!({ "grants": ["secret.keep tok"] });
    check_service_grants(dir.path(), &with_secret, Some(Host::Ios)).unwrap();

    // Missing NSFaceIDUsageDescription on iOS for biometric unlock
    write_rs(
        "async fn f() { let o = exact_app::secrets::Options::new().unlock(exact_app::secrets::UnlockPolicy::UserPresence); let _ = exact_app::secrets::read_with(\"tok\", &o).await; }",
    );
    let err = check_service_grants(dir.path(), &with_secret, Some(Host::Ios)).unwrap_err();
    assert!(
        err.contains("apple.permissions.NSFaceIDUsageDescription"),
        "{err}"
    );
    check_service_grants(dir.path(), &with_secret, Some(Host::Android)).unwrap();
    let with_face = serde_json::json!({
        "grants": ["secret.keep tok"],
        "apple": { "permissions": { "NSFaceIDUsageDescription": "Unlock secret" } }
    });
    check_service_grants(dir.path(), &with_face, Some(Host::Ios)).unwrap();

    // Missing host.ios.keychainGroups for shared access group
    write_rs(
        "async fn f() { let o = exact_app::secrets::Options::new().access_group(\"TEAM.shared\"); let _ = exact_app::secrets::read_with(\"tok\", &o).await; }",
    );
    let err = check_service_grants(dir.path(), &with_secret, Some(Host::Ios)).unwrap_err();
    assert!(err.contains("host.ios.keychainGroups"), "{err}");
    let with_kc = serde_json::json!({
        "grants": ["secret.keep tok"],
        "host": { "ios": { "keychainGroups": ["org.example.shared"] } }
    });
    check_service_grants(dir.path(), &with_kc, Some(Host::Ios)).unwrap();

    // Missing host.ios.appGroups / host.macos.appGroups when reading dirs.shared
    write_rs("async fn f() { let d = exact_app::files::dirs().await.unwrap(); let _ = d.shared; }");
    let ios_err = check_service_grants(dir.path(), &empty, Some(Host::Ios)).unwrap_err();
    assert!(ios_err.contains("host.ios.appGroups"), "{ios_err}");
    let mac_err = check_service_grants(dir.path(), &empty, Some(Host::Macos)).unwrap_err();
    assert!(mac_err.contains("host.macos.appGroups"), "{mac_err}");
    let with_groups = serde_json::json!({
        "host": {
            "ios": { "appGroups": ["group.org.example.shared"] },
            "macos": { "appGroups": ["TEAM.group.org.example.shared"] }
        }
    });
    check_service_grants(dir.path(), &with_groups, Some(Host::Ios)).unwrap();
    check_service_grants(dir.path(), &with_groups, Some(Host::Macos)).unwrap();

    // Missing background.sync, missing background_tasks on iOS/Android, and Web refusal
    write_rs(
        "async fn f() { let _ = exact_app::background::register(\"sync\", &exact_app::background::TaskSpec::refresh(\"tick\")).await; }",
    );
    let err = check_service_grants(dir.path(), &empty, None).unwrap_err();
    assert!(err.contains("background.sync"), "{err}");
    let web_err = check_service_grants(dir.path(), &empty, Some(Host::Web)).unwrap_err();
    assert!(web_err.to_lowercase().contains("web"), "{web_err}");
    let bg_grant_only = serde_json::json!({ "grants": ["background.sync"] });
    check_service_grants(dir.path(), &bg_grant_only, None).unwrap();
    for host in [Host::Ios, Host::Android] {
        let err = check_service_grants(dir.path(), &bg_grant_only, Some(host)).unwrap_err();
        assert!(err.contains("background_tasks"), "{host:?}: {err}");
    }
    let bg_full = serde_json::json!({
        "grants": ["background.sync"],
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "tick" }]
    });
    check_service_grants(dir.path(), &bg_full, Some(Host::Ios)).unwrap();
    check_service_grants(dir.path(), &bg_full, Some(Host::Android)).unwrap();
}

#[test]
fn services_need_detects_transfers_ignores_non_src_dirs_and_handles_c_comments() {
    let dir = tempfile::tempdir().unwrap();
    let empty = serde_json::json!({});

    // Unrelated directory outside `src/` must not trigger service detection.
    fs::create_dir_all(dir.path().join("other")).unwrap();
    fs::write(
        dir.path().join("other/unused.rs"),
        "fn f() { let _ = exact_app::http::background_download(\"u\", \"p\"); }",
    )
    .unwrap();
    fs::write(dir.path().join("app.rs"), "exact_app::export!(A: ping);\n").unwrap();
    let need = services_need(dir.path(), &empty);
    assert!(!need.transfers);

    // Inside `src/`, background transfer calls set `need.transfers`.
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/dl.rs"),
        "async fn f() { let _ = exact_app::http::forget_background_transfer(\"id\").await; }",
    )
    .unwrap();
    let need = services_need(dir.path(), &empty);
    assert!(need.transfers);

    // C non-nested block comment: `/* /* */` ends at the first `*/`, so real code after it is seen.
    let c_dir = tempfile::tempdir().unwrap();
    fs::write(
        c_dir.path().join("app.c"),
        "/* /* */ void f(void) { exact_http_get(\"https://a.test\"); }\n",
    )
    .unwrap();
    let err = check_service_grants(c_dir.path(), &empty, None).unwrap_err();
    assert!(err.contains("net.fetch"), "{err}");

    // Triple-quoted strings and Rust `cr#"..."#` strings are stripped.
    assert!(
        !strip_comments_and_strings_for("let s = cr#\"http::get(\"x\")\"#;", true)
            .contains("http::get")
    );
    assert!(
        !strip_comments_and_strings_for("let s = \"\"\"http::get(\"x\")\"\"\";", true)
            .contains("http::get")
    );
}
