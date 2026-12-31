//! What a bundle must have from either bundler. esbuild takes injected globals, aliases and maps
//! of its inputs as options. For Bun, the build writes them into the staged modules.
use exact_js_ts_build::{factory_esm, Factory, MapWriter, Tools};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const BUNDLERS: [&str; 2] = ["", "bun"];

fn tools_or_skip() -> Option<Tools> {
    let tools = super::resolve_tools_or_skip("both bundlers")?;
    if Command::new("bun").arg("--version").output().is_err() {
        eprintln!("SKIP both bundlers: no Bun on PATH");
        return None;
    }
    Some(tools)
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// The bundle of a session actor and its private map, or the refusal.
fn actor(app: &Path, bundler: &str) -> Result<(String, String), String> {
    let mut driver = Command::new(env!("CARGO_BIN_EXE_exact-ts-build"))
        .env("EXACT_TS_BUNDLER", bundler)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({
        "app_dir": app, "sources": ["session"], "dev": false, "skip_typecheck": false,
        "contract_dts": "export interface TypeScriptSources { session(): Promise<string> }",
        "actor": true, "source_map": true
    });
    let mut input = driver.stdin.take().unwrap();
    input.write_all(request.to_string().as_bytes()).unwrap();
    drop(input);
    let output = driver.wait_with_output().unwrap().stdout;
    let result: Result<[Option<String>; 4], serde_json::Value> =
        serde_json::from_slice(&output).unwrap();
    let [js, _, _, map] = result.map_err(|error| error["message"].as_str().unwrap().to_owned())?;
    Ok((js.unwrap(), map.unwrap()))
}

/// Finds each word of the bundle through its map and expects it in the named original file.
fn find(js: &str, map: &str, originals: &[(&str, &str, &str)]) {
    let script = r#"
import { SourceMap } from "node:module";
const [js, map, originals] = process.argv.slice(1);
const place = (text, at) => {
  const lines = text.slice(0, at).split("\n");
  return [lines.length - 1, lines.at(-1).length];
};
for (const [word, file, text] of JSON.parse(originals)) {
  const found = new SourceMap(JSON.parse(map)).findEntry(...place(js, js.indexOf(word)));
  const got = [found.originalSource, found.originalLine, found.originalColumn];
  const want = [file, ...place(text, text.indexOf(word) - 1)];
  if (!js.includes(word) || String(got) !== String(want)) throw new Error(`${word}: ${got}, not ${want}`);
}"#;
    let originals = serde_json::json!(originals).to_string();
    let run = Command::new("bun")
        .args(["-e", script, js, map, &originals])
        .output()
        .unwrap();
    let why = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{why}\n{js}");
}

#[test]
fn an_actor_gets_its_globals_and_its_reader() {
    if tools_or_skip().is_none() {
        return;
    }
    let entry = r#"import { later } from "later"; import { fetch } from "exact:fetch"; const said = "in the entry";
export const grants = "net.fetch https://api.example.test";
declare const clearInterval: (id: unknown) => void;
export async function session(): Promise<string> {
  const { body } = await fetch("https://api.example.test/run");
  const decoder = new TextDecoder();
  for await (const part of body) await later(decoder.decode(part, { stream: true }));
  clearInterval(1);
  { const setInterval = (word: string) => word; setInterval("of the app"); }
  return said;
}
"#;
    // A minified package has all its code beside the binding of the global.
    let package = r#"export function later(w){if(w==="in the package")return;return new Promise(function(done){setTimeout(done,1,w)})}"#;
    let app = tempfile::tempdir().unwrap();
    write(
        app.path(),
        &[
            ("app.ts", entry),
            ("node_modules/later/index.js", package),
            (
                "node_modules/later/index.d.ts",
                "export function later(word: string): Promise<unknown>;",
            ),
            (
                "node_modules/later/package.json",
                r#"{"name":"later","type":"module","main":"index.js","types":"index.d.ts"}"#,
            ),
        ],
    );
    for bundler in BUNDLERS {
        let (js, map) = actor(app.path(), bundler).unwrap_or_else(|e| panic!("{bundler}: {e}"));
        for kept in ["startTimeout", "readBody", "StreamingDecoder"] {
            assert!(js.contains(kept), "{bundler}: missing {kept}\n{js}");
        }
        // The app's own function of that name hides the global, and nothing opens a socket.
        for dropped in ["startInterval", "bufferedAmount"] {
            assert!(!js.contains(dropped), "{bundler}: {dropped}\n{js}");
        }
        let originals = [
            ("in the entry", "app.ts", entry),
            ("in the package", "node_modules/later/index.js", package),
        ];
        find(&js, &map, &originals);
    }
}

#[test]
fn a_native_bundle_takes_no_browser_entry_and_no_module_of_node() {
    if tools_or_skip().is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let entry =
        "import { word } from \"choice\";\nexport async function session() { return word; }\n";
    let package = |name: &str| format!("export const word: string = \"{name}\";\n");
    write(
        app.path(),
        &[
            ("app.ts", entry),
            (
                "node_modules/choice/package.json",
                r#"{"exports":{".":{"browser":"./browser.ts","default":"./default.ts"}},"browser":"./browser.ts"}"#,
            ),
            ("node_modules/choice/browser.ts", &package("browser")),
            ("node_modules/choice/default.ts", &package("default")),
        ],
    );
    for bundler in BUNDLERS {
        let (js, _) = actor(app.path(), bundler).unwrap();
        assert!(js.contains("\"default\""), "{bundler}: {js}");
    }
    for module in ["node:path", "path", "fs"] {
        let entry = format!(
            "// @ts-ignore\nimport * as node from \"{module}\";\nexport async function session() {{ return String(node); }}\n"
        );
        write(app.path(), &[("app.ts", &entry)]);
        for bundler in BUNDLERS {
            let error = actor(app.path(), bundler).unwrap_err();
            let named = format!("Could not resolve \"{module}\"");
            assert!(error.contains(&named), "{bundler}: {error}");
        }
    }
}

#[test]
fn a_package_entry_that_the_bundle_leaves_out_stops_nothing() {
    if tools_or_skip().is_none() {
        return;
    }
    let entry =
        "import { word } from \"choice\";\nexport async function session() { return word; }\n";
    let app = tempfile::tempdir().unwrap();
    write(
        app.path(),
        &[
            ("app.ts", entry),
            (
                "node_modules/choice/package.json",
                r#"{"type":"module","exports":{"types":"./index.d.ts","browser":"./browser.js","default":"./default.js"}}"#,
            ),
            (
                "node_modules/choice/index.d.ts",
                "export const word: string;",
            ),
            // A type in JavaScript is a syntax error.
            (
                "node_modules/choice/browser.js",
                "export const word: string = setTimeout;\n",
            ),
            (
                "node_modules/choice/default.js",
                "export const word = \"default\";\n",
            ),
        ],
    );
    for bundler in BUNDLERS {
        let (js, _) = actor(app.path(), bundler).unwrap_or_else(|e| panic!("{bundler}: {e}"));
        assert!(js.contains("\"default\""), "{bundler}: {js}");
    }
}

#[test]
fn a_page_factory_has_the_places_of_its_modules() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    // The build wrote the first line. The rest is a copy of the app's file.
    let original = "export const word = \"in the page\";\nexport const wait = () => setTimeout(() => {}, 1);\n";
    let module = format!("const linked = 1;\n{original}");
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        for factory in [Factory::Page, Factory::Login, Factory::Client] {
            let mut page = MapWriter::default();
            page.insert("const linked = 1;\n");
            page.copy(original);
            let link = "export * from './m1.mjs';\n";
            let mut entry = MapWriter::default();
            entry.copy(link);
            let mut maps = vec![entry.finish("entry.ts"), page.finish("page.ts")];
            let files = [("m0.mjs", link.as_bytes()), ("m1.mjs", module.as_bytes())];
            let js = factory_esm(tools, factory, "m0.mjs", files, Some(&mut maps)).unwrap();
            let js = String::from_utf8(js).unwrap();
            assert!(js.starts_with("export async function create(__exactLogin){"));
            assert_eq!(js.contains("@actor."), factory == Factory::Client, "{js}");
            let map = serde_json::json!(maps[0]).to_string();
            find(&js, &map, &[("in the page", "page.ts", original)]);
        }
    }
}

#[test]
fn a_commonjs_package_of_a_page_gets_the_timers_of_its_actor() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let files = [
        (
            "m0.mjs",
            &b"import { later } from './later.cjs';\nexport const start = () => { later(); };\n"[..],
        ),
        (
            "later.cjs",
            b"'use strict'\nexports.later = () => { setTimeout(() => {}, 7); require('timer')(); };\n",
        ),
        (
            "node_modules/timer/index.js",
            b"'use strict'; // import in a comment\nmodule.exports = () => setTimeout(() => {}, 9);\n",
        ),
    ];
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        let js = factory_esm(tools, Factory::Client, "m0.mjs", files, None).unwrap();
        let script = r#"
const { create } = await import("./page.mjs");
const calls = [];
const app = await create({ host: (...call) => calls.push(call.slice(0, 2).join(" ")) });
app.start();
process.stdout.write(calls.join());"#;
        assert_eq!(run_page(&js, script), "@actor.set 7,@actor.set 9");
    }
}

fn run_page(js: &[u8], script: &str) -> String {
    let page = tempfile::tempdir().unwrap();
    fs::write(page.path().join("page.mjs"), js).unwrap();
    let run = Command::new("bun")
        .args(["-e", script])
        .current_dir(page.path())
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8(run.stdout).unwrap()
}

#[test]
fn a_local_module_maps_back_through_the_factory_and_the_linked_source() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let start = r#"import { getInfo } from "@exact/device";
export async function countLetters(text"#;
    let annotation = ":\n  string";
    let end = r#") {
  if (!text) throw new Error("local failure");
  await getInfo();
  return text.length;
}
"#;
    let original = format!("{start}{annotation}{end}");
    let js = format!("{start}{end}");
    super::with_source(app.path(), &original, |req| {
        let mut map = MapWriter::default();
        map.copy(start);
        map.remove(annotation);
        map.copy(end);
        let input = map.finish("app.ts");
        let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
        for tools in [&tools, &bun] {
            let mut maps = vec![input.clone()];
            let bundle =
                exact_js_ts_build::bundle_local_esm(tools, &req, &[&js], Some(&mut maps), None)
                    .unwrap();
            let map = serde_json::json!(maps[0]).to_string();
            find(&bundle, &map, &[("local failure", "app.ts", &original)]);
        }
    });
}

#[test]
fn a_page_reads_storage_and_upload_progress() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    // The page keeps its own name beside the one that the build writes.
    let source = r#"import { uploadProgress } from 'exact:http';
const __exact_web_storage = 0;
export function countLetters(text: string) {
    return import.meta.storage.fs.directories.data.length + (uploadProgress()?.loaded ?? __exact_web_storage);
}"#;
    super::with_source(app.path(), source, |req| {
        let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
        for tools in [&tools, &bun] {
            let files = exact_js_ts_build::bundle_app_sources(
                tools,
                app.path(),
                "org.exact.storage",
                &Default::default(),
                &Default::default(),
                req.contract_dts,
                req.expected_sources,
                &[],
                false,
                Some(Factory::Client),
                None,
                None,
                |_| {},
            )
            .unwrap();
            let script = r#"
const { create } = await import("./page.mjs");
const app = await create({});
process.stdout.write(String(app.countLetters("")));
"#;
            assert_eq!(
                run_page(&files["index.mjs"], script),
                "app:/data".len().to_string()
            );
        }
    });
}
