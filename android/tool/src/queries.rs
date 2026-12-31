//! Link the app's data crate into the Android session library.
use crate::Result;
use exact_engine_carrier::{live, Generated, Inputs};
use exact_plan::Plan;
use std::{collections::HashSet, fs, path::Path};

pub fn select(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &Plan,
    standalone: bool,
    origin: bool,
) -> Result<Option<live::Selection>> {
    if crate::app_code::present(app) && exact_library_build::drawing_only_module(app) {
        return Ok(None);
    }
    let app_code_owned: Vec<String> = if crate::app_code::present(app) {
        crate::app_code::sources(app).unwrap_or_default()
    } else {
        Vec::new()
    };
    let remaining: Vec<String> = exact_core_plan::app_sources(plan)
        .into_iter()
        .filter(|name| !app_code_owned.iter().any(|s| s == name))
        .collect();
    let Some(package) = manifest
        .json
        .pointer("/rust/module/package")
        .and_then(|v| v.as_str())
        .filter(|_| !remaining.is_empty() && live::unanswered(app))
    else {
        return Ok(None);
    };
    let sources = remaining.join(", ");
    if !standalone {
        return Err(format!(
            "rust.module.package `{package}` needs a standalone Android build for {sources}. Build from a checkout on macOS or Linux without a host pack or export the sources from app.ts."
        ));
    }
    if !manifest.data_actor().is_empty() {
        return Err(format!(
            "Remove dataActor for rust.module.package `{package}` or export {sources} from app.ts."
        ));
    }
    let grants = contract::data_grants(app)?;
    let mut selected = live::admit(app, package, origin)
        .map_err(|why| format!("Android cannot answer {sources}. {why}"))?;
    selected.grants = grants;
    if selected.keeps_secrets() {
        crate::check_secret_owner(Some(&manifest.json))?;
    }
    Ok(Some(selected))
}

pub(crate) fn needs_bytecode(
    plan: &Plan,
    dex_classes: &HashSet<String>,
    android_exports: &HashSet<&str>,
    bytecode: bool,
) -> Result<bool> {
    let queries = dex_classes.contains("exact.android.RustSources");
    let calls = exact_core_plan::has_app_sources(plan);
    for method in ["createStandalone", "wake"] {
        let export = format!("Java_exact_android_RustSources_{method}");
        reject_if!(android_exports.contains(export.as_str()) != queries =>
                "RustSources and {export} must ship together. Rebuild the Android host.");
    }
    reject_if!(queries && (!calls || bytecode) =>
            "RustSources requires app sources without app.ibc. Rebuild the Android host.");
    Ok(calls && !queries)
}

/// Write the outer cdylib in the APK stage. Cargo's JSON goes to the same
/// artifact reader that copies the ordinary host under the Android build lock.
pub(crate) fn build(
    app: &Path,
    stage: &Path,
    target: &Path,
    profile: &str,
    features: &[std::ffi::OsString],
) -> Result<()> {
    let root = crate::workspace()?;
    let plan = crate::read_plan(&stage.join("assets/app.plan"))?;
    let manifest = crate::hybrid_verify::app_manifest(app)?;
    let selected = select(app, &manifest, &plan, true, false)?
        .ok_or("Android needs a live rust.module.package or exports from app.ts.")?;
    reject_if!(selected.sdk.canonicalize().ok().as_ref() != Some(&root) => "Use exact-data-seam and exact-logic-abi from the same checkout as the Android builder.");
    let features = features
        .iter()
        .filter(|s| *s != "--features")
        .map(|s| s.to_str().ok_or("expected an Android host feature"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let workspace = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| e.to_string())?
        .parse::<toml::Table>()
        .map_err(|e| e.to_string())?;
    let mut profiles = workspace
        .get("profile")
        .and_then(toml::Value::as_table)
        .ok_or("Restore the build profiles in the checkout's Cargo.toml.")?
        .clone();
    profiles.retain(|name, _| matches!(name, "host-dev" | "release" | "web"));
    let head = format!(
        r#"[package]
name = "exact-android-queries"
version = "0.0.0"
edition = "2021"
[lib]
path = "link.rs"
crate-type = ["cdylib"]
{}"#,
        toml::to_string(&toml::toml! { profile = profiles }).map_err(|e| e.to_string())?
    );
    let generated = Generated {
        head: &head,
        crates: &[
            ("exact-android", "android/hybrid", &features),
            ("exact-engine-carrier", "engine/carrier", &[]),
        ],
    };
    let inputs = Inputs::checkout(&selected.data, &selected.package, &root, &generated)?;
    let dir = query_stage(stage)?;
    fs::write(dir.join("Cargo.toml"), inputs.manifest()).map_err(|e| e.to_string())?;
    let app_code_owned: Vec<String> = if crate::app_code::present(app) {
        crate::app_code::sources(app).unwrap_or_default()
    } else {
        Vec::new()
    };
    let names: Vec<String> = exact_core_plan::app_sources(&plan)
        .into_iter()
        .filter(|name| !app_code_owned.iter().any(|s| s == name))
        .collect();
    let make = exact_engine_carrier::construct(&selected.constructor);
    let mut host = if selected.keeps_secrets() {
        format!("exact_android::query_secrets({:?})", selected.grants)
    } else {
        "exact_engine_carrier::Nothing".into()
    };
    let (paths, binding) = if selected.keeps_files() {
        host = format!(
            "exact_android::query_files({:?}, folders, {host})",
            selected.grants
        );
        (", folders: [String; 2]", ", folders")
    } else {
        ("", "")
    };
    let link = format!(
        r#"#![allow(dead_code, non_upper_case_globals, unused_imports)]
exact_android::register_rust_sources!({names:?}, |wake{paths}| {{
    exact_android::query_worker(wake, move |wake| {{
        let mut source = exact_engine_carrier::Waking::new({make}, move || wake());
        let mut host = {host};
        move |name, args, waits| source.answer_with(name, args, &mut exact_engine_carrier::While(&mut host, waits))
    }})
}}{binding});
"#
    );
    fs::write(dir.join("link.rs"), link).map_err(|e| e.to_string())?;
    inputs.lock(&dir, target)?;
    let status = inputs
        .cargo("build", &dir, target)?
        .args([
            "--profile",
            profile,
            "--config",
            &format!("profile.{profile}.strip=false"),
            "--target",
            &std::env::var("EXACT_ANDROID_QUERY_TARGET")
                .unwrap_or_else(|_| "aarch64-linux-android".into()),
            "--message-format=json-render-diagnostics",
            "--target-dir",
        ])
        .arg(target)
        .status()
        .map_err(|e| e.to_string())?;
    reject_if!(!status.success() => "Cannot link {} into the Android app.", selected.package);
    Ok(())
}

fn query_stage(stage: &Path) -> Result<std::path::PathBuf> {
    let dir = stage.join("queries");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[test]
fn both_arm_targets_can_stage_the_same_data_crate() {
    let stage = tempfile::tempdir().unwrap();
    for abi in ["arm64-v8a", "armeabi-v7a"] {
        let dir = query_stage(stage.path()).unwrap();
        fs::write(dir.join("link.rs"), abi).unwrap();
    }
}

#[test]
fn rust_query_grants_select_services_and_require_a_secret_owner() {
    let app = tempfile::tempdir().unwrap();
    let file = |name: &str, text: &str| {
        let path = app.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    file(
        "app.contract",
        "component App:\n  resource token = token() as shape string\n  view:\n    text token\n",
    );
    file(
        "app.json",
        r#"{"app":{"id":"com.example.keeps","name":"Keeps"},"rust":{"module":{"package":"keeps-logic"}}}"#,
    );
    file(
        "data/src/lib.rs",
        "fn grants(&self) -> &str {\n    \"fs.read app:/outside\"\n}\n",
    );
    let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let refusal = select(app.path(), &manifest, &plan, true, false).unwrap_err();
    assert!(refusal.contains("`fs.read app:/outside`"), "{refusal}");

    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    file(
        "logic/Cargo.toml",
        &format!(
            r#"[package]
name="keeps-logic"
version="0.1.0"
[lib]
crate-type=["cdylib"]
[dependencies]
keeps={{path="../data"}}
exact-logic-abi={{path={:?}}}
"#,
            sdk.join("logic/abi")
        ),
    );
    file(
        "logic/src/lib.rs",
        "exact_logic_abi::export!(keeps::Reader, keeps::Reader::default());",
    );
    file(
        "data/Cargo.toml",
        &format!(
            r#"[package]
name="keeps"
version="0.1.0"
[dependencies]
exact-data-seam={{path={:?}}}
"#,
            sdk.join("data/seam")
        ),
    );
    for grant in [
        "fs.read app:/data",
        "fs.write app:/tmp",
        "secret.keep reader.token",
    ] {
        file(
            "data/src/lib.rs",
            &format!("fn grants(&self) -> &str {{\n    {grant:?}\n}}\n"),
        );
        let selected = select(app.path(), &manifest, &plan, true, false)
            .unwrap()
            .unwrap();
        assert_eq!(selected.keeps_files(), grant.starts_with("fs."));
        assert_eq!(selected.keeps_secrets(), grant.starts_with("secret."));
    }
    let mut anonymous = manifest;
    anonymous.json["app"]["id"] = serde_json::Value::Null;
    let error = select(app.path(), &anonymous, &plan, true, false).unwrap_err();
    assert!(error.contains("app identity"), "{error}");
}
