use super::super::{actor, api, compile};
use serde_json::{json, Value};
use std::path::Path;

const APP: &str = r#"routes nav:
  home "/"
component App:
  mutation saved as shape number
  action add:
    send saved = addNote("Milk")
  action leave:
    nav = reset(nav, path("home"))
  view:
    column:
      button "Add" press=add
      button "Sign out" press=leave
"#;
const NOTES: &str = "const store: string[] = [];
export function addNote(text: string): number { return store.push(text); }";
const KEEPER: &str = r#"import { write } from "exact:secrets";
export const grants = "secret.keep note";
export async function addNote(text: string): Promise<number> { await write("note", text); return 1; }"#;

fn app(contract: &str, script: &str, more: Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = json!({
        "app": { "id": "org.example.notes", "name": "Notes" },
        "dataActor": { "scope": "session-reset", "sources": ["addNote"] }
    });
    let rows = manifest.as_object_mut().unwrap();
    rows.extend(more.as_object().unwrap().clone());
    rows.retain(|_, row| !row.is_null());
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write("app.contract", contract);
    write("app.ts", script);
    write("app.json", &manifest.to_string());
    dir
}

fn built(root: &Path, dev: bool) -> Result<(api::App, exact_plan::Plan), String> {
    let release = api::delivery::Release {
        version: "1.0.0",
        build_number: None,
    };
    let (app, plan, _) = compile(root, dev, (!dev).then_some(release))?;
    Ok((app, plan))
}

#[test]
fn an_app_that_keeps_a_client_gets_its_own_presenter() {
    let uniform = json!({ "renderer": "uniform" });
    for (script, more) in [(NOTES, json!({})), (KEEPER, json!({})), (NOTES, uniform)] {
        let dir = app(APP, script, more);
        for dev in [true, false] {
            let (app, plan) = built(dir.path(), dev).unwrap();
            assert_eq!(app.provider(&plan), api::Provider::ScriptActor);
            assert_eq!(app.data_actor, ["addNote"]);
            let package = api::encode(&app, &plan).unwrap();
            api::script::decode_actor(&package).unwrap();
            let depends = super::super::debian_dependencies(&app, &plan, false);
            assert!(depends.contains("libsecret-1-0"), "{depends}");
            let ordinary = api::Provider::ScriptHttp;
            api::script::decode_sending::<false>(&package, ordinary).unwrap_err();
        }
    }
    let dir = app(APP, NOTES, json!({ "dataActor": null }));
    let (app, plan) = built(dir.path(), true).unwrap();
    assert_eq!(app.provider(&plan), api::Provider::Script);
    assert!(app.data_actor.is_empty());
}

#[test]
fn the_actor_presenter_refuses_compiled_app_code() {
    let dir = app(APP, NOTES, json!({}));
    std::fs::write(
        dir.path().join("app.rs"),
        "exact_app::export!(Notes: notes);",
    )
    .unwrap();
    for dev in [true, false] {
        assert_eq!(
            built(dir.path(), dev).err().as_deref(),
            Some("Remove dataActor from app.json when using app.rs.")
        );
    }
}

#[test]
fn what_cannot_stand_beside_the_client_is_named_with_the_remedy() {
    let why = |contract: &str, script: &str, more: Value| {
        let dir = app(contract, script, more);
        built(dir.path(), true).err().unwrap_or_default()
    };
    let refused = |contract: &str, more: Value, what: &str| {
        assert_eq!(why(contract, NOTES, more), actor::refusal(what));
    };
    let updates = json!({ "host": { "linux": { "updates": { "mode": "nextLaunch" } } } });
    refused(APP, updates, "`host.linux.updates`");
    let reminds = format!("use setAppBadge from \"@exact/notifications\"\n{APP}")
        .replace("    send saved", "    setAppBadge(count=1)\n    send saved");
    let reminders = json!({
        "packages": ["@exact/notifications"], "grants": ["notifications.deliver"]
    });
    refused(
        &reminds,
        reminders,
        "`scheduleLocal`, `cancelLocal` or `setAppBadge`",
    );
    let uses = |package: &str, names: &str, state: &str| {
        let source = format!("use {names} from \"{package}\"\n{APP}");
        let source = source.replace("  mutation saved", &format!("  {state}\n  mutation saved"));
        refused(
            &source,
            json!({ "packages": [package], "grants": ["net.dns-sd _speaker._tcp"] }),
            &format!("`{package}`"),
        );
    };
    uses(
        "@exact/local-network",
        "nearbyServices, NearbyServices",
        "resource near = nearbyServices(type=\"_speaker._tcp\") as shape NearbyServices",
    );
    uses(
        "@exact/app-icon",
        "appIcon, AppIcon",
        "resource icon = appIcon() as shape AppIcon",
    );
    uses(
        "@exact/clipboard",
        "clipboardKinds, ClipboardKinds",
        "resource kinds = clipboardKinds() as shape ClipboardKinds",
    );
    let records = APP
        .replace(
            "component App:",
            "type Note = { id: string }
collection list: Note key id origin:
  order (id)
component App:",
        )
        .replace(
            "      button \"Add\"",
            "      list virtualized=true height=200 estimated-item-height=48:
        for n in list:
          row height=48:
            text n.id
      button \"Add\"",
        );
    let refusal = why(&records, NOTES, json!({}));
    assert!(
        refusal.contains("Remove dataActor or the collection"),
        "{refusal}"
    );
    let drags = format!("{APP}      link href=\"/\" draggable=true dataTransfer=DataTransfer(text=\"Milk\") width=99 height=70:
        text \"Milk\"\n");
    refused(&drags, json!({}), "drag and drop");
    let policy = KEEPER.replace("secret.keep note", "secret.keep note user-presence");
    let why = why(APP, &policy, json!({}));
    assert!(why.contains("Remove the policy from its"), "{why}");
}

#[test]
fn kept_secrets_need_the_client_in_each_kind_of_build() {
    let check = |more: Value, release: bool| {
        let dir = app(APP, KEEPER, more);
        let mut args = vec!["check".to_owned(), "linux".into()];
        args.extend(release.then(|| "--release".into()));
        let found = crate::run(&args, dir.path()).findings;
        found.into_iter().map(|d| d.message).collect::<Vec<_>>()
    };
    // Another system refuses a release build before it reads the app.
    let releases = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    for release in [false, true].into_iter().filter(|r| !r || releases) {
        assert_eq!(check(json!({}), release), Vec::<String>::new());
        let refused = check(json!({ "dataActor": null }), release);
        let remedy = "name the sources that use the secret in `dataActor`";
        assert!(
            refused.iter().any(|why| why.contains(remedy)),
            "{refused:?}"
        );
    }
}
