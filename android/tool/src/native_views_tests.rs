//! Android provider staging and signed carrier selection (LLP 1172.008.003 D2–D3).

use crate::hybrid_verify::{
    parse_verify_hybrid_args, verify_hybrid_with, HybridExpectation, HybridVerifyOptions,
};
use crate::hybrid_verify_tests::{build_zip, minimal_dex, MockTools};
use crate::native_views::stage_android_native_views;
use crate::native_views_library_tests::build_for_java;
use crate::tests::elf;
use crate::PAGE;
use std::ffi::OsString;

mod provider_dex_tests;

fn compile_app(
    manifest_json: &str,
    source: &str,
) -> (tempfile::TempDir, exact_plan::Plan, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("app.json"), manifest_json).unwrap();
    std::fs::write(app.join("app.contract"), source).unwrap();
    let bytes = contract::compile_path(&app.join("app.contract"))
        .expect("compile contract")
        .encode();
    let plan = exact_plan::Plan::decode(&bytes).expect("decode plan");
    (dir, plan, bytes)
}

#[test]
fn source_link_stages_the_custom_tab_only_when_reached() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("staged");
    let stage = |app: &std::path::Path| {
        let (plan, _) = contract::compile_path_for_build(
            &app.join("app.contract"),
            Default::default(),
            Some("android"),
        )
        .unwrap()
        .compiled
        .0
        .unwrap();
        stage_android_native_views(&plan, app, &out).unwrap()
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(stage(&root.join("apps/hello")), 0);
    assert!(!out.exists());
    let reader = root.join("modules/packages/in-app-browser/tests/reader");
    let unbound = contract::compile_path(&reader.join("app.contract")).unwrap();
    let refused = stage_android_native_views(&unbound, &reader, &out).unwrap_err();
    assert!(
        refused.contains("openBrowser") && !out.exists(),
        "{refused}"
    );
    assert_eq!(stage(&reader), 1);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.support.customtabs.action.CustomTabsService"));
    assert!(manifest.contains("android.intent.action.VIEW"));
    assert!(manifest.contains(r#"android:scheme="https""#));
    assert!(manifest.contains(r#"android:scheme="http""#));
    assert!(read("calls.kt").contains("local/@exact/in-app-browser/openBrowser"));
}

pub(crate) fn multi_class_dex(descriptors: &[&str]) -> Vec<u8> {
    let n = descriptors.len() as u32;
    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + descriptors.len() * 4;
    let class_defs_off = type_ids_off + descriptors.len() * 4;
    let mut data_off = class_defs_off + descriptors.len() * 32;
    let mut string_offsets = Vec::with_capacity(descriptors.len());
    let mut strings_blob = Vec::new();
    for desc in descriptors {
        string_offsets.push(data_off as u32);
        strings_blob.push(desc.len() as u8);
        strings_blob.extend_from_slice(desc.as_bytes());
        strings_blob.push(0);
        data_off += 1 + desc.len() + 1;
    }
    let mut dex = vec![0u8; data_off.max(256)];
    dex[..8].copy_from_slice(b"dex\n039\0");
    let dex_len = dex.len() as u32;
    dex[0x20..0x24].copy_from_slice(&dex_len.to_le_bytes());
    dex[0x24..0x28].copy_from_slice(&0x70u32.to_le_bytes());
    dex[0x28..0x2c].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    dex[0x38..0x3c].copy_from_slice(&n.to_le_bytes());
    dex[0x3c..0x40].copy_from_slice(&(string_ids_off as u32).to_le_bytes());
    dex[0x40..0x44].copy_from_slice(&n.to_le_bytes());
    dex[0x44..0x48].copy_from_slice(&(type_ids_off as u32).to_le_bytes());
    dex[0x60..0x64].copy_from_slice(&n.to_le_bytes());
    dex[0x64..0x68].copy_from_slice(&(class_defs_off as u32).to_le_bytes());
    for (i, off) in string_offsets.iter().enumerate() {
        let s = string_ids_off + i * 4;
        dex[s..s + 4].copy_from_slice(&off.to_le_bytes());
        let t = type_ids_off + i * 4;
        dex[t..t + 4].copy_from_slice(&(i as u32).to_le_bytes());
        let c = class_defs_off + i * 32;
        dex[c..c + 4].copy_from_slice(&(i as u32).to_le_bytes());
    }
    let blob_start = class_defs_off + descriptors.len() * 32;
    dex[blob_start..blob_start + strings_blob.len()].copy_from_slice(&strings_blob);
    dex
}

#[test]
fn seeded_parse_verify_hybrid_args_refuses_conflicting_native_view_flags() {
    let args = |xs: &[&str]| xs.iter().map(OsString::from).collect::<Vec<_>>();
    let err = parse_verify_hybrid_args(
        &args(&["app.apk", "--expect-native-views", "--no-native-views"]),
        "usage",
    )
    .unwrap_err();
    assert!(err.contains("conflicting"), "{err}");
    let err = parse_verify_hybrid_args(
        &args(&["app.apk", "--no-native-views", "--expect-native-views"]),
        "usage",
    )
    .unwrap_err();
    assert!(err.contains("conflicting"), "{err}");
    assert_eq!(
        parse_verify_hybrid_args(&args(&["app.apk", "--expect-native-views"]), "usage")
            .unwrap()
            .expect_native_views,
        Some(true)
    );
}

#[test]
fn resolves_two_namespaces_without_parsing_kotlin_and_only_grants_selected_permissions() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    for slug in ["one", "two"] {
        let dir = app.join("modules").join(slug);
        std::fs::create_dir_all(dir.join("android")).unwrap();
        std::fs::write(dir.join("module.contract"),
            "type Undone = { left: number }\nmodule:\n  async read(z: string, a: number) -> unit\n  async unused() -> number\n  async verify(key: Id<Meter>) -> Id<Meter>\n  present open() -> string\n  stream live: string lossless(3)\n  stream newest: string latest-value\n  stream find(z: string, a: number): string latest-value\n  view meter-box:\n    prop label: string\n    command select(key: Id<Meter>) once\n    command undo() -> Undone once\n").unwrap();
        std::fs::write(
            dir.join("android/Meter.kt"),
            format!(
                "package exact.local.{slug}\n// fun exactModule( ... Kotlin checks the signature\n"
            ),
        )
        .unwrap();
    }
    let manifest =
        r#"{"app":{"id":"dev.exact.meters","name":"Meters"},"packages":["local/one","local/two"]}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use read as left, meter-box as meter-left from "local/one"
use read as right, meter-box as meter-right from "local/two"
component App:
  action sample:
    left(a=1,z="left")
    right(a=2,z="right")
  view:
    column:
      meter-left label="a" height=40
      meter-right label="b" height=40
      button "Read" press=sample
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let out = tmp.path().join("staged");
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    assert_eq!(stage_android_native_views(&plain, &app, &out).unwrap(), 0);
    assert!(!out.exists());
    assert!(stage_android_native_views(&plan, &app, &app.join("nested")).is_err());

    let fragment = app.join("modules/two/android/AndroidManifest.xml");
    std::fs::write(&fragment, r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><uses-permission android:name="android.permission.CAMERA"/></manifest>"#).unwrap();
    assert!(stage_android_native_views(&plan, &app, &out)
        .unwrap_err()
        .contains("android.permissions"));
    assert!(!out.exists());
    let mut approved: serde_json::Value = serde_json::from_str(manifest).unwrap();
    approved["android"] = serde_json::json!({"permissions":["android.permission.CAMERA"]});
    std::fs::write(app.join("app.json"), approved.to_string()).unwrap();
    // The app also requests the permission. Only the second module may prompt for it.
    std::fs::create_dir(app.join("android")).unwrap();
    std::fs::copy(&fragment, app.join("android/AndroidManifest.xml")).unwrap();
    assert_eq!(stage_android_native_views(&plan, &app, &out).unwrap(), 2);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    for slug in ["one", "two"] {
        let source = read(&format!("provider_{slug}/Meter.kt"));
        assert!(source.starts_with(&format!("package exact.local.{slug}\n")));
        assert!(read("nv_entry.kt").contains(&format!("local-s3-{slug}-meter-box")));
        assert!(read("calls.kt").contains(&format!("exact.local.{slug}.invokeExact")));
    }
    let record: exact_module_schema::local::Release =
        serde_json::from_str(&read("ExactModules.json")).unwrap();
    assert_eq!(record.implementations.len(), 2);
    let body = read("bindings_0.kt");
    assert!(body.find("args.number()").unwrap() < body.find("args.text()").unwrap());
    assert!(body.contains("`read`(context, a0, a1)"));
    assert!(read("calls.kt").contains(r#""local/one/open" -> setOf<String>()"#));
    assert!(read("calls.kt")
        .contains(r#""local/two/open" -> setOf<String>("android.permission.CAMERA")"#));
    assert!(body.contains("`unused`(context)"));
    let verify = body.split_once("\"verify\" -> {").unwrap().1;
    assert!(body.contains("value class ExactId_Meter(val value: String)"));
    assert!(verify.contains("val a0: ExactId_Meter = ExactId_Meter(args.text())"));
    assert!(verify.contains("val value: ExactId_Meter = exact.local.one.`verify`(context, a0)"));
    assert!(verify.contains("out.text(value.value)"));
    // A view reads the arguments of a command by name, as strings.
    let select = body.split_once("\"meter-box.select\" -> {").unwrap().1;
    assert!(select.contains("val a0: String = args.text()"));
    assert!(
        select.contains(r#""select", mapOf("key" to a0)).let {}"#),
        "{select}"
    );
    let undo = body.split_once("\"meter-box.undo\" -> {").unwrap().1;
    assert!(undo.contains(r#""undo", mapOf()) as `Undone`"#), "{undo}");
    assert!(body.contains("`live`(context) { sample: String ->"));
    // The arguments arrive in the order of their names and leave in the declared order.
    let find = body.split_once("\"find\" -> {").unwrap().1;
    assert!(find.contains("args.start(2)"));
    assert!(
        find.find("val a1: Double = args.number()").unwrap()
            < find.find("val a0: String = args.text()").unwrap()
    );
    assert!(find.contains("`find`(context, a0, a1) { sample: String ->"));
    // The Android build looks for this call to keep the sharing of streams.
    assert!(body.contains("emit(out.finish(), true)"));
    assert!(body.contains("emit(out.finish(), false)"));
    assert!(read("AndroidManifest.xml").contains("android.permission.CAMERA"));
    assert!(stage_android_native_views(&plan, &app, &out).is_err());
    assert_eq!(read("bindings_0.kt"), body);
    std::fs::write(
        fragment,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
            <application>
                <service android:name="example.RecorderService"/>
                <receiver/>
            </application>
        </manifest>"#,
    )
    .unwrap();
    let bad = tmp.path().join("bad");
    let report = stage_android_native_views(&plan, &app, &bad).unwrap_err();
    assert_eq!(crate::check_manifests(&plan, &app, 29).unwrap_err(), report);
    for child in ["service example.RecorderService", "receiver"] {
        assert!(
            report
                .lines()
                .any(|line| line.contains("local/two -> AndroidManifest.xml")
                    && line.contains(child)
                    && line.contains("LLP 1172.008.003 D2–D3")),
            "{report}"
        );
    }
    assert!(!bad.exists());
}

#[test]
fn seeded_hybrid_verify_enforces_native_view_p9_isolation_and_presence() {
    let so = elf(PAGE);
    let exp = HybridExpectation {
        manifest: None,
        package: "dev.exact.mapapp".into(),
        world: None,
        min_sdk: 29,
        allow_cleartext: false,
    };

    let (_, _, plain_plan_bytes) = compile_app(
        r#"{"name":"Plain","app":{"id":"dev.exact.mapapp","name":"Plain"}}"#,
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    let map_manifest = r#"{"name":"MapApp","app":{"id":"dev.exact.mapapp","name":"MapApp"},"modules":["map-box"]}"#;
    let (map, nv_plan, nv_plan_bytes) = compile_app(
        map_manifest,
        "component App:\n  view:\n    map-box city=\"sf\" width=200 height=120\n",
    );

    // The APK below supplies synthetic provider DEX. A bare tag by itself supplies no Kotlin.
    let err =
        stage_android_native_views(&nv_plan, &map.path().join("app"), &map.path().join("stage"))
            .unwrap_err();
    assert!(err.contains("local/<slug>"), "{err}");

    let mut nv_so_tools = MockTools::plain("dev.exact.mapapp", false);
    nv_so_tools.android_dynamic_symbols = Some(format!(
        "{}0000000000001100 T Java_exact_android_ExactNativeViewHost_nativeCapability\n",
        nv_so_tools.android_symbols
    ));
    nv_so_tools
        .android_symbols
        .push_str("0000000000002000 t exact_android::native_views::encode_native_views_tail\n");

    // Seed 1: Non-native-view APK leaking any native-view class in DEX refused (P9).
    for leaked_desc in [
        "Lexact/android/ExactModule;",
        "Lexact/android/ExactNativeInstance;",
        "Lexact/android/ExactNativeEvents;",
        "Lexact/android/ExactNativeContainer;",
        "Lexact/android/ExactNativeViewHost$NativeBinding;",
        "Lexact/android/app/GeneratedExactModuleEntry;",
    ] {
        let leaked_dex = minimal_dex(leaked_desc);
        let apk = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &leaked_dex, 0),
                ("assets/app.plan", &plain_plan_bytes, 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ],
            true,
        );
        let err = verify_hybrid_with(
            &apk,
            &HybridVerifyOptions::default(),
            &exp,
            &MockTools::plain("dev.exact.mapapp", false),
        )
        .unwrap_err();
        assert!(
            err.contains("zero-native-view isolation"),
            "expected P9 refusal for {leaked_desc}, got: {err}"
        );
    }

    // Seed 2: Non-native-view APK leaking capability export in shipped .so refused even without --unstripped-android.
    let plain_dex = minimal_dex("Lexact/android/ExactActivity;");
    let plain_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &plain_dex, 0),
            ("assets/app.plan", &plain_plan_bytes, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &plain_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &nv_so_tools,
    )
    .unwrap_err();
    assert!(err.contains("zero-native-view isolation"), "{err}");

    // Seed 3: Non-native-view APK leaking exact_android::native_views symbols in unstripped .so refused.
    let mut leaked_unstripped_only = MockTools::plain("dev.exact.mapapp", false);
    leaked_unstripped_only
        .android_symbols
        .push_str("0000000000002000 t exact_android::native_views::encode_native_views_tail\n");
    let err = verify_hybrid_with(
        &plain_apk,
        &HybridVerifyOptions {
            unstripped_android: Some("android.so".into()),
            ..Default::default()
        },
        &exp,
        &leaked_unstripped_only,
    )
    .unwrap_err();
    assert!(err.contains("zero-native-view isolation"), "{err}");

    // Seed 4: Corrupt assets/app.plan fails closed (P13).
    let corrupt_plan_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &plain_dex, 0),
            ("assets/app.plan", b"NOT-A-VALID-PLAN", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &corrupt_plan_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .unwrap_err();
    assert!(err.contains("assets/app.plan decode failed"), "{err}");

    // Seed 5: Malformed DEX header, unsupported version, trailing bytes, non-descriptor class,
    // missing primary classes.dex, and numbering gap all fail closed (P13).
    let mut bad_header_dex = plain_dex.clone();
    bad_header_dex[0x24..0x28].copy_from_slice(&0x50u32.to_le_bytes());
    let mut bad_version_dex = plain_dex.clone();
    bad_version_dex[4..7].copy_from_slice(b"099");
    let mut v041_legacy_dex = plain_dex.clone();
    v041_legacy_dex[4..7].copy_from_slice(b"041");
    let mut trailing_dex = plain_dex.clone();
    trailing_dex.extend_from_slice(&[0u8; 4]);
    let bad_desc_dex = minimal_dex("NOT_A_DESCRIPTOR");
    for bad_dex in [
        b"NOT-A-DEX".as_slice(),
        &bad_header_dex,
        &bad_version_dex,
        &v041_legacy_dex,
        &trailing_dex,
        &bad_desc_dex,
    ] {
        let apk = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", bad_dex, 0),
                ("assets/app.plan", &plain_plan_bytes, 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ],
            true,
        );
        let err = verify_hybrid_with(
            &apk,
            &HybridVerifyOptions::default(),
            &exp,
            &MockTools::plain("dev.exact.mapapp", false),
        )
        .unwrap_err();
        assert!(err.contains("malformed DEX"), "{err}");
    }
    let only_classes2 = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes2.dex", &plain_dex, 0),
            ("assets/app.plan", &plain_plan_bytes, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &only_classes2,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .unwrap_err();
    assert!(err.contains("canonical contiguous"), "{err}");

    let gap_dex_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &plain_dex, 0),
            ("classes3.dex", &plain_dex, 0),
            ("assets/app.plan", &plain_plan_bytes, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &gap_dex_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .unwrap_err();
    assert!(err.contains("canonical contiguous"), "{err}");

    // Seed 5b: Duplicate class definitions across DEX files are refused (P13).
    let dup_dex_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &plain_dex, 0),
            ("classes2.dex", &plain_dex, 0),
            ("assets/app.plan", &plain_plan_bytes, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &dup_dex_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .unwrap_err();
    assert!(err.contains("duplicate DEX class definitions"), "{err}");

    // Seed 6: Omit one required class at a time from an otherwise valid APK.
    let all_nv_descs = [
        ("Lexact/android/SceneOverflowIndex;", "SceneOverflowIndex"),
        ("Lexact/android/ExactNativeViewHost;", "ExactNativeViewHost"),
        ("Lexact/android/ExactModule;", "ExactModule"),
        ("Lexact/android/ExactNativeInstance;", "ExactNativeInstance"),
        ("Lexact/android/ExactNativeEvents;", "ExactNativeEvents"),
        (
            "Lexact/android/ExactNativeContainer;",
            "ExactNativeContainer",
        ),
        ("Lexact/android/ExactModuleEntry;", "ExactModuleEntry"),
        (
            "Lexact/android/app/GeneratedExactModuleEntry;",
            "GeneratedExactModuleEntry",
        ),
    ];
    let nv_apk = |plan: &[u8], omit: Option<&str>| {
        let mut descs = vec!["Lexact/android/ExactActivity;"];
        for (desc, name) in all_nv_descs {
            if Some(name) != omit {
                descs.push(desc);
            }
        }
        build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &multi_class_dex(&descs), 0),
                ("assets/app.plan", plan, 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ],
            true,
        )
    };
    let verify =
        |apk: &[u8]| verify_hybrid_with(apk, &HybridVerifyOptions::default(), &exp, &nv_so_tools);
    let (_, _, mixed) = compile_app(
        map_manifest,
        r#"component App:
  view:
    column:
      scroll overflow-x="auto" overflow-y="hidden":
        row:
          for label in ["One", "Two", "Three", "Four"] key=label:
            text label width=240 flex-shrink=0
      map-box city="sf" width=200 height=120
"#,
    );
    verify(&nv_apk(&mixed, None)).unwrap();
    let err = verify(&nv_apk(&mixed, Some("SceneOverflowIndex"))).unwrap_err();
    assert!(err.contains("SceneOverflowIndex"), "{err}");
    for (_, expected_name) in all_nv_descs {
        let err = verify(&nv_apk(&nv_plan_bytes, Some(expected_name))).unwrap_err();
        assert!(
            err.contains(expected_name),
            "omitting {expected_name} must fail closed, got: {err}"
        );
    }

    // Seed 7: Native-view APK whose shipped .so lacks dynamic capability export refused even without --unstripped-android.
    let valid_nv_apk = nv_apk(&nv_plan_bytes, None);
    let err = verify_hybrid_with(
        &valid_nv_apk,
        &HybridVerifyOptions {
            expect_native_views: Some(true),
            ..Default::default()
        },
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .unwrap_err();
    assert!(
        err.contains("Java_exact_android_ExactNativeViewHost_nativeCapability"),
        "{err}"
    );

    // Seed 8: Expectation flag mismatch against assets/app.plan refused (P13).
    let err = verify_hybrid_with(
        &valid_nv_apk,
        &HybridVerifyOptions {
            expect_native_views: Some(false),
            ..Default::default()
        },
        &exp,
        &nv_so_tools,
    )
    .unwrap_err();
    assert!(err.contains("disagrees"), "{err}");

    // Seed 9: DEX MUTF-8 decodes supplementary Unicode surrogate pairs and rejects wrong utf16_size.
    let mut mutf8_dex = vec![0u8; 256];
    mutf8_dex[..8].copy_from_slice(b"dex\n039\0");
    let mutf8_len = mutf8_dex.len() as u32;
    mutf8_dex[0x20..0x24].copy_from_slice(&mutf8_len.to_le_bytes());
    mutf8_dex[0x24..0x28].copy_from_slice(&0x70u32.to_le_bytes());
    mutf8_dex[0x28..0x2c].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    mutf8_dex[0x38..0x3c].copy_from_slice(&1u32.to_le_bytes());
    mutf8_dex[0x3c..0x40].copy_from_slice(&0x70u32.to_le_bytes());
    mutf8_dex[0x40..0x44].copy_from_slice(&1u32.to_le_bytes());
    mutf8_dex[0x44..0x48].copy_from_slice(&0x74u32.to_le_bytes());
    mutf8_dex[0x60..0x64].copy_from_slice(&1u32.to_le_bytes());
    mutf8_dex[0x64..0x68].copy_from_slice(&0x80u32.to_le_bytes());
    mutf8_dex[0x70..0x74].copy_from_slice(&0xa0u32.to_le_bytes());
    mutf8_dex[0x74..0x78].copy_from_slice(&0u32.to_le_bytes());
    // "Lmyapp/V" (8) + U+1F600 as MUTF-8 surrogate pair (2 UTF-16 units, 6 bytes) + ";" (1) = 11 UTF-16 units.
    let mutf8_bytes: &[u8] = &[
        b'L', b'm', b'y', b'a', b'p', b'p', b'/', b'V', 0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80, b';',
    ];
    mutf8_dex[0xa0] = 11;
    mutf8_dex[0xa1..0xa1 + mutf8_bytes.len()].copy_from_slice(mutf8_bytes);
    mutf8_dex[0xa1 + mutf8_bytes.len()] = 0;
    let mutf8_ok_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &mutf8_dex, 0),
            ("assets/app.plan", &plain_plan_bytes, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    verify_hybrid_with(
        &mutf8_ok_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .expect("valid MUTF-8 supplementary Unicode DEX class descriptor must pass");

    mutf8_dex[0xa0] = 10; // wrong declared UTF-16 code-unit length
    let mutf8_bad_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &mutf8_dex, 0),
            ("assets/app.plan", &plain_plan_bytes, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &mutf8_bad_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("dev.exact.mapapp", false),
    )
    .unwrap_err();
    assert!(err.contains("malformed DEX"), "{err}");

    // Seed 10: Plain APK DEX leaking optional OcclusionSyncCache classes (e.g. D8 build) refused (P9).
    for leaked_desc in [
        "Lexact/android/OcclusionSyncCache;",
        "Lexact/android/OcclusionSyncCache$ParentIndex;",
        "Lexact/android/OcclusionSyncCacheKt;",
    ] {
        let leaked_cache_dex = multi_class_dex(&["Lexact/android/ExactActivity;", leaked_desc]);
        let leaked_cache_apk = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &leaked_cache_dex, 0),
                ("assets/app.plan", &plain_plan_bytes, 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ],
            true,
        );
        let err = verify_hybrid_with(
            &leaked_cache_apk,
            &HybridVerifyOptions {
                expect_native_views: Some(false),
                ..Default::default()
            },
            &exp,
            &MockTools::plain("dev.exact.mapapp", false),
        )
        .unwrap_err();
        assert!(
            err.contains("OcclusionSyncCache") && err.contains("P9"),
            "leaked {leaked_desc} must fail closed, got: {err}"
        );
    }

    // Valid native-view APK passes when the plan, DEX and both libraries agree.
    verify_hybrid_with(
        &valid_nv_apk,
        &HybridVerifyOptions {
            expect_native_views: Some(true),
            unstripped_android: Some("android.so".into()),
            ..Default::default()
        },
        &exp,
        &nv_so_tools,
    )
    .expect("valid native-view APK must pass");
}

mod manifest_tests;
#[path = "native_views/protocol_tests.rs"]
mod protocol;

#[test]
fn account_plan_stages_a_browser_session_and_rejects_missing_userinfo() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json");
    let source = include_str!("../../hybrid/tests/fixtures/account/app.contract");
    let (dir, plan, _) = compile_app(app, source);
    let root = dir.path().join("app");
    let out = dir.path().join("out");
    stage_android_native_views(&plan, &root, &out).unwrap();
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(calls.contains("exactSignIn") && calls.contains("exactAccount"));
    assert!(calls.contains("resource=https%3A%2F%2Fexample.org%2Fbooks"));
    let provider = std::fs::read_to_string(out.join("Account.kt")).unwrap();
    assert!(provider.contains("invalid_userinfo") && provider.contains("userinfo_unavailable"));
    let mut missing: serde_json::Value = serde_json::from_str(app).unwrap();
    missing["auth"]
        .as_object_mut()
        .unwrap()
        .remove("userInfoEndpoint");
    std::fs::write(root.join("app.json"), missing.to_string()).unwrap();
    let error = stage_android_native_views(&plan, &root, &dir.path().join("bad")).unwrap_err();
    assert!(error.contains("userInfoEndpoint"), "{error}");
}

fn android_plan(app: &std::path::Path) -> exact_plan::Plan {
    let compile = contract::compile_path_for_build(
        &app.join("app.contract"),
        Default::default(),
        Some("android"),
    )
    .unwrap();
    compile.compiled.0.unwrap().0
}

fn stage_package(app: &std::path::Path, out: &std::path::Path) {
    stage_android_native_views(&android_plan(app), app, out).unwrap();
}

#[test]
fn recording_level_uses_the_packaged_recorder_and_no_camera() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/media/tests/meter");
    let out = dir.path().join("meter");
    stage_package(&app, &out);
    assert!(out.join("RecordingLevel.kt").is_file());
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("android.permission.RECORD_AUDIO"));
    assert!(!manifest.contains("android.permission.CAMERA"));

    let voice = dir.path().join("voice");
    std::fs::create_dir(&voice).unwrap();
    std::fs::copy(app.join("app.json"), voice.join("app.json")).unwrap();
    std::fs::write(
        voice.join("app.contract"),
        r#"use startAudioRecording from "@exact/media"
component App:
  action record:
    startAudioRecording()
  view:
    button "Record" press=record
"#,
    )
    .unwrap();
    let plain = dir.path().join("plain");
    stage_package(&voice, &plain);
    assert!(plain.join("RecordingProvider.kt").is_file());
    assert!(!plain.join("RecordingLevel.kt").exists());
}

#[path = "../../hybrid/tests/jvm/tools.rs"]
mod tools;

#[path = "native_views/maps_tests.rs"]
mod maps;
#[path = "native_views/provider_tests.rs"]
mod providers;
#[path = "native_views/scanner_tests.rs"]
mod scanner;

#[test]
fn location_asks_for_the_approximate_permission_it_explains() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/location/tests/nearby");
    let out = dir.path().join("nearby");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.permission.ACCESS_COARSE_LOCATION"));
    assert!(!manifest.contains("android.permission.ACCESS_FINE_LOCATION"));
    assert!(read("calls.kt").contains(
        r#""local/@exact/location/getCurrentPosition" -> setOf("android.permission.ACCESS_COARSE_LOCATION")"#
    ));

    let copy = dir.path().join("unexplained");
    std::fs::create_dir(&copy).unwrap();
    let config = std::fs::read_to_string(app.join("app.json")).unwrap();
    std::fs::write(
        copy.join("app.json"),
        config.replace("Shows what is near you.", " "),
    )
    .unwrap();
    let error = stage_android_native_views(&android_plan(&app), &copy, &dir.path().join("bad"))
        .unwrap_err();
    assert!(
        error.contains("Explain android.permission.ACCESS_COARSE_LOCATION"),
        "{error}"
    );
}

#[test]
fn local_auth_links_the_framework_prompt_with_its_permission() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/local-auth/tests/unlock");
    let out = dir.path().join("unlock");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(read("AndroidManifest.xml").contains("android.permission.USE_BIOMETRIC"));
    assert!(!read("LocalAuth.kt").contains("androidx."));
    // Only the prompt holds the screen, and it asks for no runtime permission.
    let calls = read("calls.kt");
    assert!(calls.contains(r#""local/@exact/local-auth/authenticate" -> setOf<String>()"#));
    assert!(!calls.contains(r#"local-auth/canAuthenticate""#));
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn local_auth_through_generated_calls() {
    run_generated_calls("local-auth", "unlock", "exact.android.LocalAuthTestKt");
}

#[test]
fn a_kotlin_record_is_constructed_in_its_declared_order_and_read_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/android-runtime/tests/notes");
    let out = dir.path().join("notes");
    stage_package(&app, &out);
    let source = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|file| std::fs::read_to_string(file.unwrap().path()).ok())
        .find(|text| text.contains("class `Reading`"))
        .unwrap();
    for code in [
        "data class `Reading`(val `zone`: String, val `at`: Double, val `exact`: Boolean)",
        "`Reading`(`at` = args.number(), `exact` = args.boolean(), `zone` = args.text())",
    ] {
        assert!(source.contains(code), "{code}\n{source}");
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn recording_level_through_generated_calls() {
    run_generated_calls("media", "meter", "exact.android.RecordingTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn network_changes_through_generated_calls() {
    run_generated_calls("device", "reconnect", "exact.android.DeviceTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn location_through_generated_calls() {
    run_generated_calls("location", "nearby", "exact.android.LocationTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn nearby_services_through_generated_calls() {
    run_generated_calls(
        "local-network",
        "speakers",
        "exact.android.LocalNetworkTestKt",
    );
}

/// Writes the types that the host's calls take from the activity.
fn activity_types(dir: &std::path::Path) -> std::path::PathBuf {
    let host = dir.join("Host.kt");
    std::fs::write(
        &host,
        "package exact.android
internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Any?>>
internal interface OwnerGate { fun post(block: Runnable): Boolean }
",
    )
    .unwrap();
    host
}

/// `build.sh` compiles an app's modules against the host classes it lists, not against the host.
#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn generated_calls_compile_against_the_listed_host_classes() {
    let script = include_str!("../../hybrid/build.sh");
    let start = script.find("mkdir -p \"$nv_stage/api/").unwrap();
    let end = script[start..].find("(cd \"$nv_stage/api\"").unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join("staged");
    stage_package(
        &root.join("../../modules/packages/location/tests/nearby"),
        &staged,
    );
    let jdk = tools::Jdk::resolve(&["java"]);
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let host = compile_generated_calls(&jdk, &empty, &[activity_types(dir.path())]);
    let mut list = std::process::Command::new("sh");
    list.args(["-euc", &script[start..start + end]])
        .env("stage", dir.path())
        .env("nv_stage", dir.path());
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let mut calls = kotlinc();
    calls
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(
            std::env::join_paths([
                &tools::android_jar(36, true),
                &stdlib,
                &dir.path().join("api"),
            ])
            .unwrap(),
        )
        .arg("-d")
        .arg(dir.path().join("calls"))
        .arg(&staged);
    for mut command in [host, list, calls] {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            tools::diagnostic(&output.stderr)
        );
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin, Java 17 or newer and R8_JAR"]
fn only_an_app_that_asks_links_the_permission_request() {
    let r8 = std::env::var("R8_JAR").unwrap();
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages");
    let rules =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hybrid/app/proguard-rules.pro");
    let jdk = tools::Jdk::resolve(&["java"]);
    // `unlock` opens the system's prompt, which needs no permission request.
    for (app, asks) in [
        ("local-auth/tests/unlock", false),
        ("location/tests/nearby", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged");
        stage_package(&packages.join(app), &staged);
        let host = activity_types(dir.path());
        // The activity calls the kept methods.
        std::fs::write(
            dir.path().join("host.pro"),
            "-keepclassmembers class exact.android.LocalCalls { <init>(...); *** *Calls(...); *** permissionResult(...); }",
        )
        .unwrap();
        let compile = compile_generated_calls(&jdk, &staged, &[host]);
        let mut pack = jdk.command("jar");
        pack.args(["cf", "calls.jar", "-C", "classes", "."]);
        let mut shrink = jdk.command("java");
        shrink
            .args(["-cp", &r8, "com.android.tools.r8.R8", "--release"])
            .args(["--min-api", "29", "--pg-conf", "host.pro", "--pg-conf"])
            .arg(&rules)
            .arg("--lib")
            .arg(tools::android_jar(36, true))
            .args(["--output", ".", "calls.jar"])
            .arg(tools::kotlin(&jdk).1);
        for mut command in [compile, pack, shrink] {
            let output = command.current_dir(dir.path()).output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                tools::diagnostic(&output.stderr)
            );
        }
        let dex = std::fs::read(dir.path().join("classes.dex")).unwrap();
        let request = b"Undeclared Android permission";
        let linked = dex.windows(request.len()).any(|text| text == request);
        assert_eq!(linked, asks, "{app}");
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn contacts_through_generated_calls() {
    run_generated_calls("contacts", "invite", "exact.android.ContactsTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn clipboard_through_generated_calls() {
    run_generated_calls("clipboard", "paste", "exact.android.ReadTextTestKt");
    let doubles = ["android-write"];
    run_with_doubles(
        "clipboard",
        "sensitive",
        "exact.android.WriteTestKt",
        &doubles,
    );
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn reminders_through_generated_calls() {
    run_generated_calls("notifications", "ring", "exact.android.ReminderTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn passkeys_through_generated_calls() {
    run_generated_calls("passkeys", "account", "exact.android.PasskeysTestKt");
}

/// build.sh gives the tool these when it links libraries. The tests of one process share them.
fn set_link_inputs() {
    let jdk = tools::Jdk::resolve(&["java"]);
    std::env::set_var("KOTLIN_STDLIB", tools::kotlin(&jdk).1);
    std::env::set_var("EXACT_ANDROID_JAR", tools::android_jar(36, true));
    std::env::set_var("EXACT_AAPT2", crate::hybrid_sdk(false).unwrap().0.aapt2);
    std::env::set_var("EXACT_ANDROID_PACKAGE", "dev.exact.alarm");
}

#[test]
#[ignore = "requires the Android SDK, Gradle, Kotlin and Java 17 or newer"]
fn push_through_generated_calls() {
    set_link_inputs();
    let doubles = &["android", "firebase"];
    run_with_doubles(
        "notifications",
        "alarm",
        "exact.android.PushTestKt",
        doubles,
    );
}

#[test]
#[ignore = "requires the Android SDK, Gradle and Java 17 or newer"]
fn only_an_iframe_with_a_tab_setting_links_webkit() {
    set_link_inputs();
    for (setting, linked) in [
        (r#"sandbox="allow-scripts""#, false),
        (r#"partition="persist:work""#, true),
    ] {
        let source =
            format!("component App\n  view\n    iframe src=\"https://example.com/\" {setting}\n");
        let (dir, plan, _) =
            compile_app(r#"{"app":{"id":"dev.exact.alarm","name":"Tab"}}"#, &source);
        let out = dir.path().join("staged");
        stage_android_native_views(&plan, &dir.path().join("app"), &out).unwrap();
        let holds = std::fs::read_dir(&out).into_iter().flatten().any(|file| {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            let name = b"androidx/webkit/ProfileStore.class";
            bytes.windows(name.len()).any(|at| at == name)
        });
        assert_eq!(holds, linked, "{setting}");
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn rust_through_generated_calls() {
    run_generated_calls("../android-runtime", "notes", "exact.android.RustTestKt");
    a_swapped_id_does_not_compile();
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn supabase_through_generated_calls() {
    let dir = tempfile::tempdir().unwrap();
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hybrid/tests");
    let staged = dir.path().join("supabase");
    stage_package(&tests.join("fixtures/supabase"), &staged);
    let provider = staged.join("provider_supabase/Provider.kt");
    let source = std::fs::read_to_string(&provider).unwrap();
    let named = source
        .replace("replace-with-project-ref", "project")
        .replace("replace-with-publishable-key", "sb_publishable_test");
    assert_ne!(source, named);
    std::fs::write(&provider, named).unwrap();
    let jvm = tests.join("jvm");
    let doubles = [jvm.join("SupabaseTest.kt"), jvm.join("supabase")];
    run_staged(&staged, "exact.local.supabase.SupabaseTest", &doubles);
}

fn a_swapped_id_does_not_compile() {
    let dir = tempfile::tempdir().unwrap();
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/android-runtime/tests");
    let staged = dir.path().join("notes");
    stage_package(&tests.join("notes"), &staged);
    let provider = staged.join("provider_clock/Clock.kt");
    let source = std::fs::read_to_string(&provider).unwrap();
    let swapped = source.replace("Moved(card, destination,", "Moved(destination, card,");
    assert_ne!(source, swapped);
    std::fs::write(&provider, swapped).unwrap();
    let jdk = tools::Jdk::resolve(&["java"]);
    let output = compile_generated_calls(&jdk, &staged, &[tests.join("android")])
        .output()
        .unwrap();
    let reason = String::from_utf8_lossy(&output.stderr);
    let mismatch = "actual type is 'ExactId_Deck', but 'ExactId_Card' was expected";
    assert!(reason.contains(mismatch), "{reason}");
}

fn run_generated_calls(package: &str, app: &str, main: &str) {
    run_with_doubles(package, app, main, &["android"]);
}

/// Compiles an app's staged modules with the doubles beside it, then runs `main` in the Java VM.
fn run_with_doubles(package: &str, app: &str, main: &str, doubles: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = root
        .join("../../modules/packages")
        .join(package)
        .join("tests");
    let staged = dir.path().join(app);
    let app = fixtures.join(app);
    stage_package(&app, &staged);
    build_for_java(&android_plan(&app), &app, dir.path());
    let doubles: Vec<_> = doubles.iter().map(|name| fixtures.join(name)).collect();
    run_staged(&staged, main, &doubles);
}

fn run_staged(staged: &std::path::Path, main: &str, doubles: &[std::path::PathBuf]) {
    let jdk = tools::Jdk::resolve(&["java"]);
    let sdk = tools::android_jar(36, true);
    let stdlib = tools::kotlin(&jdk).1;
    let dir = staged.parent().unwrap();
    let compile = compile_generated_calls(&jdk, staged, doubles);
    let mut run = jdk.command("java");
    run.current_dir(dir)
        .arg("-Djava.library.path=libraries")
        .arg("-cp")
        .arg(std::env::join_paths([&dir.join("classes"), &stdlib, &sdk]).unwrap())
        .arg(main);
    for mut command in [compile, run] {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            tools::diagnostic(&output.stderr)
        );
    }
}

/// Compiles staged modules with the host's interfaces and `doubles` into `classes` beside them.
fn compile_generated_calls(
    jdk: &tools::Jdk,
    staged: &std::path::Path,
    doubles: &[std::path::PathBuf],
) -> std::process::Command {
    let host = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hybrid/app/src/main/java/exact/android");
    let (kotlinc, stdlib) = tools::kotlin(jdk);
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(std::env::join_paths([&tools::android_jar(36, true), &stdlib]).unwrap())
        .arg("-d")
        .arg(staged.with_file_name("classes"))
        .arg(staged)
        .arg(host.join("nativeviews/ExactNativeApi.kt"))
        .arg(host.join("localcalls/ExactLocalCalls.kt"))
        .args(doubles);
    compile
}
