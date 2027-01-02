//! Frame timing in an app whose Swift provider reads it.
use super::*;

#[test]
#[ignore = "builds development and release apps with and without a reader and scrolls them"]
fn a_swift_reader_counts_the_commits_of_a_scroll() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let module = app.join("modules/frames");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.exact.frames","name":"Frames"},"packages":["local/frames"]}"#,
    )
    .unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async readFrames() -> number\n",
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use readFrames from "local/frames"
component App:
  state counts = ""
  mutation answer as shape number then show
  action read:
    send answer = readFrames()
  action show:
    match answer:
      some(value):
        counts = `${counts}${value};`
      none:
        counts = "failed"
  view:
    column height="100%":
      button "Read" press=read testId="read"
      text `counts ${counts}`
      list virtualized=true flex=1 min-height=0 testId="rows":
        for row in range(1000) key=row:
          text `Row ${row}` height=44
"#,
    )
    .unwrap();
    let steps: String = (1..=10)
        .map(|n| format!("scroll:rows:{};wait:40;", n * 400))
        .collect();
    let script =
        format!("press:read;wait:300;{steps}scroll-settle:rows;wait:100;press:read;wait:300");
    for (reader, body) in [
        (
            true,
            "Double(ExactFrameHealth.readAndReset(in: try self.context.window(context)).commits)",
        ),
        (false, "-1"),
    ] {
        fs::write(
            module.join("macos/Frames.swift"),
            format!(
                "import ExactAppModules
import struct ExactModules.CallContext

final class FramesModule: ExactModule {{
  func readFrames(context: CallContext, args: LocalFrames_ReadFramesArgs) async throws -> Double {{
    {body}
  }}
}}
"
            ),
        )
        .unwrap();
        let host =
            exact_macos::build::build_or_stamp_dev_host(&app, &dir.path().join("cache")).unwrap();
        let release = build_app(&app, &release_in(dir.path().join("out"))).unwrap();
        for executable in [&host.executable, &release.executable] {
            let report = dir.path().join("probe.json");
            let probe = run_with_probe_and_script(executable, &report, Some(&script));
            let texts = probe_texts(&probe);
            let counts: Vec<f64> = texts
                .iter()
                .find_map(|text| text.strip_prefix("counts "))
                .unwrap()
                .split_terminator(';')
                .map(|count| count.parse().unwrap())
                .collect();
            let name = executable.display();
            let linked = fs::read(executable)
                .unwrap()
                .windows(16)
                .any(|bytes| bytes == b"ExactFrameHealth");
            assert_eq!(linked, reader, "{name}");
            if reader {
                assert_eq!(counts[0], 0.0, "{name}");
                assert!(counts[1] > 1.0, "{name}: {counts:?}");
            } else {
                assert_eq!(counts, [-1.0, -1.0], "{name}");
            }
        }
    }
}
