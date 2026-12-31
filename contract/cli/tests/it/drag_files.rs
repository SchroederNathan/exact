//! What each host can drag from the `files` of a link (LLP 1263.003).
use std::path::Path;

fn refusals(files: &str, host: &str) -> Vec<String> {
    let source = format!(
        r#"enum Kind = Pdf | Photo
component App:
  view:
    column:
      Report()
      Report()
component Report:
  state name = "report.pdf"
  state saved = true
  state kind: Kind = Kind.Pdf
  state rows = ["a.pdf"]
  view:
    link href="/" draggable=true dataTransfer=DataTransfer(
      files={files}, names=["Report.pdf"]):
      text "Report"
"#
    );
    let path = Path::new("app.contract");
    contract::compile(&source).unwrap_or_else(|e| panic!("{files}: {e:?}"));
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source.as_str());
    let checked = session.check_target(path, Some(host), &mut Default::default());
    let errors = checked.err().unwrap_or_default();
    let ours = errors.iter().filter(|e| e.message.contains("drag"));
    ours.map(|e| {
        assert_eq!(e.span.line, 14, "{e:?}");
        e.message.clone()
    })
    .collect()
}

#[test]
fn a_host_names_the_files_that_it_cannot_drag() {
    // The file, and the hosts that drag it.
    for (files, named, hosts) in [
        (r#"["assets/a.JPG"]"#, "", &["ios", "macos", "linux"][..]),
        ("[`assets/${name}`]", "", &["ios", "macos", "linux"]),
        ("[name]", "", &["ios", "macos", "linux"]),
        ("[`app:/${name}`]", "`app:/…`", &["ios", "macos", "linux"]),
        (
            r#"["app:/data/report.pdf"]"#,
            "`app:/data/report.pdf`",
            &["ios", "macos", "linux"],
        ),
        (
            "[`app:/data/${name}`]",
            "`app:/data/…`",
            &["ios", "macos", "linux"],
        ),
        (
            r#"saved ? ["app:/data/a.pdf"] : ["assets/a.png"]"#,
            "`app:/data/a.pdf`",
            &["ios", "macos", "linux"],
        ),
        (
            "rows.map(row => `app:/data/${row}`)",
            "`app:/data/…`",
            &["ios", "macos", "linux"],
        ),
        (
            r#"["app:/data/" + name]"#,
            "`app:/data/…`",
            &["ios", "macos", "linux"],
        ),
        (
            r#"match rows.at(0) { case some(row) => [row], case none => ["app:/data/a.pdf"] }"#,
            "`app:/data/a.pdf`",
            &["ios", "macos", "linux"],
        ),
        (
            r#"match kind { case Pdf => ["app:/data/a.pdf"], case Photo => ["assets/a.png"] }"#,
            "`app:/data/a.pdf`",
            &["ios", "macos", "linux"],
        ),
        (
            r#"["app:/data/a.pdf"].filter(path => path != name)"#,
            "`app:/data/a.pdf`",
            &["ios", "macos", "linux"],
        ),
        (r#"["app:/data/"]"#, "`app:/data/`", &[]),
        (r#"["app:/data/../a.pdf"]"#, "`app:/data/../a.pdf`", &[]),
        (r#"["app:/data/50%.pdf"]"#, "`app:/data/50%.pdf`", &[]),
        ("[`app:/data/../${name}`]", "`app:/data/../…`", &[]),
        (
            r#"["app:/tmp/a.pdf"]"#,
            "`app:/tmp/a.pdf`",
            &["ios", "macos"],
        ),
        (r#"["assets/a.pdf"]"#, "`assets/a.pdf`", &[]),
        (r#"["https://a.test/b.png"]"#, "`https://a.test/b.png`", &[]),
    ] {
        for host in ["ios", "macos", "linux"] {
            let refused = refusals(files, host);
            if hosts.contains(&host) {
                assert!(refused.is_empty(), "{host} {files}: {refused:?}");
                continue;
            }
            let [message] = &refused[..] else {
                panic!("{host} {files}: {refused:?}");
            };
            for part in [&format!("`{host}`"), named, "below `assets/`"] {
                assert!(message.contains(part), "{message}");
            }
        }
        let [message] = &refusals(files, "android")[..] else {
            panic!("android {files}");
        };
        assert!(message.contains("`android` does not start drags"));
    }
}

#[test]
fn only_apple_hosts_offer_text_with_a_file() {
    for field in ["url", "text"] {
        let fields = format!(r#"["assets/a.png"], {field}="https://example.org/report""#);
        for host in ["ios", "macos"] {
            assert!(refusals(&fields, host).is_empty());
        }
        for host in ["linux", "android", "web", "windows"] {
            let errors = refusals(&fields, host);
            assert!(
                errors
                    .iter()
                    .any(|msg| msg.contains(field) && msg.contains("files")),
                "{host}: {errors:?}"
            );
        }
    }
}

#[test]
fn saved_file_drag_requires_apple_only_when_paired() {
    let path = Path::new("app.contract");
    for extra in ["", ", url=\"https://example.org\"", ", text=\"Peak\""] {
        let source = format!(
            r#"component App:
  view:
    column:
      link href="/" draggable=true dataTransfer=DataTransfer(files=["assets/a.png"], names=["Peak.png"]{extra}):
        text "Report"
      link href="/" draggable=true dataTransfer=DataTransfer(text="Separate"):
        text "Title"
"#
        );
        let plan = contract::compile(&source).unwrap();
        for host in ["macos", "ios", "linux", "android", "web", "windows"] {
            let errors = contract::check_plan_target(&plan, host, None, path)
                .err()
                .unwrap_or_default();
            let refused = errors.iter().any(|e| {
                e.message.contains("files")
                    && e.message.contains("url")
                    && e.message.contains("text")
            });
            assert_eq!(
                refused,
                !extra.is_empty() && !matches!(host, "macos" | "ios"),
                "{host} {extra}: {errors:?}"
            );
        }
    }
}

#[test]
fn linux_reports_bad_paths_alongside_linked_files() {
    let path = Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(
        path,
        r#"component App:
  view:
    column:
      link href="/" draggable=true dataTransfer=DataTransfer(files=["assets/a.png"], names=["Peak.png"], text="Peak"):
        text "Peak"
      link href="/" draggable=true dataTransfer=DataTransfer(files=["app:/tmp/a.pdf"], names=["A.pdf"]):
        text "Report"
"#,
    );
    let errors = session
        .check_target(path, Some("linux"), &mut Default::default())
        .err()
        .unwrap();
    assert!(
        errors.iter().any(|e| e.message.contains("app:/tmp/a.pdf")),
        "{errors:?}"
    );
    assert!(errors.iter().any(|e| e.message.contains("with `text`")));
}
