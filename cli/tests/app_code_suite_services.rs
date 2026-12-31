//! Step 5a and Step 5b hostless compiled app-code service and networking tests
//! (LLP 1279 step 5).

use super::{
    assert_all_tests_passed, assert_seeded_mistakes_caught, check_suite_layout, exact, lang_file,
    repo_root, run_cell, stage_cell, suite_root, SHARED_FILES, SUITE_LANGUAGES,
};
use exact_library_build::capabilities;
use std::fs;

#[test]
fn seeded_suite_completeness_refuses_missing_and_orphan_programs() {
    let copy_suite = || {
        let tmp = tempfile::tempdir().unwrap();
        for cap in capabilities::CAPABILITIES.iter().filter(|c| c.suite) {
            let dst = tmp.path().join(cap.id);
            fs::create_dir_all(&dst).unwrap();
            let src = suite_root().join(cap.id);
            for name in SHARED_FILES {
                fs::copy(src.join(name), dst.join(name)).unwrap();
            }
            for &lang in SUITE_LANGUAGES {
                let file = lang_file(lang);
                fs::copy(src.join(file), dst.join(file)).unwrap();
            }
        }
        tmp
    };

    // Seed 1: missing program for a table cell.
    let missing = copy_suite();
    fs::remove_file(missing.path().join("resource/app.c")).unwrap();
    let err = check_suite_layout(missing.path()).unwrap_err();
    assert!(err.contains("resource") && err.contains("app.c"), "{err}");

    // Seed 2: orphan program with no cell in the table.
    let orphan = copy_suite();
    fs::write(orphan.path().join("resource/app.py"), "# orphan\n").unwrap();
    let err = check_suite_layout(orphan.path()).unwrap_err();
    assert!(
        err.contains("app.py") && err.contains("no matching cell"),
        "{err}"
    );

    // Seed 3: orphan capability folder with no suite = true row.
    let extra = copy_suite();
    fs::create_dir_all(extra.path().join("unknown_cap")).unwrap();
    let err = check_suite_layout(extra.path()).unwrap_err();
    assert!(err.contains("unknown_cap"), "{err}");
}

#[test]
#[ignore = "compiles app code to verify seeded Step 5a/5b suite failures; scheduled by app-library-suite"]
fn seeded_mistakes_fail_each_service_and_socket_suite_row() {
    let cases: &[(&str, &str, &str, &str)] = &[
        ("timers", "rust", "slept:{want}", "wrong:{want}"),
        ("timers", "c", "\"timed-out\"", "\"finished\""),
        ("life", "rust", "\"foreground\"", "\"background\""),
        ("life", "c", "\"life-ok\"", "\"life-bad\""),
        ("secrets", "rust", "72 * 1024", "16 * 1024"),
        ("secrets", "c", "\"keys-ok\"", "\"keys-bad\""),
        ("files", "rust", "b\"from-files\"", "b\"wrong-data\""),
        ("files", "c", "\"from-files\"", "\"wrong-data\""),
        ("background", "rust", "b\"bg-done\"", "b\"bg-wrong\""),
        ("background", "c", "\"bg-done\"", "\"bg-wrong\""),
        ("http_stream", "rust", "{out}:eof", "{out}:bad"),
        ("http_stream", "c", "\":eof\"", "\":bad\""),
        (
            "http_upload",
            "rust",
            "b\"{\\\"part\\\":\\\"A-\"",
            "b\"{\\\"part\\\":\\\"X-\"",
        ),
        (
            "http_upload",
            "c",
            "\"{\\\"part\\\":\\\"A-\"",
            "\"{\\\"part\\\":\\\"X-\"",
        ),
        (
            "http_transfer",
            "rust",
            "found:{state}:{body}",
            "wrong:{state}:{body}",
        ),
        ("http_transfer", "c", "\"found:\"", "\"wrong:\""),
        (
            "websocket",
            "rust",
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        ("websocket", "c", "\"ping-from-app\"", "\"wrong-from-app\""),
        ("tcp_udp", "rust", "b\"hello-tcp\"", "b\"wrong-tcp\""),
        ("tcp_udp", "c", "\"hello-tcp\"", "\"wrong-tcp\""),
    ];
    assert_seeded_mistakes_caught(cases);
}

#[test]
#[ignore = "compiles app.rs to verify native files, blocking, watch, picked handles, and life task; scheduled by app-library-suite"]
fn hostless_native_files_dirs_blocking_assets_watch_and_life_task() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/greeting.txt"), "hello-asset").unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.files.native","name":"NativeFiles"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  mutation step as shape string
  action run(op: string):
    send step = runOp(op)
  view:
    column:
      text match step { case some(v) => v, case none => "idle" } testId="step"
      button "DirsAndBlocking" press=run("dirs") testId="dirs"
      button "ReadMarker" press=run("read-marker") testId="read-marker"
      button "Asset" press=run("asset") testId="asset"
      button "Picked" press=run("picked") testId="picked"
      button "Watch" press=run("watch") testId="watch"
      button "LifeTask" press=run("life-task") testId="life-task"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{blocking, files, life, Error};

#[derive(Default)]
struct NativeFilesApp;

exact_app::export!(NativeFilesApp: runOp);

impl NativeFilesApp {
    async fn run_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "dirs" => {
                let dirs = files::dirs().await?;
                let target = dirs.data.join("marker.txt");
                let has_all = dirs.caches.exists()
                    && dirs.temp.exists()
                    && dirs.shared.as_ref().is_some_and(|p| p.exists())
                    && dirs.assets.as_ref().is_some_and(|p| p.exists());
                let written = blocking(move || {
                    std::fs::write(&target, b"persisted-native")
                        .and_then(|()| std::fs::read_to_string(&target))
                })
                .await
                .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                .map_err(|e| Error::code("E_IO", e.to_string()))?;
                Ok(format!("{has_all}:{written}"))
            }
            "read-marker" => {
                let dirs = files::dirs().await?;
                let target = dirs.data.join("marker.txt");
                match std::fs::read_to_string(&target) {
                    Ok(s) => Ok(s),
                    Err(_) => Ok("absent".into()),
                }
            }
            "asset" => files::asset_string("greeting.txt").await,
            "picked" => {
                let picked = files::pick(&files::PickOptions::default()).await?;
                let handle = files::open_picked(&picked[0].token, false).await?;
                let path = handle
                    .path
                    .clone()
                    .ok_or_else(|| Error::code("E_NO_PATH", "expected path"))?;
                let content = blocking(move || std::fs::read_to_string(path))
                    .await
                    .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                    .map_err(|e| Error::code("E_IO", e.to_string()))?;
                handle.close();
                Ok(content)
            }
            "watch" => {
                let dirs = files::dirs().await?;
                let watch_dir = dirs.temp.join("watched");
                std::fs::create_dir_all(&watch_dir)
                    .map_err(|e| Error::code("E_IO", e.to_string()))?;
                let mut watcher = files::watch(&watch_dir, false).await?;
                let file = watch_dir.join("note.txt");
                blocking(move || std::fs::write(file, b"changed"))
                    .await
                    .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                    .map_err(|e| Error::code("E_IO", e.to_string()))?;
                let ev = watcher.next().await;
                drop(watcher);
                Ok(if ev.is_some() { "watched" } else { "closed" }.into())
            }
            "life-task" => {
                let task = life::begin_background_task("flush").await?;
                let rem = task.remaining().map(|d| d.as_secs()).unwrap_or(0);
                task.end();
                Ok(format!("rem:{rem}"))
            }
            other => Err(Error::code("E_UNKNOWN", other)),
        }
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "native dirs, blocking I/O, reload persistence, asset, picked, watch, and life task":
  tap "dirs"
  expect text "step" == "true:persisted-native"
  reload
  tap "read-marker"
  expect text "step" == "persisted-native"
  tap "asset"
  expect text "step" == "hello-asset"
  tap "picked"
  expect text "step" == "picked-content"
  tap "watch"
  expect text "step" == "watched"
  tap "life-task"
  expect text "step" == "rem:30"

test "second test starts with an isolated temporary folder":
  tap "read-marker"
  expect text "step" == "absent"
"#,
    )
    .unwrap();
    let out = exact(&["test"], dir.path());
    assert_all_tests_passed(&out, "hostless native files and life task");
}

#[test]
fn exact_check_names_missing_service_grants_and_settings_before_build() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  resource status = run() as shape string else empty()
  view:
    text status
"#,
    )
    .unwrap();
    let base_manifest = |extra: &str| {
        format!(
            r#"{{
  "name": "CheckServices",
  "app": {{ "id": "dev.exact.checkservices", "name": "CheckServices" }},
  "host": {{ "ios": {{ "minimumOS": "18.0" }}, "macos": {{ "minimumOS": "15.0" }} }}{extra}
}}"#
        )
    };
    let findings_text = |env: &exact_op::Envelope| -> String {
        format!(
            "{}\n{}",
            env.text,
            env.findings
                .iter()
                .map(|f| f.message.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        )
    };

    // 1. Missing net.fetch caught before Cargo compiles app.rs (deliberate syntax/type sentinel
    //    proves check refuses on the missing grant before invoking rustc).
    fs::write(dir.path().join("app.json"), base_manifest("")).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{http, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let _ = http::get("https://api.example.test/ok").send().await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    for args in [
        &["check"][..],
        &["check", "ios"][..],
        &["check", "android"][..],
        &["check", "macos"][..],
        &["check", "web"][..],
    ] {
        let out = exact(args, dir.path());
        assert_ne!(out.exit_code, 0, "{args:?} unexpectedly succeeded");
        let text = findings_text(&out);
        assert!(
            text.contains("net.fetch") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
            "{args:?} did not fail before build naming net.fetch:\n{text}"
        );
    }

    // 2. Missing secret.keep on Android and missing NSFaceIDUsageDescription on iOS.
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{secrets, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let opts = secrets::Options::new().unlock(secrets::UnlockPolicy::UserPresence);
        let _ = secrets::read_with("tok", &opts).await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let android_no_secret = exact(&["check", "android"], dir.path());
    assert_ne!(android_no_secret.exit_code, 0);
    let text = findings_text(&android_no_secret);
    assert!(
        text.contains("secret.keep") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check android did not name missing secret.keep before build:\n{text}"
    );

    fs::write(
        dir.path().join("app.json"),
        base_manifest(r#", "grants": ["secret.keep tok"]"#),
    )
    .unwrap();
    let ios_no_face = exact(&["check", "ios"], dir.path());
    assert_ne!(ios_no_face.exit_code, 0);
    let text = findings_text(&ios_no_face);
    assert!(
        text.contains("apple.permissions.NSFaceIDUsageDescription")
            && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check ios did not name missing NSFaceIDUsageDescription before build:\n{text}"
    );
    let web_secret = exact(&["check", "web"], dir.path());
    assert_ne!(web_secret.exit_code, 0);
    assert!(
        findings_text(&web_secret).to_lowercase().contains("web"),
        "{}",
        findings_text(&web_secret)
    );

    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{secrets, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let opts = secrets::Options::new().access_group("TEAM.shared");
        let _ = secrets::read_with("tok", &opts).await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let ios_no_kc = exact(&["check", "ios"], dir.path());
    assert_ne!(ios_no_kc.exit_code, 0);
    let text = findings_text(&ios_no_kc);
    assert!(
        text.contains("host.ios.keychainGroups") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check ios did not name missing host.ios.keychainGroups before build:\n{text}"
    );

    // 3. Missing background.sync and missing background_tasks on iOS & Android.
    fs::write(dir.path().join("app.json"), base_manifest("")).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{background, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        background::register("sync", &background::TaskSpec::refresh("run")).await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let no_bg_grant = exact(&["check", "ios"], dir.path());
    assert_ne!(no_bg_grant.exit_code, 0);
    let text = findings_text(&no_bg_grant);
    assert!(
        text.contains("background.sync") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check ios did not name missing background.sync:\n{text}"
    );

    fs::write(
        dir.path().join("app.json"),
        base_manifest(r#", "grants": ["background.sync"]"#),
    )
    .unwrap();
    for host in ["ios", "android"] {
        let out = exact(&["check", host], dir.path());
        assert_ne!(out.exit_code, 0);
        let text = findings_text(&out);
        assert!(
            text.contains("background_tasks") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
            "check {host} did not name missing background_tasks:\n{text}"
        );
    }

    // 4. Missing host.ios.appGroups / host.macos.appGroups when reading dirs.shared.
    fs::write(dir.path().join("app.json"), base_manifest("")).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{files, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let dirs = files::dirs().await?;
        let _ = dirs.shared;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let ios_no_group = exact(&["check", "ios"], dir.path());
    assert_ne!(ios_no_group.exit_code, 0);
    assert!(
        findings_text(&ios_no_group).contains("host.ios.appGroups"),
        "{}",
        findings_text(&ios_no_group)
    );
    let mac_no_group = exact(&["check", "macos"], dir.path());
    assert_ne!(mac_no_group.exit_code, 0);
    assert!(
        findings_text(&mac_no_group).contains("host.macos.appGroups"),
        "{}",
        findings_text(&mac_no_group)
    );

    // 5. app-library/phone-check declares every grant and setting it needs and checks clean
    //    on native hosts, while web refuses its native-only secrets/background grants.
    let phone_check = repo_root().join("app-library/phone-check");
    for args in [
        &["check"][..],
        &["check", "ios"][..],
        &["check", "android"][..],
        &["check", "macos"][..],
    ] {
        let out = exact(args, &phone_check);
        assert_eq!(
            out.exit_code, 0,
            "phone-check {args:?} failed:\n{}\n{:?}",
            out.text, out.findings
        );
        assert!(
            out.findings.is_empty(),
            "phone-check {args:?} emitted unexpected findings: {:?}",
            out.findings
        );
    }
    let web_phone_check = exact(&["check", "web"], &phone_check);
    assert_ne!(web_phone_check.exit_code, 0);
}

#[test]
fn step5b_suite_rows_pass_hostless_and_tokio_tcp_udp_works_with_cargo_toml() {
    for cap in [
        "http_stream",
        "http_upload",
        "http_transfer",
        "websocket",
        "tcp_udp",
    ] {
        for lang in ["rust", "c"] {
            let staged = stage_cell(cap, lang);
            let env = run_cell(staged.path(), "hostless");
            assert_all_tests_passed(&env, &format!("{cap}/{lang}/hostless"));
        }
    }

    // Author-chosen async runtime (`tokio`) in a real app with `Cargo.toml` running TCP & UDP
    // servers and clients alongside `exact_app::channel` / `wake` and `life::state()`.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{ "app": { "id": "dev.exact.test.tokio-net", "name": "TokioNet" } }"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("Cargo.toml"),
        "[dependencies]\ntokio = { version = \"1\", features = [\"rt-multi-thread\", \"net\", \"io-util\", \"sync\"] }\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  mutation step as shape string
  action run(op: string):
    send step = tokioNet(op)
  view:
    column:
      text match step { case some(v) => v, case none => "none" } testId="step"
      button "Run" press=run("both") testId="run"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "runs tokio TCP and UDP server and client bridged into Exact":
  tap "run"
  expect text "step" == "tokio-tcp:hi|tokio-udp:hi|foreground"
  expect no failures
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{channel, life, Error};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

struct TokioApp {
    rt: tokio::runtime::Runtime,
}

impl Default for TokioApp {
    fn default() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        Self { rt }
    }
}

exact_app::export!(TokioApp: tokioNet);

impl TokioApp {
    async fn tokio_net(&self, _op: String) -> Result<String, Error> {
        let (tx, mut rx) = channel::<Result<String, String>>(1);
        self.rt.spawn(async move {
            let outcome = async {
                let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
                let addr = listener.local_addr().map_err(|e| e.to_string())?;
                let srv = tokio::spawn(async move {
                    let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
                    let mut buf = [0u8; 32];
                    let n = sock.read(&mut buf).await.map_err(|e| e.to_string())?;
                    let mut out = b"tokio-tcp:".to_vec();
                    out.extend_from_slice(&buf[..n]);
                    sock.write_all(&out).await.map_err(|e| e.to_string())?;
                    Ok::<(), String>(())
                });
                let mut cli = TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
                cli.write_all(b"hi").await.map_err(|e| e.to_string())?;
                let mut buf = [0u8; 64];
                let n = cli.read(&mut buf).await.map_err(|e| e.to_string())?;
                srv.await.map_err(|e| e.to_string())??;
                let tcp = String::from_utf8_lossy(&buf[..n]).into_owned();

                let usrv = UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
                let uaddr = usrv.local_addr().map_err(|e| e.to_string())?;
                let ucli = UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
                ucli.send_to(b"hi", uaddr).await.map_err(|e| e.to_string())?;
                let (un, peer) = usrv.recv_from(&mut buf).await.map_err(|e| e.to_string())?;
                let mut uout = b"tokio-udp:".to_vec();
                uout.extend_from_slice(&buf[..un]);
                usrv.send_to(&uout, peer).await.map_err(|e| e.to_string())?;
                let (rn, _) = ucli.recv_from(&mut buf).await.map_err(|e| e.to_string())?;
                let udp = String::from_utf8_lossy(&buf[..rn]).into_owned();

                Ok::<String, String>(format!("{tcp}|{udp}"))
            }
            .await;
            let _ = tx.try_send(outcome);
        });
        let net = rx
            .recv()
            .await
            .ok_or_else(|| Error::code("E_TOKIO", "channel closed"))?
            .map_err(|e| Error::code("E_TOKIO", e))?;
        let phase = match life::state() {
            life::State::Foreground => "foreground",
            life::State::Background => "background",
        };
        Ok(format!("{net}|{phase}"))
    }
}
"#,
    )
    .unwrap();
    let env = exact(&["test"], dir.path());
    assert_all_tests_passed(&env, "tokio_tcp_udp_with_cargo_toml");
}
