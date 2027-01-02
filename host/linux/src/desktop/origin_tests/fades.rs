//! What moves in the window of a collection and app.ts (LLP 1231.000 D9).
use super::*;
use crate::desktop::layers::tests::{alone, Hand};

const NOTES: &str = r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  state away = false
  resource told = live("tea") as shape string
  action leave:
    away = true
    write notes.add(Note(title="Two teas"))
  view:
    column width=300 height=300:
      text told
      text "Fades" opacity=(away ? 0 : 1) transition="opacity 1s linear"
      button "Leave" press=leave width=80
      list virtualized=true height=96 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

const LIVE: &str = "export function live(s: string): string { return \"Told \" + s; }";

type Read = fn(&[u8]) -> Result<Opened, String>;
type Connects = fn(&mut api::App) -> Option<script::Connections>;

/// Packs the app with `script` and opens it as the program of `window` does.
fn plays(
    test: &str,
    window: api::MotionWindow,
    manifest: &str,
    script: impl FnOnce(&std::path::Path) -> Vec<u8>,
    (read, connect): (Read, Connects),
) {
    let hand = async {
        let hand = Hand::opened("Told tea").await;
        hand.fades("Leave", "Fades").await;
        hand.shows("Two teas").await;
        hand.0.close();
    };
    alone(&format!("origin::tests::fades::{test}"), hand, |name| {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let module = script(root);
        let app = format!(r#""app":{{"id":"org.example.tea","name":"{name}"}}"#);
        std::fs::write(root.join("app.json"), format!("{{{app}{manifest}}}")).unwrap();
        let file = root.join("app.contract");
        // The bundle of a test that sends exports `ask` alone.
        let source = match root.join("grants").exists() {
            true => NOTES.replace("live(", "ask("),
            false => NOTES.to_owned(),
        };
        std::fs::write(&file, source).unwrap();
        let compiled =
            contract::CompileSession::new().compile_path_ported_for_target(&file, "linux");
        let compiled = match compiled.map_err(|e| contract::format_compile_errors(&e))? {
            contract::PortCompiled::Collection(compiled) => compiled,
            _ => return Err("a collection".into()),
        };
        let described = api::origin::describe_script(root, compiled.envelope, false, module);
        let (app, plan) = described.map_err(String::from)?;
        let opened = read(&api::encode(&app, &plan)?)?;
        let (mut app, plan) = admitted(opened, window.presenter(true))?;
        let calls = connect(&mut app);
        present::<true>(app, plan, LaunchUrl::default(), false, true, calls)
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_collection_with_a_script_plays_its_motion() {
    plays(
        "a_collection_with_a_script_plays_its_motion",
        api::MotionWindow::OriginScript,
        "",
        |root| module(root, LIVE),
        (api::origin::decode_script::<true>, script::connect::<()>),
    );
}

#[cfg(feature = "script-http")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_collection_with_a_script_that_sends_plays_its_motion() {
    plays(
        "a_collection_with_a_script_that_sends_plays_its_motion",
        api::MotionWindow::OriginScriptHttp,
        "",
        |root| {
            std::fs::write(root.join("grants"), "net.fetch https://tea.example.org").unwrap();
            let source = r#"import { fetch } from "exact:http";
function ask(s) { return s ? "Told " + s : fetch("https://tea.example.org/"); }
export { ask };"#;
            module(root, source)
        },
        (
            api::origin::decode_sending::<true>,
            script::connect::<std::sync::Arc<crate::app_files::AppFiles>>,
        ),
    );
}

#[cfg(feature = "script-actor")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_collection_with_a_client_plays_its_motion() {
    plays(
        "a_collection_with_a_client_plays_its_motion",
        api::MotionWindow::OriginScriptActor,
        r#","dataActor":{"scope":"session-reset","sources":["live"]}"#,
        |root| {
            // The manifest names a source that `app.ts` exports.
            std::fs::write(root.join("app.ts"), LIVE).unwrap();
            crate::data_actor::tests::module("it.live = (s) => \"Told \" + s;", &[], &[])
        },
        (api::origin::decode_actor::<true>, script::actor::connect),
    );
}
