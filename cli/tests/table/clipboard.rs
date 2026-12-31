use super::{finding, run};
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
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    }
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/clipboard/tests/paste/app.contract");
    for built in ["android", "web"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&app, built).unwrap()
        else {
            panic!()
        };
        for host in ["ios", "macos", "android", "linux", "windows"] {
            assert!(contract::check_plan_target(&plan, host, None, &app).is_ok());
        }
    }
    let ungranted = manifest.replace(r#""clipboard.read", "#, "");
    let ungranted = [("app.json", ungranted.as_bytes()), files[1]];
    for host in ["ios", "macos", "android", "linux", "web", "windows"] {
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
    for op in [
        "exact check ios",
        "exact check macos",
        "exact check linux",
        "exact check android",
        "exact test",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    let plain = entry
        .replace(", sensitive=true", "")
        .replace(", sensitive=false", "")
        .replace(", localOnly=true", "");
    refuses("exact check windows", manifest.as_bytes(), &plain, &[]);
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
    for host in ["ios", "macos", "android", "linux", "web", "windows"] {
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
    let (out, _) = run("exact check web", &files[..2]);
    let errors = contract::check_plan_target(&plan, "web", None, &app).unwrap_err();
    for text in [
        out.findings
            .iter()
            .map(|f| f.message.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        errors
            .iter()
            .map(|e| e.message.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    ] {
        assert_eq!(
            text.matches("from `@exact/clipboard` is not available")
                .count(),
            1,
            "{text}"
        );
        assert!(
            text.contains("`clipboardKinds` from `@exact/clipboard`"),
            "{text}"
        );
        assert!(text.contains("asking to read it"), "{text}");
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
            ("android", "`clipboardKinds`"),
            ("linux", "`clipboardKinds`"),
            ("web", "asking to read it"),
            ("windows", "`clipboardKinds`"),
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

#[test]
fn app_ts_copies_png_bytes_with_the_grant() {
    let entry = include_bytes!("../../../modules/packages/clipboard/tests/picture/app.contract");
    let manifest = include_str!("../../../modules/packages/clipboard/tests/picture/app.json");
    let script = include_bytes!("../../../modules/packages/clipboard/tests/picture/app.ts");
    let check = |host: &str, manifest: &str| {
        let files = [
            ("app.json", manifest.as_bytes()),
            ("app.contract", &entry[..]),
            ("app.ts", &script[..]),
        ];
        let (out, _) = run(&format!("exact check {host}"), &files);
        (out.exit_code, format!("{:?}", out.findings))
    };
    let ungranted = manifest.replace(r#""clipboard.write""#, "");
    for host in ["android", "ios", "linux", "macos", "web"] {
        let (code, report) = check(host, manifest);
        assert_eq!(code, 0, "{host}: {report}");
        let (code, report) = check(host, &ungranted);
        assert_ne!(code, 0, "{host}");
        assert!(report.contains("clipboard.write"), "{host}: {report}");
    }
    let (code, report) = check("windows", manifest);
    assert_ne!(code, 0);
    assert!(report.contains("@exact/clipboard"), "{report}");
}

const COPY: &str = include_str!("../../../modules/packages/clipboard/tests/sensitive/app.contract");
const COPY_CONFIG: &[u8] =
    include_bytes!("../../../modules/packages/clipboard/tests/sensitive/app.json");

/// Runs a command on the app that copies HTML and a secret. Each finding must hold every part.
fn copies(op: &str, entry: &str, found: &[&[&str]]) {
    refuses(op, COPY_CONFIG, entry, found);
}

pub(super) fn refuses(op: &str, config: &[u8], entry: &str, found: &[&[&str]]) {
    let files = [("app.json", config), ("app.contract", entry.as_bytes())];
    let (out, _) = run(op, &files);
    assert_eq!(out.findings.len(), found.len(), "{op}: {:?}", out.findings);
    for (finding, parts) in out.findings.iter().zip(found) {
        let text = format!("{finding:?}");
        assert!(
            text.contains("contract-module-target-unsupported"),
            "{text}"
        );
        for part in *parts {
            assert!(text.contains(part), "{op}: {part} is not in {text}");
        }
    }
}

#[test]
fn each_host_refuses_the_clipboard_writes_that_it_lacks() {
    for host in ["android", "ios", "macos", "linux", "web"] {
        copies(&format!("exact check {host}"), COPY, &[]);
    }
    copies(
        "exact check windows",
        COPY,
        &[&["Remove `sensitive` from `writeText`"]],
    );

    let text = r#"use writeText as put from "@exact/clipboard"
component App:
  state hide = true
  action copy:
    put(text="314159"OPTION)
  view:
    button "Copy" press=copy
"#;
    copies("exact check windows", &text.replace("OPTION", ""), &[]);
    for option in ["localOnly", "sensitive", "expiresIn"] {
        let value = if option == "expiresIn" {
            "60000"
        } else {
            "true"
        };
        let call = text.replace("OPTION", &format!(", {option}={value}"));
        copies(
            "exact check windows",
            &call,
            &[&[&format!("Remove `{option}` from `writeText`")]],
        );
    }
    copies(
        "exact check windows",
        &text.replace(
            "OPTION",
            ", sensitive=true, localOnly=true, expiresIn=60000",
        ),
        &[&["`sensitive`", "`localOnly`", "`expiresIn`", "`writeText`"]],
    );
    let secret = text.replace("OPTION", ", sensitive=hide");
    for host in ["android", "ios", "macos", "linux", "web"] {
        copies(&format!("exact check {host}"), &secret, &[]);
        let invalid = secret.replace("sensitive=hide", "sensitive=123");
        let files = [
            ("app.json", COPY_CONFIG),
            ("app.contract", invalid.as_bytes()),
        ];
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert_ne!(out.exit_code, 0, "{host} accepted a number for sensitive");
    }
    let marked = r#"    if page.platform == "android":
      put(text="314159", sensitive=true)
    else:
      put(text="314159")"#;
    let arms = text
        .replace(r#"    put(text="314159"OPTION)"#, marked)
        .replace("component App:", "type Page = { platform: string }\ncomponent App:\n  resource page = exactPage() as shape Page");
    for host in ["android", "ios", "macos"] {
        copies(&format!("exact check {host}"), &arms, &[]);
    }
    let expiring = text.replace("OPTION", ", expiresIn=60000");
    let expiry = "Remove `expiresIn` from `writeText`";
    for (host, why) in [
        (
            "android",
            "clears the clipboard by itself after about an hour",
        ),
        ("macos", "has no expiry"),
        ("linux", "has no expiry"),
        ("web", "has no expiry"),
    ] {
        copies(&format!("exact check {host}"), &expiring, &[&[expiry, why]]);
    }
    copies("exact check ios", &expiring, &[]);
    let local = text.replace("OPTION", ", localOnly=hide");
    for host in ["android", "ios", "macos", "linux", "web"] {
        copies(&format!("exact check {host}"), &local, &[]);
    }
    let markup = COPY.replace(r#", text="Total 42")"#, ", expiresIn=60000)");
    copies(
        "exact check android",
        &markup,
        &[&["Remove `expiresIn` from `writeHtml`"]],
    );
}

/// The host writes plain text without a linked provider, so its record holds the text alone.
#[test]
fn a_plain_copy_keeps_the_hosts_own_writer() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(dir.path().join("app.json"), COPY_CONFIG).unwrap();
    let plan = |options: &str, target: &str| {
        let source = r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one"OPTIONS)
  view:
    button "Copy" press=copy
"#;
        std::fs::write(&entry, source.replace("OPTIONS", options)).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, target).unwrap()
        else {
            panic!()
        };
        plan
    };
    let package = |plan: &exact_plan::Plan| plan.str(plan.modules[0].package).to_owned();
    let option = b"expiresIn";
    for target in ["android", "ios", "macos", "linux", "web"] {
        let plain = plan("", target);
        assert_eq!(package(&plain), "@exact/clipboard");
        assert!(!plain.encode().windows(option.len()).any(|w| w == option));
    }
    let secret = ", sensitive=true";
    for host in ["android", "ios", "macos"] {
        assert_eq!(package(&plan(secret, host)), "local/@exact/clipboard");
    }
    assert_eq!(package(&plan(secret, "linux")), "@exact/clipboard");
    let local = ", localOnly=true";
    for (target, linked) in [
        ("android", "@exact/clipboard"),
        ("ios", "local/@exact/clipboard"),
        ("macos", "local/@exact/clipboard"),
        ("linux", "@exact/clipboard"),
        ("web", "@exact/clipboard"),
    ] {
        assert_eq!(package(&plan(local, target)), linked, "{target}");
    }
}

#[test]
fn refusing_the_keyboard_package_names_blur() {
    let entry = b"use dismiss from \"@exact/keyboard\"
component App:
  action hide:
    dismiss()
  view:
    button \"Hide\" press=hide";
    let manifest = br#"{
      "app": {"id": "com.example.sample", "name": "Sample"},
      "packages": ["@exact/keyboard"]
    }"#;
    let files: [(&str, &[u8]); 2] = [("app.json", manifest), ("app.contract", entry)];
    let (out, _) = run("exact check ios", &files);
    let d = finding(&out, "modules.send").unwrap();
    assert!(
        d.message.contains("Call `blur()`") && d.fixes.is_empty(),
        "{d:?}"
    );
}

#[test]
fn a_picture_copies_by_its_address_where_the_host_can() {
    let entry = include_str!("../../../modules/packages/clipboard/tests/image/app.contract");
    let badge = include_bytes!("../../../modules/packages/clipboard/tests/image/assets/badge.png");
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        let files = [
            ("app.json", COPY_CONFIG),
            ("app.contract", entry.as_bytes()),
            ("assets/badge.png", &badge[..]),
        ];
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let ungranted =
            r#"{"app":{"id":"dev.exact.copy","name":"Copy"},"packages":["@exact/clipboard"]}"#;
        let files = [
            ("app.json", ungranted.as_bytes()),
            ("app.contract", entry.as_bytes()),
        ];
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert!(format!("{:?}", out.findings).contains("clipboard.write"));
    }
    let tests = include_bytes!("../../../modules/packages/clipboard/tests/image/app.test.contract");
    let files = [
        ("app.json", COPY_CONFIG),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    let (out, _) = run("exact test", &files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}
