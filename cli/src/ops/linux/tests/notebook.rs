//! The notes app with a small `app.ts`, compiled for one presenter.
use super::super as linux;
use std::path::Path;

pub(super) fn script(path: &str, runner: &str) {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../apps/notes")
        .join(path);
    fs::copy(fixture.join("app.json"), root.join("app.json")).unwrap();
    let source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    let source = source
        .replace(
            "  resource wall",
            "  resource summary = heading(draft) as shape string else empty()\n  resource wall",
        )
        .replace("    column gap=8:", "    column gap=8:\n      text summary");
    fs::write(root.join("app.contract"), &source).unwrap();
    let script = r#"import type { TypeScriptSources } from "./app.contract";
import { preview } from "./preview";
export const heading: TypeScriptSources["heading"] = preview;"#;
    fs::write(root.join("app.ts"), script).unwrap();
    let build = || linux::compile(root, false, None);
    let module = root.join("preview.ts");
    let preview = "export const preview = (s: string) => s.trim();";
    fs::write(&module, preview).unwrap();
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(build().err().unwrap().contains("EXACT_TS_TOOLS_DIR"));
        return;
    }
    let extra = root.join("app.ibc");
    fs::write(&extra, "extra bytecode").unwrap();
    assert!(build().err().unwrap().contains("bytecode"));
    fs::remove_file(extra).unwrap();
    let (app, plan, _) = build().unwrap();
    let presenter = app.provider(&plan);
    assert_eq!(presenter.runner(), runner);
    assert!(linux::needs_verification(presenter, false));
    assert!(!linux::can_prelaunch(presenter));
    let sends = r#"import { fetch } from "exact:http";
export const grants = "net.fetch https://a.test";
export const heading = (s: string) => s + fetch("https://a.test/", {}).status;"#;
    fs::write(root.join("app.ts"), sends).unwrap();
    match runner {
        "exact-linux-origin-script" => {
            let (app, plan, _) = build().unwrap();
            let presenter = app.provider(&plan);
            assert_eq!(presenter.runner(), "exact-linux-origin-script-http");
            assert!(linux::debian_dependencies(&app, &plan, false).contains("ca-certificates"));
        }
        _ => {
            let refusal = build().err().unwrap();
            assert!(refusal.contains("without an account"), "{refusal}");
        }
    }
    fs::write(root.join("app.ts"), script).unwrap();
    fs::write(
        &module,
        "export const preview = (s: string): string => s.length;",
    )
    .unwrap();
    assert!(build().err().unwrap().contains("app.ts"));
    fs::write(&module, preview).unwrap();
    let manifest = root.join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    json["packages"] = serde_json::json!(["@exact/notifications"]);
    json["grants"] = serde_json::json!(["notifications.deliver"]);
    fs::write(manifest, json.to_string()).unwrap();
    let body = source
        .replace(
            "  action add:",
            r#"  action remind:
    post(id="one", title=summary, tapUrl="/")
  action add:"#,
        )
        .replace(
            "      text summary",
            r#"      button "Remind" press=remind"#,
        );
    fs::write(
        root.join("app.contract"),
        format!("use scheduleLocal as post from \"@exact/notifications\"\n{body}"),
    )
    .unwrap();
    if path == "fixtures/local" {
        let (linked, plan, _) = build().unwrap();
        assert_eq!(linked.provider(&plan), linux::api::Provider::Providers);
        assert!(linux::debian_dependencies(&linked, &plan, false)
            .contains("xdg-desktop-portal (>= 1.20)"));
        let bytes = linux::api::encode(&linked, &plan).unwrap();
        use sha2::{Digest, Sha256};
        let decode = linux::api::providers::decode;
        assert!(decode(&bytes, [0; 32]).is_err());
        let (_, decoded) = decode(&bytes, Sha256::digest(&bytes).into()).unwrap();
        assert_eq!(decoded, plan);
    } else {
        let reason = build().err().unwrap();
        assert!(
            reason.contains("@exact/notifications") && reason.contains("account partition"),
            "{reason}"
        );
        json["packages"] = serde_json::json!(["@exact/clipboard"]);
        json["grants"] = serde_json::json!(["clipboard.write"]);
        fs::write(root.join("app.json"), json.to_string()).unwrap();
        let copies = body.replace(
            r#"post(id="one", title=summary, tapUrl="/")"#,
            "writeUrl(url=summary)",
        );
        fs::write(
            root.join("app.contract"),
            format!("use writeUrl from \"@exact/clipboard\"\n{copies}"),
        )
        .unwrap();
        let (linked, plan, _) = build().unwrap();
        assert_eq!(linked.provider(&plan), linux::api::Provider::Providers);
        super::open(&linked, &plan, root).unwrap();
    }
}
