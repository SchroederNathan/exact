//! Step 5c end-to-end CLI tests covering compiled package event streams (`networkChanges`) on
//! hostless and web, plus W1 seeded-failure checks for `packages`, `platform`, `streams`, and
//! `refresh` (`LLP 1279` step 5c).

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli crate sits directly under repository root")
        .to_path_buf()
}

fn suite_root() -> PathBuf {
    repo_root().join("app-library/suite")
}

fn exact(args: &[&str], cwd: &Path) -> exact_op::Envelope {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    exact_cli::run(&owned, cwd)
}

fn copy_suite_case(cap: &str, file: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let src = suite_root().join(cap);
    for shared in ["app.json", "app.contract", "app.test.contract", file] {
        fs::copy(src.join(shared), dir.path().join(shared)).unwrap();
    }
    dir
}

#[test]
fn step5c_compiled_package_event_stream_runs_in_exact_test_and_web() {
    let app_json = r#"{
  "app": { "id": "dev.exact.suite.pkgevents", "name": "Pkg Events" },
  "packages": ["@exact/device"]
}
"#;
    let contract = r#"component App:
  mutation got as shape string
  action run:
    send got = watchNetwork()
  view:
    column:
      text match got { case some(v) => v, case none => "none" } testId="got"
      button "Run" press=run testId="run"
"#;
    let test_contract = r#"test "compiled code subscribes to a device package event stream":
  open "/"
  answer call "networkChanges" with {"connection": "wifi", "isInternetReachable": true, "revision": 1, "saveData": false}
  tap "run"
  expect text "got" == "event:wifi:1"
"#;
    let app_rs = r#"use exact_app::Error;

#[derive(Default)]
struct EventsApp;

exact_app::export!(EventsApp: watchNetwork);

impl EventsApp {
    async fn watch_network(&self) -> Result<String, Error> {
        let mut sub = exact_packages::device::network_changes();
        let ev = sub
            .next()
            .await
            .transpose()?
            .ok_or_else(|| Error::code("E_EOF", "stream ended"))?;
        drop(sub);
        Ok(format!("event:{}:{}", ev.connection.as_str(), ev.revision as u64))
    }
}
"#;
    let app_c = r#"#include "exact_types.h"
#include "exact_packages.h"

typedef struct { uint64_t sub_id; } EventsApp;

static void on_net_ev(exact_call *call, int event_kind, const exact_pkg_reply *ev, void *ud) {
    EventsApp *app = (EventsApp *)ud;
    if (event_kind == EXACT_PKG_EVENT_ITEM && ev->ok) {
        exact_val_r r = { ev->value.data, ev->value.length, 0 };
        uint32_t count = 0;
        exact_str conn = { NULL, 0 };
        double rev = 0.0;
        bool save = false;
        if (exact_val_r_record(&r, &count) && count == 4u
            && exact_val_r_str(&r, &conn)
            && exact_val_r_skip(&r)
            && exact_val_r_f64(&r, &rev)
            && exact_val_r_bool(&r, &save)) {
            exact_buf out;
            exact_buf_init(&out);
            exact_buf_cstr(&out, "event:");
            exact_buf_append(&out, conn.data, conn.len);
            exact_buf_push(&out, ':');
            exact_buf_fmt_i64(&out, (int64_t)rev);
            exact_package_unsubscribe(call->rt, app->sub_id);
            exact_answer_watchNetwork(call, exact_buf_as_str(&out));
            exact_buf_free(&out);
        }
    }
}

static void watchNetwork(EventsApp *app, exact_call *call) {
    app->sub_id = exact_pkg_device_network_changes(call, NULL, 0, NULL, 0, on_net_ev, NULL, app);
}

EXACT_EXPORT(EventsApp, watchNetwork);
"#;

    for (file, body) in [("app.rs", app_rs), ("app.c", app_c)] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("app.json"), app_json).unwrap();
        fs::write(dir.path().join("app.contract"), contract).unwrap();
        fs::write(dir.path().join("app.test.contract"), test_contract).unwrap();
        fs::write(dir.path().join(file), body).unwrap();

        let hostless = exact(&["test"], dir.path());
        assert_eq!(
            hostless.exit_code, 0,
            "{file} hostless package event stream failed: {:?}",
            hostless.findings
        );
        let web = exact(&["test", "web"], dir.path());
        assert_eq!(
            web.exit_code, 0,
            "{file} web package event stream failed: {:?}",
            web.findings
        );
    }
}

#[test]
fn step5c_suite_rows_refuse_seeded_mistakes() {
    // 1. packages: wrong refusal code fails the suite test (W1).
    {
        let dir = copy_suite_case("packages", "app.rs");
        let path = dir.path().join("app.rs");
        let src = fs::read_to_string(&path).unwrap().replace(
            "Err(err) => Ok(format!(\"refused:{}\", err.code)),",
            "Err(_) => Ok(\"refused:E_WRONG\".into()),",
        );
        fs::write(&path, src).unwrap();
        assert_ne!(
            exact(&["test"], dir.path()).exit_code,
            0,
            "seeded packages mutation must fail"
        );
    }

    // 2. platform: wrong computed value inside main_thread fails the suite test (W1).
    {
        let dir = copy_suite_case("platform", "app.rs");
        let path = dir.path().join("app.rs");
        let src = fs::read_to_string(&path)
            .unwrap()
            .replace("(k, 42i64)", "(k, 99i64)");
        fs::write(&path, src).unwrap();
        assert_ne!(
            exact(&["test"], dir.path()).exit_code,
            0,
            "seeded platform mutation must fail"
        );
    }

    // 3. streams: dropping the final stream value fails the suite test (W1).
    {
        let dir = copy_suite_case("streams", "app.rs");
        let path = dir.path().join("app.rs");
        let src = fs::read_to_string(&path)
            .unwrap()
            .replace("amount: 30.0,", "amount: 25.0,");
        fs::write(&path, src).unwrap();
        assert_ne!(
            exact(&["test"], dir.path()).exit_code,
            0,
            "seeded streams mutation must fail"
        );
    }

    // 4. refresh: omitting refresh() fails the suite test (W1).
    {
        let dir = copy_suite_case("refresh", "app.rs");
        let path = dir.path().join("app.rs");
        let src = fs::read_to_string(&path)
            .unwrap()
            .replace("refresh(\"readCounter\");", "");
        fs::write(&path, src).unwrap();
        assert_ne!(
            exact(&["test"], dir.path()).exit_code,
            0,
            "seeded refresh mutation must fail"
        );
    }
}
