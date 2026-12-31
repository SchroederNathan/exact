//! macOS build-and-run combination tests for compiled app code (`app.rs`) alongside collections,
//! `dataActor` + direct functions, `delivery.json` signed updates, `host.macos.store`, and
//! `rust.module.package` (LLP 1279).
#![cfg(target_os = "macos")]

use exact_macos::{build_app, MacosBuildOptions};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn run_probe(exec: &Path, probe: &Path, script: Option<&str>, extra: &[&str]) -> serde_json::Value {
    let _ = fs::remove_file(probe);
    let mut cmd = Command::new(exec);
    cmd.args([
        "--exact-background",
        "--exact-probe",
        probe.to_str().unwrap(),
        "--exact-exit-after-probe",
    ])
    .args(extra);
    if let Some(script) = script {
        cmd.args(["--exact-script", script]);
    }
    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {}: {e}", exec.display()));
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("timed out waiting for probe {}", probe.display());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let text = fs::read_to_string(probe)
        .unwrap_or_else(|e| panic!("read probe {} (status {status}): {e}", probe.display()));
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(status.success(), "app exited {status}: {json}");
    json
}

fn collect_texts(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(s) = map.get("text").and_then(|v| v.as_str()) {
                out.push(s.to_owned());
            }
            if let Some(s) = map.get("title").and_then(|v| v.as_str()) {
                out.push(s.to_owned());
            }
            if let Some(arr) = map.get("texts").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        out.push(s.to_owned());
                    }
                }
            }
            for v in map.values() {
                collect_texts(v, out);
            }
        }
        serde_json::Value::Array(items) => {
            for v in items {
                collect_texts(v, out);
            }
        }
        _ => {}
    }
}

fn signed_root(domain: &str, channel: &str) -> String {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use sha2::{Digest, Sha256};
    let pair = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let key_id = |k: &Ed25519KeyPair| hex(&Sha256::digest(k.public_key().as_ref()));
    let key_line = |k: &Ed25519KeyPair| format!("{} {}", key_id(k), hex(k.public_key().as_ref()));
    let (root_k, targets_k, ts_k) = (pair(41), pair(42), pair(43));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let body = format!(
        "exact-trust-v1:root\ndomain {domain}\nchannel {channel}\nversion 1\n\
         issued_at {now}\nexpires_at {}\nfreshness automated:86400\n\
         max_targets_validity 86400\nroot_threshold 1\nroot_keys 1\n{}\n\
         targets_threshold 1\ntargets_keys 1\n{}\ntimestamp_threshold 1\n\
         timestamp_keys 1\n{}",
        now + 86_400 * 90,
        key_line(&root_k),
        key_line(&targets_k),
        key_line(&ts_k),
    );
    let sig = root_k.sign(body.as_bytes());
    format!(
        "{body}\n---\nsig {} {}\n",
        key_id(&root_k),
        hex(sig.as_ref())
    )
}

fn probe_texts(probe: &serde_json::Value) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(probe, &mut texts);
    texts
}

#[test]
#[ignore = "builds and runs real macOS .app bundles combining app.rs with collections, dataActor, delivery.json, and host.macos.store"]
fn macos_builds_and_runs_app_rs_with_collections_data_actor_delivery_and_store() {
    // 1. Local collection + app.rs: writes via notes.add and reads collection rows back in app.rs.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.colrs","name":"ColRs"}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  state chosen = ""
  resource summary = summarize(chosen) as shape string
  mutation clean as shape string then commitNote
  mutation tagged as shape Note then saveTagged
  action add:
    send clean = normalize("tea")
  action commitNote:
    match clean:
      case some(title):
        write added = notes.add(Note(title=title))
      case none:
        chosen = chosen
  action tagRow(n: Note):
    chosen = n.title
    send tagged = tagNote(n)
  action saveTagged:
    match tagged:
      case some(updated):
        write saved = notes.put(Note(id=updated.id, title=updated.title))
      case none:
        chosen = chosen
  view:
    column:
      text summary testId="summary"
      button "Add" press=add testId="add"
      list virtualized=true height=160 estimated-item-height=40:
        for note in notes:
          row height=40:
            button press=tagRow(note) appearance="none" testId=`note-${note.title}`:
              text note.title
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
use exact_types::Note;

#[derive(Default)]
struct ColApp;

exact_app::export!(ColApp: normalize, summarize, tagNote);

impl ColApp {
    async fn normalize(&self, text: String) -> Result<String, Error> {
        Ok(format!("note-{}", text.trim()))
    }

    async fn summarize(&self, chosen: String) -> Result<String, Error> {
        if chosen.is_empty() {
            Ok("none".into())
        } else {
            Ok(format!("picked:{chosen}"))
        }
    }

    async fn tag_note(&self, note: Note) -> Result<Note, Error> {
        Ok(Note {
            id: note.id,
            title: format!("{}-ok", note.title),
        })
    }
}
"#,
        )
        .unwrap();
        let out = tempfile::tempdir().unwrap();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: true,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS collection + app.rs");
        let probe_file = out.path().join("col-probe.json");
        let store_dir = out.path().join("origin-store");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("press:add;wait-for:note-note-tea:5000;press:note-note-tea;wait-for:note-note-tea-ok:5000"),
            &["--exact-origin-dir", store_dir.to_str().unwrap()],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "picked:note-tea")
                && texts.iter().any(|t| t == "note-tea-ok"),
            "expected collection + app.rs summary `picked:note-tea` and updated row `note-tea-ok`, got {texts:?}\n{probe}"
        );
    }

    // 2. dataActor in app.ts + app.rs + direct function `scale` from exact:app.
    if exact_js_ts_build::Tools::resolve().is_ok() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.actorrs","name":"ActorRs"},"dataActor":{"scope":"session-reset","sources":["actorScore"]}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"component App:
  resource rs = fromRs() as shape string
  resource actor = actorScore(4) as shape string
  view:
    column:
      if rs != "" && actor != "":
        text `${rs}|${actor}` testId="combined"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;

#[derive(Default)]
struct Combo;

exact_app::export!(Combo: fromRs; scale);

fn scale(n: f64) -> f64 {
    n * 10.0
}

impl Combo {
    async fn from_rs(&self) -> Result<String, Error> {
        Ok("rs:ok".into())
    }
}
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.ts"),
            r#"import { scale } from "exact:app";
let calls = 0;
export function actorScore(n: number): string {
  calls += 1;
  return `actor#${calls}:${scale(n)}`;
}
"#,
        )
        .unwrap();
        let out = tempfile::tempdir().unwrap();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: false,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS dataActor + app.rs");
        let probe_file = out.path().join("actor-probe.json");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("wait-for:combined:5000"),
            &[],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "rs:ok|actor#1:40"),
            "expected `rs:ok|actor#1:40`, got {texts:?}\n{probe}"
        );
    }

    // 3. delivery.json signed updates + app.rs: builds real .app with pinned app-code digest.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.updrs","name":"UpdRs"}}"#,
        )
        .unwrap();
        let root_text = signed_root("dev.exact.mac.updrs", "stable");
        fs::write(
            app.join("delivery.json"),
            serde_json::json!({
                "domain": "dev.exact.mac.updrs",
                "channel": "stable",
                "origin": "https://updates.example.com",
                "root_version": 1,
                "root_text": root_text,
                "target": "macos-arm64",
                "runtime_abi": 1,
                "plan_format": exact_plan::FORMAT_VERSION,
                "schema_version": 1
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"component App:
  resource msg = greeting() as shape string
  view:
    column:
      if msg != "":
        text msg testId="msg"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct UpdApp;
exact_app::export!(UpdApp: greeting);
impl UpdApp {
    async fn greeting(&self) -> Result<String, Error> { Ok("signed:ok".into()) }
}
"#,
        )
        .unwrap();
        let out = tempfile::tempdir().unwrap();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: true,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS delivery.json + app.rs");
        let bundled = fs::read(product.bundle.join("Contents/Resources/delivery.json")).unwrap();
        let boot: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bundled).unwrap();
        assert!(
            boot.linked_capabilities
                .iter()
                .any(|c| c.starts_with(exact_delivery::MAC_APP_CODE)),
            "missing {} in {:?}",
            exact_delivery::MAC_APP_CODE,
            boot.linked_capabilities
        );
        let probe_file = out.path().join("upd-probe.json");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("wait-for:msg:5000"),
            &[],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "signed:ok"),
            "expected `signed:ok`, got {texts:?}\n{probe}"
        );
    }

    // 4. host.macos.store (store.rs) + app.rs in one real macOS .app.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.storers","name":"StoreRs"},"host":{"macos":{"store":true,"storeSources":["fromStore"]}}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"component App:
  resource a = fromRs() as shape string
  resource b = fromStore() as shape string
  view:
    column:
      if a != "" && b != "":
        text `${a}|${b}` testId="both"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct StoreCombo;
exact_app::export!(StoreCombo: fromRs);
impl StoreCombo {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs:yes".into()) }
}
"#,
        )
        .unwrap();
        fs::write(
            app.join("store.rs"),
            r#"use exact_engine_api::Reply;
use exact_plan::Value;
use std::path::PathBuf;

pub struct Store;

impl Store {
    pub fn open(_root: PathBuf) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn call(&mut self, source: &str, _args: &[u8]) -> Reply {
        if source == "fromStore" {
            Reply::Called(Ok(Value::from("store:yes").to_bytes()))
        } else {
            Reply::Called(Err(exact_engine_api::CallFailure::new(
                exact_engine_api::CallFailureKind::Unavailable,
                format!("unknown {source}"),
            )))
        }
    }
}
"#,
        )
        .unwrap();
        let out = tempfile::tempdir().unwrap();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: true,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS host.macos.store + app.rs");
        let probe_file = out.path().join("store-probe.json");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("wait-for:both:5000"),
            &[],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "rs:yes|store:yes"),
            "expected `rs:yes|store:yes`, got {texts:?}\n{probe}"
        );
    }
}
