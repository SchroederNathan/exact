//! An image without a text alternative and a dialog without a name, on every host
//! (LLP 1172.024 V11).

use super::{finding, run};
use exact_diag::Severity;

const APP: &str = r#"use Photo from "./photo.contract"
component App:
  view:
    column:
      Photo()
      button aria-label="Open":
        Photo()
      dialog id="settings":
        h2 "Settings"
"#;
const PHOTO: &[u8] = br#"component Photo():
  view:
    image "https://example.com/harbour.png" width=48 height=48
"#;

#[test]
fn the_web_refuses_what_every_other_check_and_build_warns_about() {
    let files: &[(&str, &[u8])] = &[
        ("app.contract", APP.as_bytes()),
        ("photo.contract", PHOTO),
        (
            "app.json",
            br#"{"app": {"id": "dev.exact.fixture.harbour", "name": "Harbour", "version": "1"}}"#,
        ),
    ];
    let mut said = Vec::new();
    for command in [
        "exact check",
        "exact check ios",
        "exact check macos",
        "exact check android",
        "exact check linux",
        "exact check windows",
        "exact check web",
    ] {
        let (out, _scratch) = run(command, files);
        let web = command.ends_with("web");
        assert_eq!(
            out.exit_code,
            i32::from(web),
            "{command}: {:?}",
            out.findings
        );
        let mut found: Vec<_> = out.findings.iter().collect();
        found.sort_by_key(|d| d.range.as_ref().map(|r| r.file.clone()));
        let severity = if web {
            Severity::Error
        } else {
            Severity::Warning
        };
        assert!(
            found.iter().all(|d| d.severity == severity),
            "{command}: {found:?}"
        );
        let site = |r: &exact_diag::Range| (r.file.clone(), r.line, r.column);
        let sites: Vec<_> = (found.iter())
            .map(|d| {
                let related: Vec<_> = d.related.iter().map(|r| site(&r.range)).collect();
                (d.range.as_ref().map(site), related)
            })
            .collect();
        if said.is_empty() {
            let call = ("app.contract".to_owned(), 5, 7);
            assert_eq!(sites.len(), 2, "{found:?}");
            assert_eq!(sites[1].1, [call]);
            said = sites;
        } else {
            assert_eq!(sites, said, "{command}");
        }
        let words: Vec<_> = (found.iter().flat_map(|d| &d.fixes))
            .map(|fix| fix.title.as_str())
            .chain(found.iter().map(|d| d.message.as_str()))
            .collect();
        for fix in [r#"`alt="…"`"#, r#"aria-labelledby="dialog-title""#] {
            assert!(
                words.iter().any(|said| said.contains(fix)),
                "{command}: {words:?}"
            );
        }
    }
    for command in [
        "exact build ios --plan",
        "exact build macos --plan",
        "exact build linux --plan",
        "exact build windows --plan",
        "exact build android --plan",
    ] {
        if command.contains("linux") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let (out, _scratch) = run(command, files);
        for id in ["[lower-image-unnamed]", "[lower-dialog-unnamed]"] {
            assert!(finding(&out, id).is_some(), "{command}: {:?}", out.findings);
        }
        assert!(out.findings.iter().all(|d| d.severity == Severity::Warning));
    }
}

#[test]
fn a_check_of_every_host_the_app_names_reports_each_element_once() {
    let json = br#"{"app": {"id": "dev.exact.fixture.harbour", "name": "Harbour", "version": "1"}, "host": {"ios": {}, "web": {}}}"#;
    let files: &[(&str, &[u8])] = &[
        ("app.contract", APP.as_bytes()),
        ("photo.contract", PHOTO),
        ("app.json", json),
    ];
    let (out, _scratch) = run("exact check", files);
    assert_eq!(out.exit_code, 1);
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
    for d in &out.findings {
        assert_eq!(d.severity, Severity::Error, "{d:?}");
        assert!(d.message.starts_with("[web] "), "{d:?}");
    }
}

const APPLE: &[u8] =
    b"use Paper from \"./paper.contract\"\ncomponent Card:\n  view:\n    Paper()\n";

#[test]
fn a_finding_that_several_hosts_share_is_reported_once_with_their_names() {
    let json = br#"{"app": {"id": "dev.exact.fixture.harbour", "name": "Harbour", "version": "1"}, "host": {"ios": {}, "macos": {}, "android": {}, "web": {}}}"#;
    let files: &[(&str, &[u8])] = &[
        ("app.json", json),
        (
            "app.contract",
            b"use Card from \"./card.contract\" by platform\ncomponent App:\n  view:\n    column:\n      Card()\n",
        ),
        ("card.contract", b"component Card:\n  view:\n    text \"Card\"\n"),
        ("card.ios.contract", APPLE),
        ("card.macos.contract", APPLE),
        (
            "paper.contract",
            b"component Paper:\n  view:\n    text \"Paper\" color=\"#111111\"\n",
        ),
    ];
    let (out, _scratch) = run("exact check", files);
    let messages: Vec<_> = out.findings.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].starts_with("[ios, macos] [lower-colour-one-scheme] "),
        "{messages:?}"
    );
    assert_eq!(out.result["errors"], 0);
}
