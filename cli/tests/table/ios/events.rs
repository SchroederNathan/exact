//! Events, moves and pans that only some hosts deliver.

use super::*;

#[test]
fn compositionend_requires_an_editor_with_a_commit_signal() {
    let app = include_bytes!("../../../../apple/tool/tests/fields/composition.contract");
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let admitted = matches!(host, "ios" | "macos" | "web" | "android");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        if !admitted {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|d| d.message.contains("compositionend") && d.message.contains("submit")),
                "{host} {report:?}"
            );
        }
    }
}

#[test]
fn linux_and_windows_refuse_compositionstart() {
    let app = include_str!("../../../../apple/tool/tests/fields/composition.contract")
        .replace("compositionend=", "compositionstart=");
    for host in ["web", "android", "ios", "macos", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app.as_bytes()),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let admitted = matches!(host, "web" | "android" | "ios" | "macos");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        assert_eq!(
            report
                .findings
                .iter()
                .any(|d| d.message.contains("`compositionstart`") && d.message.contains("`input`")),
            !admitted,
            "{host} {report:?}"
        );
    }
}

#[test]
fn pointercancel_needs_the_web_windows_or_a_range_on_linux() {
    let app = |handles: &str, around: &str| {
        format!(
            r#"component App:
  state page = 2
  state saved = 2
  action begin:
    page = saved
  action preview(n: number):
    page = n
  action commit(n: number):
    saved = n
  view:
    column {around}:
      input type="range" min=1 max=5 value=page {handles} input=preview change=commit aria-label="Page"
"#
        )
    };
    let press = "pointerdown=begin pointerup=begin pointercancel=begin";
    let check = |host: &str, source: &str| {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", source.as_bytes()),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        (report.exit_code == 0, format!("{:?}", report.findings))
    };
    for host in ["web", "linux", "macos", "ios", "android", "windows"] {
        let (admitted, text) = check(host, &app(press, "gap=0"));
        assert_eq!(
            admitted,
            matches!(host, "web" | "linux" | "windows"),
            "{host} {text}"
        );
        for part in ["pointercancel", "the value from its last `change`"] {
            assert_eq!(text.contains(part), !admitted, "{host} {text}");
        }
    }
    let (admitted, text) = check("linux", &app("", press));
    assert!(!admitted && text.contains("only on an `input`"), "{text}");
    let (admitted, text) = check("linux", &app("pointermove=begin", "gap=0"));
    assert!(!admitted && text.contains("pointermove"), "{text}");
}

#[test]
fn writingsuggestions_needs_the_web_or_an_apple_host() {
    let app = br#"component App:
  state answer = ""
  action edit(value: string):
    answer = value
  view:
    column:
      textarea value=answer input=edit writingsuggestions=false placeholder="Answer" aria-label="Answer"
"#;
    for host in ["web", "android", "ios", "macos", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                (
                    "app.json",
                    include_bytes!("../../../../apps/hello/app.json"),
                ),
            ],
        );
        let admitted = matches!(host, "web" | "ios" | "macos");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        assert_eq!(
            report
                .findings
                .iter()
                .any(|d| d.message.contains("`writingsuggestions`")
                    && d.message.contains("`spellcheck`")),
            !admitted,
            "{host} {report:?}"
        );
    }
}

#[test]
fn markdown_block_moves_need_a_web_or_apple_entry() {
    let source = br#"component App:
  state body = "top\n\nbottom"
  action up:
    format("draft", "moveBlockUp")
  action down:
    format("draft", "moveBlockDown")
  view:
    column:
      textarea id="draft" aria-label="Draft" markup="markdown" bind=body
      button "Up" press=up
      button "Down" press=down
"#;
    let files = [("app.contract", &source[..])];
    for host in ["ios", "macos", "android", "linux"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let key = "command.format";
        if matches!(host, "ios" | "macos") {
            assert!(out.findings.is_empty(), "{host} {:?}", out.findings);
            continue;
        }
        assert_eq!(out.findings.len(), 1, "{host} {:?}", out.findings);
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 4), ("app.contract", 6)],
            "{host} {:?}",
            out.findings
        );
        let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(hint.contains("web, iOS or macOS") && hint.contains("Remove"));
    }
}

#[test]
fn block_handles_need_a_host_that_offers_the_moves() {
    let source = br#"component App:
  state body = "top"
  view:
    textarea aria-label="Draft" markup="markdown" bind=body -exact-block-handles=true
"#;
    for host in ["ios", "macos", "android", "linux"] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", &source[..])],
        );
        let refused = (out.findings.iter()).any(|f| f.message.contains("-exact-block-handles"));
        assert_eq!(refused, !matches!(host, "ios" | "macos"), "{host}");
        assert_eq!(
            refused,
            !out.findings.is_empty(),
            "{host} {:?}",
            out.findings
        );
    }
}

#[test]
fn a_pan_with_a_condition_needs_the_web() {
    let check = |host: &str, pan: &str| {
        let source = format!(
            r#"component App:
  state drawing = false
  state x = 0
  action drag(dx: number, dy: number):
    x = x + dx
  action mode:
    drawing = !drawing
  view:
    column pan={pan}:
      button "Mode" press=mode
      text x.toString()
"#
        );
        let manifest = br#"{"app":{"id":"dev.exact.card","name":"Card"}}"#;
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run(&format!("exact check {host}"), &files).0.findings
    };
    let choice = "(drawing ? none : drag)";
    let findings = check("web", choice);
    assert!(findings.is_empty(), "{findings:?}");
    for host in ["ios", "macos", "android"] {
        assert!(check(host, "drag").is_empty(), "{host}");
        let findings = check(host, choice);
        assert_eq!(findings.len(), 1, "{host} {findings:?}");
        let message = &findings[0].message;
        assert!(
            message.contains(&format!(
                "`{host}` cannot turn a `pan` off with a condition. Name one action in `pan=`"
            )),
            "{message}"
        );
    }
    for host in ["linux", "windows"] {
        let findings = check(host, choice);
        assert!(!findings.is_empty(), "{host}");
        assert!(
            findings.iter().all(|f| !f.message.contains("condition")),
            "{host} {findings:?}"
        );
    }
}

#[test]
fn a_pan_that_starts_at_one_side_needs_the_web() {
    let check = |host: &str, start: &str| {
        let source = format!(
            r#"component App:
  state open = false
  state x = 0
  action drag(dx: number, dy: number):
    open = dx > 0
    x = x + dx
  view:
    column pan=drag -exact-pan-start={start}:
      text x.toString()
"#
        );
        let manifest = br#"{"app":{"id":"dev.exact.drawer","name":"Drawer"}}"#;
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run(&format!("exact check {host}"), &files).0.findings
    };
    let side = r#""inline-start 20px""#;
    let choice = r#"(open ? "auto" : "right 20.5px")"#;
    for start in [side, choice, r#""auto""#] {
        let findings = check("web", start);
        assert!(findings.is_empty(), "{start} {findings:?}");
    }
    for host in ["ios", "macos", "android"] {
        for start in [r#""auto""#, r#"(open ? "auto" : "auto")"#] {
            assert!(check(host, start).is_empty(), "{host} {start}");
        }
        for start in [side, choice] {
            let findings = check(host, start);
            assert_eq!(findings.len(), 1, "{host} {findings:?}");
            let message = &findings[0].message;
            assert!(
                message.contains("Remove `-exact-pan-start` and put `pan` on a narrow box"),
                "{host} {message}"
            );
        }
    }
    let named = |host: &str| {
        let findings = check(host, side);
        findings.iter().any(|f| {
            f.message
                .contains("Remove `-exact-pan-start`, or target web")
        })
    };
    assert!(named("linux") && named("windows"));
    for wrong in [
        "20",
        r#""20px""#,
        r#""start 20px""#,
        r#""left 0px""#,
        r#""left 20px 4px""#,
        r#""left -1px""#,
        r#"(open ? "auto" : x.toString())"#,
    ] {
        let findings = check("web", wrong);
        assert!(
            findings
                .iter()
                .any(|f| f.message.contains("Set `-exact-pan-start` to `auto`")),
            "{wrong} {findings:?}"
        );
    }
}
