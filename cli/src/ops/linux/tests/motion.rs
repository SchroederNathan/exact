//! Which windows play motion, and that only an app that moves something gets one that does.
use super::super::{
    api::{self, MotionWindow as Window, Provider},
    app_code, compile,
};
use std::path::Path;

const FADE: &str = " opacity=(told == \"\" ? 0 : 1) transition=\"opacity 1s\"";
const SWIPE: &str = " gesture=\"swipe(left, knee=56, commit=110)\" swipeleft=go";
const TOLD: &str = "  resource told = tell() as shape string else empty()\n";
const NOTES: &str = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  state gone = false
  action go:
    gone = true
  view:
    column gap=8:
      button "Go" press=go
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.id
"#;
type Files = &'static [(&'static str, &'static str)];
const SCRIPT: Files = &[("app.ts", "export const tell = (): string => \"tea\";")];
const SENDS: Files = &[(
    "app.ts",
    "import { fetch } from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\nexport const tell = (): string => String(fetch(\"https://a.test/\", {}).status);",
)];
const CODE: Files = &[("app.rs", RUST)];
/// The collection reads `extra` beside `tell`.
const BOTH: Files = &[
    ("app.rs", RUST),
    ("app.ts", "export const extra = (): string => \"cup\";"),
];
const RUST: &str = "use exact_app::Error;\n#[derive(Default)]\nstruct App;\nexact_app::export!(App: tell);\nimpl App {\n    async fn tell(&self) -> Result<String, Error> { Ok(\"tea\".into()) }\n}\n";

/// Builds `source` with `style` on its first column, and says which program shows it.
fn program(
    manifest: &str,
    source: &str,
    files: Files,
    style: &str,
) -> Result<(Provider, Option<(Vec<&'static str>, String)>), String> {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    let source = source
        .replacen("  view:\n", &format!("{TOLD}  view:\n"), 1)
        .replacen("column gap=8:", &format!("column gap=8{style}:"), 1);
    write("app.json", manifest);
    write("app.contract", &source);
    for (name, text) in files {
        write(name, text);
    }
    let (mut app, plan, _) = compile(dir.path(), false, None)?;
    let provider = app.provider(&plan);
    let Some(code) = &mut app.app_code else {
        super::open(&app, &plan, dir.path())?;
        return Ok((provider, None));
    };
    code.sha256 = "a".repeat(64);
    let sends = code.http;
    let package = api::encode(&app, &plan)?;
    let moves = matches!(provider, Provider::MotionWindow(_));
    let collection = |presenter: Provider, http| match presenter {
        Provider::MotionWindow(_) => {
            api::origin::decode_app_code::<true>(&package, presenter, http).map(drop)
        }
        _ => api::origin::decode_app_code::<false>(&package, presenter, http).map(drop),
    };
    match (provider.base(), moves) {
        (Provider::Account, true) => api::account::decode_with_plan::<true>(&package).map(drop),
        (Provider::Account, false) => api::account::decode(&package).map(drop),
        _ => {
            // The program of another window refuses the package, also for `--verify`.
            for window in [
                Window::Origin,
                Window::OriginScript,
                Window::OriginScriptHttp,
                Window::OriginScriptActor,
            ] {
                let windows = [window.presenter(false), window.presenter(true)];
                for other in windows.into_iter().filter(|other| *other != provider) {
                    let why = collection(other, true).unwrap_err();
                    assert!(
                        why.contains("presenter"),
                        "{provider:?} in {other:?}: {why}"
                    );
                }
            }
            if sends {
                let why = collection(provider, false).unwrap_err();
                assert!(why.contains("outbound HTTP"), "{provider:?}: {why}");
            }
            collection(provider, sends)
        }
    }?;
    let linked = app_code::app_code_host(&app, &plan, false)?;
    Ok((provider, Some(linked)))
}

#[test]
fn a_collection_with_app_code_gets_a_player_only_if_it_moves() {
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    let read = |file: &str| std::fs::read_to_string(notes.join(file)).unwrap();
    let account = read("app.contract");
    let (auth, own) = (
        read("app.json"),
        r#"{"app":{"id":"org.example.tea","name":"Tea"}}"#,
    );
    let sends =
        r#"{"app":{"id":"org.example.tea","name":"Tea"},"grants":["net.fetch https://a.test"]}"#;
    let extra = "  resource more = extra() as shape string\n  view:\n";
    let both = NOTES.replacen("  view:\n", extra, 1);
    let keeps = r#"{"app":{"id":"org.example.tea","name":"Tea"},"dataActor":{"scope":"session-reset","sources":["tell"]}}"#;
    let origin = |motion: bool, http: bool, commands: bool| {
        format!("exact_linux::desktop::app_code::run_origin::<{motion}, {http}>({commands})")
    };
    let signs_in = |motion: bool, commands: bool| {
        format!("exact_linux::desktop::account::run_app_code::<{motion}, false>({commands})")
    };
    for (manifest, source, files, still, window, entries) in [
        (
            own,
            NOTES,
            SCRIPT,
            Provider::OriginScript,
            Window::OriginScript,
            None,
        ),
        (
            own,
            NOTES,
            SENDS,
            Provider::OriginScriptHttp,
            Window::OriginScriptHttp,
            None,
        ),
        (
            keeps,
            NOTES,
            SCRIPT,
            Provider::OriginScriptActor,
            Window::OriginScriptActor,
            None,
        ),
        (
            own,
            NOTES,
            CODE,
            Provider::Origin,
            Window::Origin,
            Some([origin(false, false, false), origin(true, false, true)]),
        ),
        // The compiled code sends, and `app.ts` does not.
        (
            sends,
            &both,
            BOTH,
            Provider::OriginScriptHttp,
            Window::OriginScriptHttp,
            Some([origin(false, true, true), origin(true, true, true)]),
        ),
        (
            &auth,
            &account,
            SCRIPT,
            Provider::AccountScript,
            Window::AccountScript,
            None,
        ),
        (
            &auth,
            &account,
            CODE,
            Provider::Account,
            Window::Account,
            Some([signs_in(false, false), signs_in(true, true)]),
        ),
    ] {
        for (style, moves) in [("", false), (FADE, true)] {
            let (provider, linked) = program(manifest, source, files, style)
                .unwrap_or_else(|why| panic!("{window:?}, {moves}: {why}"));
            let wanted = match moves {
                true => window.presenter(true),
                false => still,
            };
            assert_eq!(provider, wanted);
            let Some(entries) = &entries else {
                assert_eq!(linked, None, "{window:?}");
                continue;
            };
            let (features, entry) = linked.unwrap();
            assert_eq!(entry, entries[usize::from(moves)]);
            let commands = moves || features.contains(&"script");
            assert_eq!(features.contains(&"commands"), commands, "{features:?}");
        }
        if still.collection() && manifest != auth {
            for style in [SWIPE.to_owned(), format!("{FADE}:\n      box{SWIPE}")] {
                let why = program(manifest, source, files, &style).unwrap_err();
                assert!(why.contains("takes no gesture"), "{window:?}: {why}");
            }
        }
    }
}

/// The program of an app that reads its release opens what the build gives it.
#[test]
fn an_app_with_its_release_gets_a_player_only_if_it_moves() {
    const RELEASE: &str = "type Release = { version: string }
component App:
  resource release = exactDelivery() as shape Release
  state told = \"\"
  action go:
    told = \"tea\"
  view:
    column gap=8:
      text release.version
      button \"Go\" press=go
";
    for renderer in ["platform", "uniform"] {
        for (style, still) in [("", true), (FADE, false), (SWIPE, false)] {
            let dir = tempfile::tempdir().unwrap();
            let manifest = format!(
                r#"{{"app":{{"id":"org.example.tea","name":"Tea"}},"renderer":"{renderer}"}}"#
            );
            let source = RELEASE.replace("column gap=8:", &format!("column gap=8{style}:"));
            std::fs::write(dir.path().join("app.json"), manifest).unwrap();
            std::fs::write(dir.path().join("app.contract"), source).unwrap();
            let (app, plan, _) = compile(dir.path(), false, None).unwrap();
            let wanted = match still {
                true => Provider::Facts,
                false => Window::Timed.presenter(true),
            };
            let opened = super::open(&app, &plan, dir.path());
            assert_eq!(opened, Ok(()), "{renderer}, {style}");
            assert_eq!(app.provider(&plan), wanted, "{renderer}, {style}");
        }
    }
}
