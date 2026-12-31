use crate::mac_widgets::select;
use serde_json::{json, Value};
use std::fs;

const APP: &str = r#"type Props = { title: string }
type Entry = { date: number, props: Props }
type Time = { epochAtZero: number }
type City = { id: string, title: string }
type Choice = { city: string? }
component App
  state label = "Today"
  resource clock = exactTime() as shape Time
  derive forecast = [Entry(date=clock.epochAtZero, props=Props(title=label))]
  derive cities = [City(id="1", title=label)]
  view
    text label
component Forecast
  inject
    snapshot_configuration: Choice
  props
    title: string
  view
    text (snapshot_configuration.city ?? title)
component Timer
  props
    title: string
  view
    progress start=1000 end=3000 width=58 height=58 border-radius="50%" aria-label=title
component Plain
  props
    title: string
  view
    text title
"#;

fn manifest() -> Value {
    json!({
        "app": {"id": "example.weather", "name": "Weather"},
        "widgets": [
            {"kind": "weather", "families": ["systemSmall", "accessoryRectangular", "systemExtraLarge"],
             "watchFamilies": ["accessoryCorner"], "component": "Forecast", "props": "Props",
             "refresh": "forecast", "preview": {"title": "Today"}, "requiresSecrets": false,
             "configuration": {"title": "Weather", "parameters": [
                 {"name": "city", "type": "entity", "title": "City", "entity": "city"}]}},
            {"kind": "wrist", "families": ["accessoryCircular"], "requiresSecrets": true,
             "component": "Missing", "props": "Props", "refresh": "cities", "preview": {}}
        ],
        "intents": {"entities": {"city": {"title": "City", "rows": "cities"}}},
        "live_activities": [{"kind": "storm", "component": "Missing", "state": "Storm", "preview": {}}],
        "watch": {"source": "missing.contract", "component": "Missing"}
    })
}

#[test]
fn mac_compiles_only_desktop_widgets_and_saves_their_values_and_rows() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.contract"), APP).unwrap();
    fs::write(app.join("app.json"), manifest().to_string()).unwrap();
    let plan = contract::compile(APP).unwrap();
    let selected = select(app, &plan).unwrap().unwrap();
    assert!(!selected.has_refresh());
    assert!(!selected.requires_secrets());
    assert!(selected.saves_values());
    assert!(selected
        .app_swift()
        .contains(r#"("weather.values", ["weather"], "forecast\0clock")"#));
    assert!(selected
        .app_swift()
        .contains(r#"("city.rows", ["weather"], "cities")"#));

    let work = app.join("work");
    let resources = app.join("Resources");
    let (args, choices) = selected
        .module(&work, &resources, "SDK", "arm64-apple-macos14.0")
        .unwrap();
    assert!(choices);
    assert_eq!(&args[..3], ["--sdk", "macosx", "swiftc"]);
    for file in [
        "WidgetChoices.swift",
        "WidgetRows.swift",
        "widget.swiftconstvalues",
    ] {
        assert!(args.iter().any(|arg| arg.ends_with(file)), "{args:?}");
    }
    assert!(work.join("Scene.h").is_file());
    let swift = fs::read_to_string(work.join("Declared.swift")).unwrap();
    assert!(
        swift.contains("[.systemSmall, .systemExtraLarge]"),
        "{swift}"
    );
    assert!(!swift.contains("ActivityWidget"));
    assert_eq!(fs::read_dir(&resources).unwrap().count(), 1);
    exact_plan::Plan::decode(&fs::read(resources.join("weather.plan")).unwrap()).unwrap();
}

#[test]
fn mac_skips_a_bundle_with_no_desktop_family_before_loading_sources() {
    let dir = tempfile::tempdir().unwrap();
    let mut json = manifest();
    json["widgets"][0]["families"] = json!(["accessoryInline"]);
    fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
    let plan = contract::compile("component App\n  view\n    text \"App\"\n").unwrap();
    assert!(select(dir.path(), &plan).unwrap().is_none());
}

#[test]
fn mac_refuses_keychain_access_or_invalid_shapes_for_saved_values() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP).unwrap();
    let plan = contract::compile(APP).unwrap();
    for (pointer, value, expected) in [
        ("/widgets/0/refresh", json!("cities"), "snapshot-refresh"),
        (
            "/intents/entities/city/rows",
            json!("forecast"),
            "snapshot-rows",
        ),
        ("/widgets/0/requiresSecrets", json!(true), "keychain"),
    ] {
        let mut json = manifest();
        *json.pointer_mut(pointer).unwrap() = value;
        fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        let error = select(dir.path(), &plan).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

fn static_widget(app: &std::path::Path, component: &str) -> (Vec<String>, bool) {
    let mut json = manifest();
    json["widgets"][0]["component"] = json!(component);
    json["widgets"][0]
        .as_object_mut()
        .unwrap()
        .remove("configuration");
    fs::write(app.join("app.contract"), APP).unwrap();
    fs::write(app.join("app.json"), json.to_string()).unwrap();
    let selected = select(app, &contract::compile(APP).unwrap())
        .unwrap()
        .unwrap();
    assert!(!selected.app_swift().contains(".rows"));
    selected
        .module(
            &app.join("work"),
            &app.join("Resources"),
            "SDK",
            "arm64-apple-macos14.0",
        )
        .unwrap()
}

#[test]
fn mac_static_widget_needs_no_app_intent_sources_or_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let (args, choices) = static_widget(dir.path(), "Plain");
    assert!(!choices);
    assert!(!args.iter().any(|arg| arg.ends_with("WidgetProgress.swift")));
    assert!(!args.iter().any(|arg| arg.ends_with("WidgetChoices.swift")
        || arg.ends_with("WidgetRows.swift")
        || arg.ends_with(".swiftconstvalues")));
}

fn standalone_manifest() -> Value {
    let mut json = manifest();
    json["widgets"][1] = json!({
        "kind": "daily", "families": ["systemMedium"], "component": "Plain",
        "props": "Props", "refresh": "tomorrow", "preview": {"title": "Tomorrow"}
    });
    json
}

fn standalone() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP).unwrap();
    fs::write(
        dir.path().join("app.json"),
        standalone_manifest().to_string(),
    )
    .unwrap();
    dir
}

#[test]
fn mac_packages_a_callable_refresh_only_for_the_kind_without_a_saved_value() {
    use exact_plan::{Plan, Value};
    let dir = standalone();
    let app = dir.path();
    fs::write(
        app.join("app.ts"),
        "export function tomorrow(now: number) {
            return [{date: now + 1000, props: {title: 'Tomorrow'}}]
        }",
    )
    .unwrap();
    let selected = select(app, &contract::compile(APP).unwrap())
        .unwrap()
        .unwrap();
    assert!(selected.has_refresh());
    assert!(!selected.requires_secrets());
    assert!(selected.saves_values());
    assert!(!selected.app_swift().contains("daily.values"));
    assert!(selected.app_swift().contains("weather.values"));
    let resources = app.join("Resources");
    selected
        .module(
            &app.join("work"),
            &resources,
            "SDK",
            "arm64-apple-macos14.0",
        )
        .unwrap();
    for kind in ["daily", "weather"] {
        let bytes = fs::read(resources.join(format!("{kind}.plan"))).unwrap();
        let drawing = Plan::decode(&bytes).unwrap();
        assert!(drawing.snapshot_refresh.is_none());
    }
    assert!(!resources.join("weather.ibc").exists());
    assert!(!resources.join("weather.refresh").exists());
    let refresh = fs::read(resources.join("daily.refresh")).unwrap();
    let plan = Plan::decode_snapshot(refresh.strip_prefix(b"daily\0").unwrap(), "daily").unwrap();
    let source = plan.source(plan.snapshot_refresh.unwrap());
    assert_eq!(plan.str(source.name), "tomorrow");
    let bytes = fs::read(resources.join("widget.ibc")).unwrap();
    let mut carrier =
        exact_js_ibex::IbexAppCarrier::from_plan(plan, bytes, Default::default()).unwrap();
    let args = Value::list(vec![Value::Number(1234.0)]).to_bytes();
    let (reply, _) = carrier.invoke_bytes("tomorrow", &args).unwrap();
    assert_eq!(
        Value::from_bytes(&reply).unwrap(),
        Value::list(vec![Value::record(vec![
            Value::Number(2234.0),
            Value::record(vec!["Tomorrow".into()])
        ])])
    );
}

#[test]
fn standalone_widgets_share_app_exports_and_only_save_offered_rows() {
    let dir = standalone();
    let app = dir.path();
    let source = APP.replace(
        "  state label",
        "  resource current = currentCity() as shape Props else empty()\n  state label",
    );
    fs::write(app.join("app.contract"), &source).unwrap();
    let plan = contract::compile(&source).unwrap();
    fs::write(
        app.join("app.ts"),
        "export function currentCity() { return {title: 'Oslo'} }
         export function tomorrow(now: number) { return [{date: now, props: currentCity()}] }
         export function nextCity(now: number) { return tomorrow(now + 1000) }",
    )
    .unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(app.join("app.json")).unwrap()).unwrap();
    manifest["widgets"][0]["refresh"] = json!("nextCity");
    for chooses in [true, false] {
        if !chooses {
            let weather = &mut manifest["widgets"][0];
            weather["component"] = json!("Plain");
            weather.as_object_mut().unwrap().remove("configuration");
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let selected = select(app, &plan).unwrap().unwrap();
        assert!(selected.has_refresh());
        assert_eq!(selected.saves_values(), chooses);
        assert_eq!(selected.app_swift().contains("city.rows"), chooses);
        assert_eq!(selected.app_swift().is_empty(), !chooses);
        let resources = app.join("Resources");
        selected
            .module(
                &app.join("work"),
                &resources,
                "SDK",
                "arm64-apple-macos14.0",
            )
            .unwrap();
        assert!(resources.join("widget.ibc").is_file());
        for kind in ["daily", "weather"] {
            assert!(resources.join(format!("{kind}.refresh")).is_file());
            assert!(!resources.join(format!("{kind}.ibc")).exists());
        }
        let sources = selected.source_plan(&plan).unwrap();
        let mut exports = exact_core_plan::app_sources(&sources);
        exports.sort();
        assert_eq!(exports, ["currentCity", "nextCity", "tomorrow"]);
    }
}

#[test]
fn mac_refuses_missing_mistyped_or_privileged_refreshes_before_linking() {
    let dir = standalone();
    let app = dir.path();
    let plan = contract::compile(APP).unwrap();
    for source in [
        None,
        Some("export function another(now: number) { return [] }"),
        Some("export function tomorrow(now: string) { return [] }"),
        Some("export function tomorrow(now: number) { return [{date: now, props: {title: 1}}] }"),
        Some("export function tomorrow(now: number): any { return [{date: now, props: {title: 1}}] }"),
        Some("export const grants = 'secret.keep token'; export function tomorrow(now: number) { return [] }"),
        Some("export const grants = 'net.fetch https://example.com'; export function tomorrow(now: number) { return [] }"),
        Some("export async function tomorrow(now: number) { await fetch('https://example.com'); return [] }"),
    ] {
        if let Some(text) = source {
            fs::write(app.join("app.ts"), text).unwrap();
        }
        let error = select(app, &plan).expect_err("standalone refresh was not checked");
        for word in ["daily", "tomorrow", "app.ts"] {
            assert!(error.contains(word), "{source:?}: {error}");
        }
    }
    fs::write(
        app.join("app.ts"),
        "export function tomorrow(now: number) {
            if (now === 0) throw new Error('no epoch')
            return [{date: now, props: {title: 'Tomorrow'}}]
        }",
    )
    .unwrap();
    let error = select(app, &plan).unwrap_err();
    assert!(
        error.contains("Unix time zero") && error.contains("no epoch"),
        "{error}"
    );
}

const AUTHENTICATED: &str = r#"import { read } from "exact:secrets"
import { fetch } from "exact:http"
export const grants = `secret.keep token
net.fetch https://api.example.test`
export async function tomorrow(now: number) {
    const token = await read("token")
    if (token === null) throw new Error("Sign in")
    const reply = fetch("https://api.example.test/daily", { headers: { Authorization: "Bearer " + token } })
    return [{date: now, props: {title: String(reply.status)}}]
}"#;

#[test]
fn mac_packages_an_authenticated_refresh_without_calling_it() {
    let dir = standalone();
    let app = dir.path();
    let mut manifest = standalone_manifest();
    manifest["widgets"][1]["requiresSecrets"] = json!(true);
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(app.join("app.ts"), AUTHENTICATED).unwrap();
    let selected = select(app, &contract::compile(APP).unwrap())
        .unwrap()
        .unwrap();
    assert!(selected.requires_secrets());
    assert!(selected.saves_values());
    let code = &selected.refreshes.as_ref().unwrap().code;
    assert_eq!(
        exact_js_ibex::secret_grants(code).unwrap(),
        ["secret.keep token"]
    );
    assert_eq!(
        exact_js_ibex::fetch_grants(code).unwrap(),
        ["net.fetch https://api.example.test"]
    );
}

#[test]
fn mac_restricts_the_shared_module_to_explicit_authenticated_refreshes() {
    let dir = standalone();
    let app = dir.path();
    let plan = contract::compile(APP).unwrap();
    let mut manifest = standalone_manifest();
    manifest["widgets"][1]["requiresSecrets"] = json!(true);
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    for (from, to) in [
        ("secret.keep token", ""),
        ("net.fetch https://api.example.test", ""),
        ("secret.keep token", "secret.keep token user-presence"),
        ("secret.keep token", "secret.keep token\nclock"),
        ("secret.keep token", "secret.keep token\nfs.read /data"),
        ("https://api.example.test", "https:"),
        ("https://api.example.test", "https://*.example.test"),
        ("https://api.example.test", "http://api.example.test"),
        ("https://api.example.test", "local-network"),
        ("https://api.example.test", "https://127.0.0.1"),
        ("https://api.example.test", "https://localhost"),
        ("https://api.example.test", "https://[fe80::1]"),
    ] {
        fs::write(app.join("app.ts"), AUTHENTICATED.replacen(from, to, 1)).unwrap();
        let error = select(app, &plan).unwrap_err();
        let expected = if from == "secret.keep token" && to.is_empty() {
            "missing a secret.keep grant"
        } else {
            "requiresSecrets"
        };
        assert!(error.contains(expected), "{from} -> {to}: {error}");
    }
    fs::write(
        app.join("app.ts"),
        AUTHENTICATED.replace("now: number", "now: string"),
    )
    .unwrap();
    let error = select(app, &plan).unwrap_err();
    assert!(
        error.contains("string") && error.contains("number"),
        "{error}"
    );

    fs::write(
        app.join("app.ts"),
        "export const grants = `secret.keep token\nnet.fetch https://api.example.test`
         export function tomorrow(now: number) { return [{date: now, props: {title: 'Today'}}] }",
    )
    .unwrap();
    let error = select(app, &plan).unwrap_err();
    assert!(error.contains("requiresSecrets"), "{error}");

    fs::write(app.join("app.ts"), AUTHENTICATED).unwrap();
    let with_header = format!(
        r#"source account() -> string:
  url "https://api.example.test/account"
  header "Authorization" "Bearer {{secret:token}}"
{APP}"#
    );
    let with_header = with_header.replace(
        "  state label",
        "  resource me = account() as shape string\n  state label",
    );
    let header_plan = contract::compile(&with_header).unwrap();
    let error = select(app, &header_plan).unwrap_err();
    assert!(error.contains("reserved by a request header"), "{error}");

    let mut actor = manifest.clone();
    actor["dataActor"] = json!({"scope": "session-reset", "sources": ["tomorrow"]});
    fs::write(app.join("app.json"), actor.to_string()).unwrap();
    let error = select(app, &plan).unwrap_err();
    assert!(error.contains("dataActor"), "{error}");

    manifest["widgets"][0]["refresh"] = json!("tomorrow");
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let error = select(app, &plan).unwrap_err();
    assert!(error.contains("share app.ts"), "{error}");
    manifest["widgets"][0]["requiresSecrets"] = json!(true);
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    assert!(select(app, &plan).unwrap().unwrap().requires_secrets());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles and renders the SwiftUI widget background"]
fn widget_background_picture() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let (args, _) = static_widget(dir.path(), "Timer");
    assert!(args.iter().any(|arg| arg.ends_with("WidgetProgress.swift")));
    let work = dir.path().join("work");
    let source = work.join("Declared.swift");
    let declared = fs::read_to_string(&source).unwrap().replace("@main", "");
    fs::write(
        source,
        format!("{declared}\nlet macWidgetGroup: String? = nil\n"),
    )
    .unwrap();
    let probe = work.join("picture");
    // ImageRenderer draws a supplied frame, so the probe never opens a Rust session.
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-swift-version",
            "6",
            "-parse-as-library",
            "-target",
            "arm64-apple-macos14.0",
        ])
        .args(args.iter().skip_while(|arg| *arg != "-I"))
        .arg(crate::root().join("apple/widget/WidgetRefresh.swift"))
        .arg(crate::root().join("apple/tool/tests/WidgetBackground.swift"))
        .args(["-Xlinker", "-undefined", "-Xlinker", "dynamic_lookup", "-o"])
        .arg(&probe)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(Command::new(probe).status().unwrap().success());
}
