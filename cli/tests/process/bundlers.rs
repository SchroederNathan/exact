//! `EXACT_TS_BUNDLER` changes the bundler of an app, and nothing that the app does.
use super::*;
use std::fs;
use std::path::Path;

const BUNDLERS: [&str; 2] = ["", "bun"];

fn exact(app: &Path, bundler: &str, args: &[&str]) -> (bool, serde_json::Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(args)
        .arg("--json")
        .current_dir(app)
        .env("EXACT_TS_BUNDLER", bundler)
        .output()
        .unwrap();
    let envelope = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.success(), envelope)
}

fn write(app: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = app.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn tools_or_skip() -> bool {
    let bun = Command::new("bun").arg("--version").output().is_ok();
    let found = bun && exact_js_ts_build::Tools::resolve().is_ok();
    if !found {
        eprintln!("SKIP both bundlers: install Bun and the TypeScript tools");
    }
    found
}

/// The app and its package get the actor's timers, which follow the clock of the test.
#[test]
fn a_session_actor_passes_the_same_test_with_either_bundler() {
    if !tools_or_skip() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    write(
        app.path(),
        &[
            (
                "app.json",
                r#"{"app":{"id":"dev.exact.bundlers","name":"Bundlers"},"dataActor":{"scope":"session-reset","sources":["wait"]}}"#,
            ),
            (
                "app.contract",
                r#"routes nav:
  home "/"

component App:
  resource word = wait("milk") as shape string
  view:
    text word testId="word"
"#,
            ),
            (
                "app.test.contract",
                r#"test "timers":
  expect text "word" == ""
  clock +100
  expect text "word" == "Hello milk"
  expect no failures
"#,
            ),
            (
                "app.ts",
                r#"import { later } from "later";

export async function wait(text: string): Promise<string> {
  const word = await later(text);
  await new Promise((done) => setTimeout(done, 5));
  return `Hello ${word}`;
}
"#,
            ),
            (
                "node_modules/later/package.json",
                r#"{"name":"later","type":"module","main":"index.js","types":"index.d.ts"}"#,
            ),
            (
                "node_modules/later/index.js",
                "export const later = (word) => new Promise((done) => setTimeout(done, 1, word));\n",
            ),
            (
                "node_modules/later/index.d.ts",
                "export function later(word: string): Promise<string>;\n",
            ),
        ],
    );
    for bundler in BUNDLERS {
        let (passed, said) = exact(app.path(), bundler, &["test"]);
        assert!(passed, "{bundler}: {said}");
    }
}

/// The publisher of a module's web code reads text that only esbuild writes.
#[test]
fn bun_refuses_the_web_code_of_a_module_by_name() {
    if !tools_or_skip() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    write(
        app.path(),
        &[
            (
                "app.json",
                r#"{"app":{"id":"dev.exact.bundlers","name":"Bundlers"},"packages":["local/one"]}"#,
            ),
            (
                "app.contract",
                r#"component App:
  resource said = read() as shape number
  view:
    text `${said}`
"#,
            ),
            (
                "modules/one/module.contract",
                "module:\n  async ping() -> number\n",
            ),
            (
                "app.ts",
                "import { ping } from \"local/one\";\nexport async function read(): Promise<number> { return ping(); }\n",
            ),
            (
                "modules/one/web/index.mjs",
                "export const ping = async () => 7;\n",
            ),
        ],
    );
    let out = app.path().join("out");
    let build = ["build", "web", "--out", out.to_str().unwrap()];
    let (built, said) = exact(app.path(), "", &build);
    assert!(built, "{said}");
    let (built, said) = exact(app.path(), "bun", &build);
    assert!(!built, "{said}");
    let said = said["findings"].to_string();
    assert!(
        said.contains("local/one: Bun cannot bundle the web code of a module"),
        "{said}"
    );
}
