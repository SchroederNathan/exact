use super::run;
use std::path::Path;

#[test]
fn clipboard_reads_answer_on_supported_hosts() {
    let entry = include_str!("../../../modules/packages/clipboard/tests/paste/app.contract");
    let manifest = include_str!("../../../modules/packages/clipboard/tests/paste/app.json");
    let tests = include_bytes!("../../../modules/packages/clipboard/tests/paste/app.test.contract");
    let files = [
        ("app.json", manifest.as_bytes()),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    for op in [
        "exact check ios",
        "exact check macos",
        "exact check android",
        "exact check linux",
        "exact check web",
        "exact test",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    let renamed = entry
        .replace("use readText,", "use readText as clip,")
        .replace("= readText()", "= clip()");
    for entry in [entry, &renamed] {
        let (out, _) = run(
            "exact check windows",
            &[files[0], ("app.contract", entry.as_bytes())],
        );
        let [refusal] = &out.findings[..] else {
            panic!("{:?}", out.findings)
        };
        let text = format!("{refusal:?}");
        for part in [
            "contract-module-target-unsupported",
            "`readText` from `@exact/clipboard`",
            "iOS, macOS, Android, Linux and the web",
            "paste into",
        ] {
            assert!(text.contains(part), "{text}");
        }
    }
    // A saved plan is refused with the sentence of its source, whatever host it was built for.
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/clipboard/tests/paste/app.contract");
    for built in ["android", "web"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&app, built).unwrap()
        else {
            panic!()
        };
        let errors = contract::check_plan_target(&plan, "windows", None, &app).unwrap_err();
        let [error] = &errors[..] else {
            panic!("{errors:?}")
        };
        let refusal = "`readText` from `@exact/clipboard` is not available on `windows`";
        assert!(error.message.contains(refusal), "{}", error.message);
        for host in ["ios", "macos", "android", "linux"] {
            assert!(contract::check_plan_target(&plan, host, None, &app).is_ok());
        }
    }
    let ungranted = manifest.replace(r#""clipboard.read", "#, "");
    // A host that refuses the call must not ask for its grant.
    let ungranted = [("app.json", ungranted.as_bytes()), files[1]];
    let (out, _) = run("exact check windows", &ungranted);
    let findings = format!("{:?}", out.findings);
    assert_eq!(out.findings.len(), 1, "{findings}");
    assert!(!findings.contains("manifest-grant-missing"), "{findings}");
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (out, _) = run(&format!("exact check {host}"), &ungranted);
        let refusal = format!("{:?}", out.findings);
        assert!(refusal.contains("clipboard.read"), "{host}: {refusal}");
    }
}

#[test]
fn rich_clipboard_calls_answer_on_supported_hosts() {
    let entry = include_str!("../../../modules/packages/clipboard/tests/copy/app.contract");
    let manifest = include_str!("../../../modules/packages/clipboard/tests/copy/app.json");
    let tests = include_bytes!("../../../modules/packages/clipboard/tests/copy/app.test.contract");
    let files = [
        ("app.json", manifest.as_bytes()),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    for op in ["exact check linux", "exact test"] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    let writes = r#"use writeHtml, writeUrl from "@exact/clipboard"
component App:
  mutation copied as shape string
  action copy:
    send copied = writeHtml(html="<b>Tea</b>", text="*Tea*")
    writeUrl(url="https://example.org", title="Tea")
  view:
    button "Copy" press=copy
"#;
    let ungranted =
        r#"{"app":{"id":"dev.exact.copy","name":"Copy"},"packages":["@exact/clipboard"]}"#;
    for host in ["linux", "web"] {
        let check = |manifest: &str| {
            let files = [
                ("app.json", manifest.as_bytes()),
                ("app.contract", writes.as_bytes()),
            ];
            run(&format!("exact check {host}"), &files).0
        };
        let out = check(manifest);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let findings = format!("{:?}", check(ungranted).findings);
        assert!(findings.contains("clipboard.write"), "{host}: {findings}");
    }
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/clipboard/tests/copy/app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app, "linux").unwrap()
    else {
        panic!()
    };
    for (host, refused, instead) in [
        ("ios", 3, "`readText`"),
        ("macos", 3, "`readText`"),
        ("android", 2, "`readText`"),
        ("windows", 3, "`copyText`"),
        ("web", 1, "asking to read it"),
    ] {
        let check = format!("exact check {host}");
        let (out, _) = run(&check, &files[..2]);
        let findings: Vec<_> = out.findings.iter().map(|f| f.message.clone()).collect();
        let errors = contract::check_plan_target(&plan, host, None, &app).unwrap_err();
        let saved: Vec<_> = errors.iter().map(|e| e.message.clone()).collect();
        for reports in [findings, saved] {
            let text = reports.join("\n");
            let calls = ["clipboardKinds", "writeHtml", "writeUrl"];
            let named = calls.iter().filter(|call| {
                let refusal =
                    format!("`{call}` from `@exact/clipboard` is not available on `{host}`");
                text.matches(&refusal).count() == 1
            });
            let total = text
                .matches("from `@exact/clipboard` is not available")
                .count();
            assert_eq!((named.count(), total), (refused, refused), "{host}: {text}");
            assert!(text.contains(instead), "{host}: {text}");
        }
        // A host that refuses the calls must not ask for their grant.
        if refused == 3 {
            let files = [
                ("app.json", ungranted.as_bytes()),
                ("app.contract", writes.as_bytes()),
            ];
            let (out, _) = run(&check, &files);
            let text = format!("{:?}", out.findings);
            assert_eq!(out.findings.len(), 2, "{host}: {text}");
            assert!(!text.contains("manifest-grant-missing"), "{host}: {text}");
        }
    }
}

#[test]
fn a_menu_can_ask_for_an_address_on_ios_and_macos() {
    let entry = include_str!("../../../modules/packages/clipboard/tests/article/app.contract");
    let manifest = include_str!("../../../modules/packages/clipboard/tests/article/app.json");
    let tests =
        include_bytes!("../../../modules/packages/clipboard/tests/article/app.test.contract");
    let files = [
        ("app.json", manifest.as_bytes()),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    // The answer needs no press, so TypeScript can ask too.
    let script = r#"import { hasProbableWebURL } from "@exact/clipboard";
export async function linked(): Promise<boolean> {
  return await hasProbableWebURL();
}
"#;
    let page = r#"component App:
  mutation link as shape bool
  action menu:
    send link = linked()
  view:
    column:
      button "Import" press=menu
      if link ?? false:
        text "Paste Article"
"#;
    let typescript = [
        ("app.json", manifest.as_bytes()),
        ("app.contract", page.as_bytes()),
        ("app.ts", script.as_bytes()),
    ];
    for files in [&files, &typescript] {
        for op in ["exact check ios", "exact check macos"] {
            let (out, _) = run(op, files);
            assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
        }
        for (host, instead) in [
            ("android", "call `readText`"),
            ("linux", "`clipboardKinds`"),
            ("web", "asking to read it"),
            ("windows", "paste into"),
        ] {
            let (out, _) = run(&format!("exact check {host}"), files);
            let report = format!("{:?}", out.findings);
            let refusal =
                format!("`hasProbableWebURL` from `@exact/clipboard` is not available on `{host}`");
            for part in [&refusal, "It works on iOS and macOS.", instead] {
                assert!(report.contains(part), "{host}: {report}");
            }
        }
    }
    let (out, _) = run("exact test", &files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let ungranted = manifest.replace(r#""clipboard.read""#, "");
    for host in ["ios", "macos"] {
        let files = [("app.json", ungranted.as_bytes()), files[1]];
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert!(format!("{:?}", out.findings).contains("clipboard.read"));
    }
}
