use super::{run, Verdict};

#[test]
fn capture_answers_match_one_pending_export_and_only_copy_on_success() {
    let manifest = br#"{
  "app": {"id":"dev.exact.export","name":"Export"},
  "packages":["@exact/clipboard"],
  "grants":["clipboard.write","fs.write app:/data/picture.png"]
}"#;
    let app = br#"use writeImage from "@exact/clipboard"

component App:
  state result = "idle"
  state detail = ""
  state shown = true
  action save:
    result = "pending"
    captureScreenshot("ink", "app:/data/picture.png")
  action crop:
    captureScreenshot("ink", "app:/data/picture.png", clip=DOMRect(x=1, y=2, width=20, height=10))
  action toggle:
    shown = !shown
  action captured(e: FrameCapture):
    result = e.error == "" ? e.path : e.error
    detail = `${e.width}x${e.height} ${e.message}`
    if e.error == "":
      writeImage(source=e.path)
  view:
    column:
      if shown:
        canvas id="ink" capture=captured width=64 height=32
      button "Save" testId="save" press=save
      button "Crop" testId="crop" press=crop
      button "Toggle" testId="toggle" press=toggle
"#;
    let export = |steps: &str| {
        let test = format!("test \"export\":\n{steps}");
        run(
            "exact test",
            &[
                ("app.json", manifest),
                ("app.contract", app),
                ("app.test.contract", test.as_bytes()),
            ],
        )
        .0
    };
    let outcome = export(
        r#"  answer call "writeImage" with null
  tap "save"
  clock settle
  clock +5000
  expect state result == "pending"
  tap "crop"
  fail capture "ink" "app:/data/picture.png" clip 1 2 20 10 with "UnknownError" "disk full"
  expect state result == "UnknownError"
  expect state detail == "0x0 disk full"
  expect sent writeImage times == 0
  answer capture "ink" "app:/data/picture.png" with 128x64
  expect state result == "app:/data/picture.png"
  expect state detail == "128x64 "
  expect sent writeImage times == 1
"#,
    );
    assert_eq!(outcome.verdict, Verdict::Pass, "{:?}", outcome.findings);
    let consumed = r#"  tap "save"
  fail capture "ink" "app:/data/picture.png" with "UnknownError""#;
    for (setup, path) in [
        ("", "picture"),
        ("  tap \"crop\"", "picture"),
        ("  tap \"save\"", "wrong"),
        (
            "  tap \"save\"\n  tap \"toggle\"\n  tap \"toggle\"",
            "picture",
        ),
        (consumed, "picture"),
    ] {
        let outcome = export(&format!(
            "{setup}\n  answer capture \"ink\" \"app:/data/{path}.png\" with 64x32\n"
        ));
        let finding = &outcome.findings[0];
        assert!(
            finding.message.contains("No pending captureScreenshot"),
            "{finding:?}"
        );
        assert_eq!(
            finding.range.as_ref().unwrap().line,
            setup.split('\n').count() + 2
        );
    }
}

#[test]
fn a_frame_answers_the_same_capture_step() {
    let app = br#"component App:
  state result = ""
  action save:
    captureScreenshot("tab", "app:/tmp/page.png")
  action captured(e: FrameCapture):
    result = e.path
  view:
    column:
      iframe "https://example.com/" id="tab" capture=captured height=100
      button "Save" testId="save" press=save
"#;
    let test = br#"test "frame":
  tap "save"
  answer capture "tab" "app:/tmp/page.png" with 100x100
  expect state result == "app:/tmp/page.png"
"#;
    let (outcome, _) = run(
        "exact test",
        &[("app.contract", app), ("app.test.contract", test)],
    );
    assert_eq!(outcome.verdict, Verdict::Pass, "{:?}", outcome.findings);
}

#[test]
fn a_capture_reply_needs_a_handler_and_starts_a_request_batch() {
    let manifest = br#"{
  "app": {"id":"dev.exact.export","name":"Export"},
  "grants":["fs.write app:/data/picture.png"]
}"#;
    let app = br#"type Note = { title: string }
source rename(title: string) -> Note:
  url "https://notes.example/rename"
  method "POST"
  body json
component App:
  state zero = 0
  state target = "ink"
  mutation saved as shape Note
  action save:
    captureScreenshot(target, "app:/data/picture.png", clip=DOMRect(x=zero * -1, y=0, width=20, height=10))
    send saved = rename("before")
  action aim(id: string):
    target = id
  action captured(e: FrameCapture):
    send saved = rename("after")
  view:
    column:
      canvas id="ink" capture=captured width=64 height=32
      canvas id="bare" width=64 height=32
      column id="plain":
        text "Notes"
      button "Save" testId="save" press=save
      button "Bare" testId="aim-bare" press=aim("bare")
      button "Plain" testId="aim-plain" press=aim("plain")
"#;
    let export = |steps: &str| {
        let test = format!("test \"export\":\n{steps}");
        run(
            "exact test",
            &[
                ("app.json", manifest),
                ("app.contract", app),
                ("app.test.contract", test.as_bytes()),
            ],
        )
        .0
    };
    let outcome = export(
        r#"  tap "save"
  answer capture "ink" "app:/data/picture.png" clip 0 0 20 10 with 40x20
  expect request POST "https://notes.example/rename" {"title":"after"}
"#,
    );
    assert_eq!(outcome.verdict, Verdict::Pass, "{:?}", outcome.findings);
    for id in ["bare", "plain"] {
        let outcome = export(&format!(
            "  tap \"aim-{id}\"\n  tap \"save\"\n  answer capture \"{id}\" \"app:/data/picture.png\" clip 0 0 20 10 with 40x20\n"
        ));
        let finding = &outcome.findings[0];
        assert!(
            finding
                .message
                .contains("Check the element id, its capture handler"),
            "{finding:?}"
        );
    }
}

#[test]
fn host_checks_refuse_an_answered_capture() {
    let test = br#"test "export":
  answer capture "ink" "app:/data/picture.png" with 64x32
"#;
    for host in ["web", "ios"] {
        let (outcome, _) = run(
            &format!("exact check {host} app.test.contract"),
            &[("app.test.contract", test)],
        );
        assert!(
            outcome.findings.iter().any(|f| {
                f.message.contains("`answer capture`")
                    && f.range.as_ref().is_some_and(|r| r.line == 2)
            }),
            "{outcome:?}"
        );
    }
}
