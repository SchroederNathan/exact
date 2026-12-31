use crate::build::*;

fn account_app(contract: &str) -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    let notes = root().join("apps/notes/release");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(notes.join("app.json")).unwrap()).unwrap();
    manifest["host"]["macos"]["keyboardNavigation"] = true.into();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    fs::copy(
        format!("tests/account/{contract}.contract"),
        app.path().join("app.contract"),
    )
    .unwrap();
    app
}

#[test]
fn account_controls_post_to_the_mounted_view() {
    let app = account_app("controls");
    let presented = compile_presented_app(app.path(), None, false).unwrap();
    let mut config = MacosAppConfig::load(app.path()).unwrap();
    let selected = presented.select(&mut config, false);
    let (header, swift) = emit_links(&selected);
    assert!(swift.contains("exact_session_native_decision("));
    assert!(
        swift.contains("let exact_session_native_decision = exact_account_view_native_decision")
    );
    assert!(header.contains("bool exact_account_view_native("));
    assert!(swift.contains("exact_account_view_native(session, &t, kind, request"));
    assert!(!swift.contains("exact_origin_view_native("));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links the AppKit account archive and its Swift controls"]
fn macos_account_controls_link() {
    let app = account_app("controls");
    build_app(
        app.path(),
        &crate::MacosBuildOptions {
            release: true,
            unsigned: true,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn an_account_control_does_not_admit_other_inputs() {
    let app = account_app("controls");
    let path = app.path().join("app.contract");
    let source = fs::read_to_string(&path).unwrap().replace(
        "  action save:",
        "  action measure(w: number, h: number):\n    volume = w + h\n  action save:",
    );
    for (extra, expected) in [
        (
            r#"input type="date" value="2026-12-23" aria-label="Start""#,
            "Date",
        ),
        (r#"text "Size" resize=measure"#, "geometry observers"),
    ] {
        fs::write(
            &path,
            source.replace(
                "        button \"Save\"",
                &format!("        {extra}\n        button \"Save\""),
            ),
        )
        .unwrap();
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        let error = crate::admit::admit_collection(&compiled).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds and clicks through the AppKit account product"]
fn account_list_clicks_open_links_and_select_rows() {
    use std::process::Command;
    let app = account_app("links");
    let compiled = compile_presented_app(app.path(), None, true).unwrap();
    let mut config = MacosAppConfig::load(app.path()).unwrap();
    let selected = compiled.select(&mut config, true);
    assert!(selected.archive_plan.account_windows && selected.archive_plan.list_selection);
    let work = compiler_work_dir(app.path()).unwrap();
    let envelope = compiled.origin_envelope.unwrap();
    let (archive, _, _) =
        build_origin(&work, &envelope, selected.clock, &selected.archive_plan).unwrap();
    fs::write(work.join("origin.plan"), envelope).unwrap();
    write_host_headers(&work, &selected, emit_links(&selected), false).unwrap();
    let (sdk, triple, clock) = compile_clock(&work, &config.minimum_os, false).unwrap();
    let mut sources = host_sources(&selected, &work, false);
    let entry = sources
        .iter_mut()
        .find(|p| p.ends_with("App.swift"))
        .unwrap();
    *entry = exact_apple_tool::build::embedded_delegate(entry, &work).unwrap();
    let probe = work.join("ListLinks");
    assert!(Command::new("xcrun")
        .args(swift_driver(&triple, &sdk))
        .args(swift_imports(&work))
        .args(swift_defines(&selected))
        .args(frameworks(&selected))
        .args(sources)
        .args([
            "tests/account/ListLinks.swift",
            "-whole-module-optimization",
            "-Xlinker",
            "-dead_strip"
        ])
        .args([clock, archive])
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(probe)
        .env("HOME", &work)
        .env("CFFIXED_USER_HOME", &work)
        .current_dir(work)
        .arg("--exact-background")
        .status()
        .unwrap()
        .success());
}
