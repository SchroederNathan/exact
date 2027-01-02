//! The installed programs of a collection with `app.ts` (LLP 1231.000 D9).
use exact_js_ibex_compile::{compile_bundle, compile_module, BundleInput};
use exact_linux_api::{encode, origin, MotionWindow as Window};
use std::{fs, path::Path, process::Command};

const TEA: &str = r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  state away = false
  resource told = live("tea") as shape string
  action leave:
    away = true
  view:
    column:
      text told
      button "Leave" press=leave
      list virtualized=true height=96 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

/// The package of an app that `window` shows, with a fade if it `moves`.
fn package(root: &Path, window: Window, moves: bool) -> Vec<u8> {
    let keeps = match window {
        Window::OriginScriptActor => r#","dataActor":{"scope":"session-reset","sources":["live"]}"#,
        _ => "",
    };
    let manifest = format!(r#"{{"app":{{"id":"org.example.tea","name":"Tea"}}{keeps}}}"#);
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = "function live(s) { return \"Told \" + s; }\nexport { live };";
    fs::write(root.join("app.ts"), source).unwrap();
    let script = match window {
        Window::OriginScript => compile_module("app.ts", source).unwrap(),
        _ => {
            let source = match window {
                Window::OriginScriptHttp => {
                    "import { fetch } from \"exact:http\";\nfunction live(s) { return s || fetch(\"https://tea.example.org/\"); }\nexport { live };"
                }
                _ => source,
            };
            let exports = source.rfind("export {").unwrap()..source.len();
            let names = [("live".to_owned(), "live".to_owned())];
            let input = BundleInput::admit(source, exports.clone(), &names).unwrap();
            let sends = window == Window::OriginScriptHttp;
            let input = if sends { input.with_http() } else { input };
            let code = compile_bundle("app.bundle.mjs", &input, Some(exports)).unwrap();
            match sends {
                true => code.with_fetch_grants(&["net.fetch https://tea.example.org".into()]),
                false => code.confined_actor(),
            }
        }
    };
    let fades = " opacity=(away ? 0 : 1) transition=\"opacity 1s\"";
    let text = format!("text told{}", if moves { fades } else { "" });
    let file = root.join("app.contract");
    fs::write(&file, TEA.replace("text told", &text)).unwrap();
    let compiled = contract::CompileSession::new().compile_path_ported_for_target(&file, "linux");
    let Ok(contract::PortCompiled::Collection(compiled)) = compiled else {
        panic!("{:?}", compiled.err());
    };
    let described = origin::describe_script(root, compiled.envelope, false, script.bytes);
    let (app, plan) = described.map_err(String::from).unwrap();
    assert_eq!(app.provider(&plan), window.presenter(moves));
    encode(&app, &plan).unwrap()
}

#[test]
fn seeded_a_collection_program_verifies_only_the_packages_of_its_own() {
    for (window, still, moving) in [
        (
            Window::OriginScript,
            env!("CARGO_BIN_EXE_exact-linux-origin-script"),
            env!("CARGO_BIN_EXE_exact-linux-origin-script-motion"),
        ),
        (
            Window::OriginScriptHttp,
            env!("CARGO_BIN_EXE_exact-linux-origin-script-http"),
            env!("CARGO_BIN_EXE_exact-linux-origin-script-http-motion"),
        ),
        (
            Window::OriginScriptActor,
            env!("CARGO_BIN_EXE_exact-linux-origin-script-actor"),
            env!("CARGO_BIN_EXE_exact-linux-origin-script-actor-motion"),
        ),
    ] {
        for (program, plays) in [(still, false), (moving, true)] {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("app");
            fs::copy(program, &app).unwrap();
            for moves in [false, true] {
                let bytes = package(dir.path(), window, moves);
                fs::write(dir.path().join("app.exact"), bytes).unwrap();
                let out = Command::new(&app).arg("--verify").output().unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                let case = format!("{program}, moves: {moves}: {said}");
                assert_eq!(out.status.success(), moves == plays, "{case}");
            }
        }
    }
}
