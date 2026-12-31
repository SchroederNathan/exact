use super::{run, Files};

fn configured(result: &serde_json::Value, name: &str) -> bool {
    result["rustflags"]
        .as_array()
        .unwrap()
        .chunks_exact(2)
        .any(|pair| pair[0] == "--cfg" && pair[1] == name)
}

#[test]
fn swift_selects_embedded_presenters_for_the_target_and_sdk() {
    let ios = br#"type V = { prefersReducedResourceUsage: bool }
component App:
  resource v = exactViewport() as shape V
  view:
    text `${v.prefersReducedResourceUsage}`
"#;
    let (automatic, _dir) = run("exact swift ios --out host", &[("app.contract", ios)]);
    assert_eq!(automatic.exit_code, 0, "{:?}", automatic.findings);
    assert!(!configured(&automatic.result, "exact_key_routes"));
    let sources: Vec<std::path::PathBuf> =
        serde_json::from_value(automatic.result["sources"].clone()).unwrap();
    assert!(sources.iter().any(|path| path.ends_with("FoldHost.swift")));
    for file in [
        "FoldContinuous.swift",
        "FoldHinge.swift",
        "ResourceUsage.swift",
    ] {
        assert!(!sources.iter().any(|path| path.ends_with(file)), "{file}");
    }
    for (version, hinge, usage) in [
        ("26.0", false, false),
        ("27.0", false, true),
        ("27.1", true, true),
    ] {
        let settings = format!(r#"{{"Version":"{version}"}}"#);
        let files: Files = &[
            ("app.contract", ios),
            ("SDK/SDKSettings.json", settings.as_bytes()),
        ];
        let (mobile, _dir) = run("exact swift ios --sdk SDK --out host", files);
        assert_eq!(mobile.exit_code, 0, "{:?}", mobile.findings);
        let sources: Vec<std::path::PathBuf> =
            serde_json::from_value(mobile.result["sources"].clone()).unwrap();
        let has = |file: &str| sources.iter().any(|path| path.ends_with(file));
        assert_eq!(has("ResourceUsage.swift"), usage, "{version}");
        assert_eq!(has("FoldHinge.swift"), hinge, "{version}");
        assert_eq!(has("FoldContinuous.swift"), !hinge, "{version}");
    }

    let mac: Files = &[
        ("app.contract", b"component App:\n  state title = \"\"\n  action note(key: string):\n    title = key\n  view:\n    column role=\"grid\" aria-rowcount=4:\n      input keydown=note aria-label=\"Title\"\n      text title\n"),
        ("app.json", br#"{"app":{"id":"dev.example.host","name":"Host"},"host":{"macos":{"workerEngine":false}}}"#),
    ];
    let (refused, dir) = run("exact swift macos --out host", &mac[..1]);
    assert!(refused
        .findings
        .iter()
        .any(|d| d.message.contains("workerEngine")));
    assert!(!dir.0.join("host").exists());
    let (desktop, dir) = run("exact swift macos --out host", mac);
    assert_eq!(desktop.exit_code, 0, "{:?}", desktop.findings);
    let (mobile, _) = run("exact swift ios --out host", mac);
    assert_eq!(mobile.exit_code, 0, "{:?}", mobile.findings);
    assert!(configured(&mobile.result, "exact_key_routes"));
    for (result, appkit) in [(&desktop.result, true), (&mobile.result, false)] {
        let has = |name| configured(result, name);
        assert!(!has("exact_core_product"));
        assert!(!has("exact_core_no_std"));
        assert!(has("exact_scene_admission"));
        assert_eq!(has("exact_access_sets"), appkit);
        assert_eq!(has("exact_host_appkit"), appkit);
    }
    let links = dir.0.join("host/Links.swift");
    assert!(links.is_file());
    assert!(desktop.result["sources"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!(links)));
    assert!(desktop.result["defines"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d == "CAPTURED_SHOWN"));
}

#[test]
fn swift_checks_the_sdk_and_destination_before_writing() {
    let files: Files = &[
        (
            "app.contract",
            b"component App:\n  view:\n    text \"Hi\"\n",
        ),
        ("host/Links.swift", b"existing"),
    ];
    let (wrong_host, dir) = run("exact swift macos --sdk SDK --out new", files);
    assert!(wrong_host
        .findings
        .iter()
        .any(|d| d.message.contains("Omit --sdk")));
    assert!(!dir.0.join("new").exists());
    let (bad_sdk, dir) = run("exact swift ios --sdk missing --out new", files);
    assert!(bad_sdk
        .findings
        .iter()
        .any(|d| d.message.contains("SDKSettings.json")));
    assert!(!dir.0.join("new").exists());
    let (occupied, dir) = run("exact swift ios --out host", files);
    assert!(occupied
        .findings
        .iter()
        .any(|d| d.message.contains("already exists")));
    assert_eq!(
        std::fs::read(dir.0.join("host/Links.swift")).unwrap(),
        b"existing"
    );
}

#[test]
fn swift_refuses_unsupported_ios_products_without_leaving_output() {
    let plain = "component App:\n  view:\n    text \"Hi\"\n";
    for (source, extra, reason) in [
        (
            r#"component App:
  action copy:
    copyText("hello")
  view:
    button "Copy" press=copy
"#,
            Some((
                "app.json",
                r#"{"app":{"id":"com.example.test","name":"Test"},"grants":["clipboard.write"]}"#,
            )),
            "Embedded Swift cannot link copyText or copyImage",
        ),
        (
            "component App:\n  view:\n    text \"Label\" overflow-wrap=\"normal\"\n",
            None,
            "overflow_wrap",
        ),
        (plain, Some(("delivery.json", "{}")), "delivery.json"),
        (
            plain,
            Some((
                "app.json",
                r#"{"app":{"id":"com.example.test","name":"Test"},"renderer":"uniform"}"#,
            )),
            "uniform",
        ),
        (
            "component App:\n  view:\n    text \"Hello\" text-wrap=\"balance\"\n",
            None,
            "Tier-2",
        ),
        (
            "component App:\n  view:\n    iframe \"/missing.html\" sandbox=\"\"\n",
            None,
            "missing.html",
        ),
    ] {
        let mut files = vec![("app.contract", source.as_bytes())];
        if let Some((name, contents)) = extra {
            files.push((name, contents.as_bytes()));
        }
        let (response, dir) = run("exact swift ios --out host", &files);
        assert!(
            response.findings.iter().any(|d| d.message.contains(reason)),
            "{reason}: {:?}",
            response.findings
        );
        assert!(!dir.0.join("host").exists(), "{reason}");
    }
}

#[test]
fn swift_reports_bundle_resources_separately() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let files: Files = &[
        ("app.contract", br#"component App:
  view:
    column:
      iframe "/chapter.html" sandbox=""
      link href="/" draggable=true dataTransfer=DataTransfer(files=["app:/data/mail/a.pdf"], names=["Report.pdf"]):
        text "Report"
"#),
        ("chapter.html", b"<p>Hello</p>"),
        ("app.ts", br#"export const grants = `fs.read app:/data/mail`;"#),
        ("app.json", br#"{"app":{"id":"dev.example.host","name":"Host"},"host":{"macos":{"workerEngine":false}}}"#),
    ];
    for command in ["exact swift ios --out host", "exact swift macos --out host"] {
        let (response, dir) = run(command, files);
        assert_eq!(response.exit_code, 0, "{:?}", response.findings);
        let resources = response.result["resources"].as_object().unwrap();
        let (path, html) = resources
            .iter()
            .find(|(path, _)| path.starts_with("WebViews/"))
            .unwrap();
        assert!(path.ends_with(".html"));
        assert!(
            String::from_utf8(STANDARD.decode(html.as_str().unwrap()).unwrap())
                .unwrap()
                .contains("Hello")
        );
        assert_eq!(
            resources["ExactDragReads.json"],
            STANDARD.encode(r#"["app:/data/mail"]"#)
        );
        assert!(!dir.0.join("host/WebViews").exists());
        assert!(!dir.0.join("host/ExactDragReads.json").exists());
    }
}

#[test]
fn swift_embeds_a_live_svg_in_a_scroll_view_on_both_hosts() {
    let files: Files = &[
        ("app.contract", br#"type Caption = { label: string }

component App:
  resource caption = station() as shape Caption
  view:
    column height=40 overflow-y="auto":
      svg width=24 height=80 viewBox="0 0 24 24" aria-label=caption.label:
        path d="M12 5v14M5 12h14"
"#),
        ("app.json", br#"{"app":{"id":"dev.example.host","name":"Host"},"host":{"macos":{"workerEngine":false}}}"#),
    ];
    for target in ["ios", "macos"] {
        let (response, dir) = run(&format!("exact swift {target} --out host"), files);
        assert_eq!(response.exit_code, 0, "{:?}", response.findings);
        if target == "macos" {
            let links = std::fs::read_to_string(dir.0.join("host/Links.swift")).unwrap();
            assert!(links.contains("macosHasScroll: Bool = true"));
        } else {
            let sources = response.result["sources"].as_array().unwrap();
            for name in [
                "/vectors/Host.swift",
                "/vectors/swift/VectorRecord.swift",
                "/vectors/swift/VectorView.swift",
            ] {
                assert_eq!(
                    sources
                        .iter()
                        .filter(|source| source.as_str().unwrap().ends_with(name))
                        .count(),
                    1
                );
            }
        }
        assert!(!response.result["resources"]["vectors.bin"]
            .as_str()
            .unwrap()
            .is_empty());
        assert!(!dir.0.join("host/vectors.bin").exists());
    }
}

#[test]
fn swift_checks_supplied_code_before_publishing_either_host() {
    let contract = br#"type Caption = { label: string }
component App:
  resource caption = station() as shape Caption
  view:
    text caption.label
"#;
    let manifest = br#"{"app":{"id":"dev.example.host","name":"Host"},"host":{"macos":{"workerEngine":false}}}"#;
    let bytecode = |name: &str| {
        let source = format!("export function {name}() {{ return {{ label: 'Here' }} }}");
        exact_js_ibex_compile::compile_module("app.bundle.mjs", &source)
            .unwrap()
            .bytes
    };
    let valid = bytecode("station");
    let wrong = bytecode("other");
    for target in ["ios", "macos"] {
        let select = |name, contents: &[u8]| {
            let files: Files = &[
                ("app.contract", contract),
                ("app.json", manifest),
                (name, contents),
            ];
            run(&format!("exact swift {target} --out host"), files)
        };
        let (accepted, _) = select("app.ibc", &valid);
        assert_eq!(accepted.exit_code, 0, "{target}: {:?}", accepted.findings);
        let invalid: Files = &[
            ("app.ibc", b"invalid bytecode"),
            ("app.ibc", &wrong),
            ("app.swift", b"import Foundation"),
            ("app.ts", b"export function station() {"),
        ];
        for &(name, contents) in invalid {
            let (response, dir) = select(name, contents);
            assert!(
                response.findings.iter().any(|d| d.message.contains(name)
                    || name == "app.ts" && d.message.contains("EXACT_TS_TOOLS_DIR")),
                "{target} {name}: {:?}",
                response.findings
            );
            assert!(!dir.0.join("host").exists(), "{target} {name}");
        }
    }
}
