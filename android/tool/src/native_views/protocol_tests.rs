//! Custom protocols and window links in a staged and a packaged app.

use super::*;

#[test]
fn seeded_protocol_handlers_stage_only_custom_routes_without_module_code() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("app");
    fs::create_dir(&root).unwrap();
    let plan = contract::compile(
        r#"routes nav:
  home "/":
    order "/item"
    payment "/return"

component App:
  derive link = searchParam(top(nav), "url")
  view:
    text link
"#,
    )
    .unwrap();
    let out = tmp.path().join("staged");
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.orders","name":"Orders"}}"#,
    )
    .unwrap();
    assert_eq!(stage_android_native_views(&plan, &root, &out).unwrap(), 0);
    assert!(!out.exists());
    fs::write(
        root.join("app.json"),
        r#"{
        "app":{"id":"dev.exact.orders","name":"Orders"},
        "protocol_handlers":[
            {"protocol":"shop","url":"/item?url=%s"},
            {"protocol":"shop+return","url":"/return?url=%s"},
            {"protocol":"archive","url":"/archived?url=%s","distribution_only":true}
        ]
    }"#,
    )
    .unwrap();
    assert_eq!(stage_android_native_views(&plan, &root, &out).unwrap(), 0);
    let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    for marker in [
        "android.intent.action.VIEW",
        "android.intent.category.DEFAULT",
        "android.intent.category.BROWSABLE",
        "android:scheme=",
    ] {
        assert_eq!(xml.matches(marker).count(), 2, "{xml}");
    }
    for s in ["shop", "shop+return"] {
        assert!(xml.contains(&format!("android:scheme=\"{s}\"")));
    }
    // Android delivers a link to onNewIntent when this activity tops its task.
    assert!(xml.contains(r#"android:launchMode="singleTop""#), "{xml}");
    assert!(!xml.contains("ExactDocumentActivity"));
    assert!(!xml.contains("archive"));
    let kt = fs::read_to_string(out.join("ExactProtocol.kt")).unwrap();
    assert!(
        kt.contains(r#""shop" -> "/item?url=%s""#)
            && kt.contains(r#""shop+return" -> "/return?url=%s""#),
        "{kt}"
    );
    assert!(!kt.contains("archived"));
    assert_eq!(fs::read_dir(out).unwrap().count(), 2);
}

fn protocol_windows() -> (tempfile::TempDir, exact_plan::Plan, Vec<u8>) {
    compile_app(
        r#"{"app":{"id":"dev.exact.orders","name":"Orders"},"orientation":"portrait","protocol_handlers":[{"protocol":"shop","url":"/item?url=%s"}]}"#,
        r#"routes nav:
  home "/":
    order "/item"
component App:
  derive link = searchParam(top(nav), "url")
  action newWindow:
    openWindow(path("home"), reuse=false)
  view:
    button press=newWindow:
      text link
"#,
    )
}

const PROTOCOL_LAUNCHER: &str = r#"          E: activity (line=15)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="exact.android.ExactActivity" (Raw: "exact.android.ExactActivity")
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=true
            A: http://schemas.android.com/apk/res/android:launchMode(0x0101001d)=1
              E: intent-filter (line=25)
                  E: action (line=26)
                    A: http://schemas.android.com/apk/res/android:name(0x01010003)="android.intent.action.VIEW" (Raw: "android.intent.action.VIEW")
                  E: category (line=27)
                    A: http://schemas.android.com/apk/res/android:name(0x01010003)="android.intent.category.DEFAULT" (Raw: "android.intent.category.DEFAULT")
                  E: category (line=28)
                    A: http://schemas.android.com/apk/res/android:name(0x01010003)="android.intent.category.BROWSABLE" (Raw: "android.intent.category.BROWSABLE")
                  E: data (line=29)
                    A: http://schemas.android.com/apk/res/android:scheme(0x01010027)="shop" (Raw: "shop")
"#;

const PROTOCOL_EXPORTS: &str = "Java_exact_android_Native_appCreate T 00001000 00000010\n\
                   Java_exact_android_Native_createInApp T 00001100 00000010\n\
                   Java_exact_android_Native_open T 00001200 00000010\n";

fn protocol_apk(plan: &[u8], document: bool) -> Vec<u8> {
    let classes = [
        "Lexact/android/ExactActivity;",
        "Lexact/android/ExactDocumentActivity;",
    ];
    let dex = multi_class_dex(if document { &classes } else { &classes[..1] });
    build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", plan, 0),
            ("lib/arm64-v8a/libexact_android.so", &elf(PAGE), 0),
        ],
        true,
    )
}

fn verify_protocol(
    tmp: &tempfile::TempDir,
    apk: &[u8],
    fragment: &str,
    exports: &str,
) -> crate::Result<()> {
    let expected = HybridExpectation {
        manifest: None,
        package: "dev.exact.orders".into(),
        world: None,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let mut tools = MockTools::plain(&expected.package, false).with_android_exports(exports);
    tools.tree.push_str(fragment);
    verify_hybrid_with(
        apk,
        &HybridVerifyOptions {
            app_dir: Some(tmp.path().join("app")),
            ..Default::default()
        },
        &expected,
        &tools,
    )
    .map(drop)
}

#[test]
fn seeded_android_window_links_open_before_root_navigation() {
    for (target, opens) in [
        (r#"target="_blank""#, true),
        (r#"window="new""#, true),
        (r#"window="reuse""#, true),
        (r#"window="auto""#, true),
        (r#"target="_self""#, false),
        (r#"target="editor""#, false),
    ] {
        let (tmp, plan, _) = compile_app(
            r#"{"app":{"id":"dev.exact.orders","name":"Orders"},"protocol_handlers":[{"protocol":"shop","url":"/item?url=%s"}]}"#,
            &format!(
                r#"routes nav:
  home "/":
    order "/item"
component App:
  derive link = searchParam(top(nav), "url")
  action follow(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=`${{top(nav).id}}` navigate=follow:
      link "Order" href="/item" {target}
      text link
"#
            ),
        );
        let out = tmp.path().join("staged");
        stage_android_native_views(&plan, &tmp.path().join("app"), &out).unwrap();
        assert_eq!(out.join("document-activity").exists(), opens, "{target}");
    }
}

#[test]
fn seeded_protocol_windows_keep_a_private_standard_document_activity() {
    let (tmp, plan, _) = protocol_windows();
    let out = tmp.path().join("staged");
    stage_android_native_views(&plan, &tmp.path().join("app"), &out).unwrap();
    let xml = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    let manifest = roxmltree::Document::parse(&xml).unwrap();
    let ns = "http://schemas.android.com/apk/res/android";
    let mut activities = manifest
        .descendants()
        .filter(|n| n.has_tag_name("activity"));
    let primary = activities.next().unwrap();
    let document = activities
        .next()
        .expect("singleTop would reuse the primary window");
    assert!(activities.next().is_none());
    assert_eq!(primary.attribute((ns, "launchMode")), Some("singleTop"));
    assert_eq!(
        document.attribute((ns, "name")),
        Some("exact.android.ExactDocumentActivity")
    );
    assert_eq!(document.attribute((ns, "exported")), Some("false"));
    assert_eq!(document.attribute((ns, "launchMode")), None);
    assert_eq!(
        document.attribute((ns, "screenOrientation")),
        Some("sensorPortrait")
    );
    assert!(!document.children().any(|n| n.is_element()));
    assert!(out.join("document-activity").is_file());
}

#[test]
fn seeded_packaged_protocol_routes_match_the_exported_activity() {
    let (tmp, _, plan) = compile_app(
        r#"{"app":{"id":"dev.exact.orders","name":"Orders"},"protocol_handlers":[{"protocol":"shop","url":"/open?url=%s"}]}"#,
        "routes nav:\n  home \"/\":\n    order \"/open\"\ncomponent App:\n  derive link = searchParam(top(nav), \"url\")\n  view:\n    text link\n",
    );
    let apk = protocol_apk(&plan, false);
    let check = |fragment: &str, exports: &str| verify_protocol(&tmp, &apk, fragment, exports);
    let fragment = PROTOCOL_LAUNCHER;
    let exports = PROTOCOL_EXPORTS;
    let leaked = verify_protocol(&tmp, &protocol_apk(&plan, true), fragment, exports).unwrap_err();
    assert!(leaked.contains("document activity in DEX"), "{leaked}");
    for required in ["appCreate", "createInApp", "open"] {
        let err = check(fragment, &exports.replace(required, "missing")).unwrap_err();
        assert!(err.contains(required), "{err}");
    }
    let verify = |fragment: &str| check(fragment, exports);
    verify(fragment).unwrap();
    for component in ["provider", "activity-alias", "receiver", "service"] {
        let extra = format!("{fragment}          E: {component} (line=31)\n");
        assert!(verify(&extra).is_err(), "{component}");
    }
    let private = r#"          E: activity (line=30)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="example.Proxy"
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=false
"#;
    verify(&format!("{fragment}{private}")).unwrap();
    let filters = &fragment[fragment.find("              E: intent-filter").unwrap()..];
    for bad in [
        String::new(),
        fragment.replace("shop", "other"),
        fragment.replace("action.VIEW", "action.SEND"),
        fragment.replace("category.BROWSABLE", "category.HOME"),
        fragment.replace("ExactActivity", "OtherActivity"),
        fragment.replace("=true", "=false"),
        fragment.replace("launchMode(0x0101001d)=1", "launchMode(0x0101001d)=2"),
        fragment.replace("launchMode", "unrelated"),
        fragment.trim_end().rsplit_once('\n').unwrap().0.to_owned(),
        format!("{fragment}{filters}"),
        format!("{fragment}{}", private.replace("=false", "=true")),
        format!("{fragment}{private}{filters}"),
        format!("{fragment}{}", filters.replace("shop", "other")),
    ] {
        let err = verify(&bad).unwrap_err();
        assert!(err.contains("protocol"), "{err}");
    }
    let manifest = tmp.path().join("app/app.json");
    let json = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, json.replace("?url=", "?missing=")).unwrap();
    let error = verify(fragment).unwrap_err();
    assert!(error.contains("/open?missing=%s"), "{error}");

    std::fs::write(
        manifest,
        r#"{"app":{"id":"dev.exact.orders","name":"Orders"}}"#,
    )
    .unwrap();
    let launcher = fragment.strip_suffix(filters).unwrap();
    verify(&format!("{launcher}{private}")).unwrap();
    for altered in [
        private.replace("=false", "=true"),
        private.lines().take(2).collect::<Vec<_>>().join("\n"),
    ] {
        let error = verify(&format!("{launcher}{altered}")).unwrap_err();
        assert!(error.contains("exported"), "{error}");
    }
}

#[test]
fn seeded_packaged_protocol_windows_require_matching_manifest_and_dex() {
    let (tmp, _, plan) = protocol_windows();
    let apk = protocol_apk(&plan, true);
    let settings = r#"            A: http://schemas.android.com/apk/res/android:screenOrientation(0x0101001e)=7
            A: http://schemas.android.com/apk/res/android:configChanges(0x0101001f)=0x40000fa4
            A: http://schemas.android.com/apk/res/android:windowSoftInputMode(0x0101022b)=0x00000012
            A: http://schemas.android.com/apk/res/android:resizeableActivity(0x010104f6)=true
"#;
    let (attrs, filters) = PROTOCOL_LAUNCHER.split_at(
        PROTOCOL_LAUNCHER
            .find("              E: intent-filter")
            .unwrap(),
    );
    let launcher = format!("{attrs}{settings}{filters}");
    let document = format!(
        r#"          E: activity (line=32)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="exact.android.ExactDocumentActivity" (Raw: "exact.android.ExactDocumentActivity")
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=false
{settings}"#
    );
    let tree = format!("{launcher}{document}");
    let verify = |tree: &str| verify_protocol(&tmp, &apk, tree, PROTOCOL_EXPORTS);
    verify(&tree).unwrap();
    let missing =
        verify_protocol(&tmp, &protocol_apk(&plan, false), &tree, PROTOCOL_EXPORTS).unwrap_err();
    assert!(missing.contains("document activity in DEX"), "{missing}");
    let moved = verify(&format!("{attrs}{settings}{document}{filters}")).unwrap_err();
    assert!(moved.contains("intent filter"), "{moved}");
    let mode = "            A: http://schemas.android.com/apk/res/android:launchMode(0x0101001d)=";
    for bad in [
        String::new(),
        document.replace("ExactDocumentActivity", "OtherActivity"),
        document.replace("=false", "=true"),
        format!("{document}{mode}1\n"),
        format!("{document}{document}"),
    ] {
        let err = verify(&format!("{launcher}{bad}")).unwrap_err();
        assert!(err.contains("protocol"), "{err}");
    }
    for setting in settings.lines() {
        let bad = document.replace(&format!("{setting}\n"), "");
        let err = verify(&format!("{launcher}{bad}")).expect_err(setting);
        assert!(err.contains("protocol"), "{err}");
    }
    verify(&format!("{tree}{mode}0\n")).unwrap();
    verify(&format!("{document}{launcher}")).unwrap();
}

#[test]
fn seeded_protocol_destination_must_open_before_staging() {
    let manifest = r#"{"app":{"id":"dev.exact.orders","name":"Orders"},"protocol_handlers":[{"protocol":"shop","url":"/item?url=%s"}]}"#;
    for routes in [
        "",
        "routes nav:\n  home \"/\":\n    order \"/missing\"\n",
        "routes nav:\n  home \"/\":\n    order \"/item\"\n",
    ] {
        let source = format!("{routes}component App:\n  view:\n    text \"Orders\"\n");
        let (tmp, plan, _) = compile_app(manifest, &source);
        let out = tmp.path().join("staged");
        let error = stage_android_native_views(&plan, &tmp.path().join("app"), &out).unwrap_err();
        assert!(
            error.contains("shop") && error.contains("/item?url=%s"),
            "{error}"
        );
        assert!(!out.exists());
    }
}
