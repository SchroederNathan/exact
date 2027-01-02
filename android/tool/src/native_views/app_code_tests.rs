//! What compiled app code declares beside a local module.

use super::{aar, resource_app, stage_android_native_views};
use std::fs;

#[test]
fn seeded_compiled_app_code_declares_its_settings_beside_a_local_module() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let path = root.join("app.json");
    let mut config: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    config["android"]["permissions"] = serde_json::json!(["android.permission.NFC"]);
    fs::write(path, config.to_string()).unwrap();
    fs::create_dir(root.join("android")).unwrap();
    let declare = |elements: &str| {
        let xml = format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application>
            <meta-data android:name="example.MODE" android:value="scan"/>{elements}</application></manifest>"#
        );
        fs::write(root.join("android/AndroidManifest.xml"), xml).unwrap();
    };
    declare("");
    let stage = |name: &str| {
        let out = tmp.path().join(name);
        stage_android_native_views(&plan, &root, &out)
            .map(|_| fs::read_to_string(out.join("AndroidManifest.xml")).unwrap())
    };
    let count =
        |xml: &str| ["permission.NFC", "example.MODE"].map(|name| xml.matches(name).count());
    // Without app code both are approvals of what the module's libraries declare.
    assert_eq!(count(&stage("module").unwrap()), [0, 0]);
    fs::write(
        root.join("app.kt"),
        "val exactApp = exactExport(::App, \"unused\")",
    )
    .unwrap();
    crate::check_manifests(&plan, &root, 29).unwrap();
    assert_eq!(count(&stage("code").unwrap()), [1, 1]);
    let service = r#"<service android:name="example.Job" android:exported="false"/>"#;
    declare(service);
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    for text in ["example.Job", "AndroidManifest.xml beside app.contract"] {
        assert!(error.contains(text), "{error}");
    }
    assert_eq!(stage("unclaimed").unwrap_err(), error);
    let library = format!(
        r#"<application xmlns:android="http://schemas.android.com/apk/res/android">{service}</application>"#
    );
    aar(&root, "one", "example.jobs", "R.txt", "", &library);
    crate::check_manifests(&plan, &root, 29).unwrap();
}

#[test]
fn compiled_app_code_keeps_a_right_to_left_approval_that_the_host_takes_over() {
    let (tmp, _) = resource_app();
    let root = tmp.path().join("app");
    let application = r#"<application xmlns:android="http://schemas.android.com/apk/res/android" android:supportsRtl="true"/>"#;
    aar(&root, "one", "example.turns", "R.txt", "", application);
    fs::create_dir(root.join("android")).unwrap();
    fs::write(
        root.join("android/AndroidManifest.xml"),
        format!("<manifest>{application}</manifest>"),
    )
    .unwrap();
    fs::write(
        root.join("app.kt"),
        "val exactApp = exactExport(::App, \"unused\")",
    )
    .unwrap();
    fs::create_dir(root.join("strings")).unwrap();
    for name in ["en", "ar"] {
        fs::write(root.join(format!("strings/{name}.json")), r#"{"hi": "Hi"}"#).unwrap();
    }
    let path = root.join("app.contract");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, source.replace("\"SDK\"", "t(\"hi\")")).unwrap();
    let plan = contract::compile_path(&path).unwrap();
    crate::check_manifests(&plan, &root, 29).unwrap();
    stage_android_native_views(&plan, &root, &tmp.path().join("out")).unwrap();
}
