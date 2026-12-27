//! A design's dial that changes while the app runs (LLP 1172.020 E3) is refused
//! by name, once, by the check and the build of each host that does not show it.

use super::{run, Files};
use exact_diag::Severity;

const DESIGN: &[u8] = b"forma harbour

dials
  hue: number = 295  in 0..360  step=1  runtime

theme
  bg.page = light-dark(oklch(0.985 0.005 hue), oklch(0.17 0.015 hue))
  text.page = light-dark(oklch(0.25 0.03 hue), #ffffff)  pair=bg.page
";
const APP: &[u8] = br#"component App:
  action pick(value: number):
    setDial("hue", value)
  view:
    column background-color="bg.page" color="text.page":
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue"
      text `Hue ${dial("hue")}`
"#;
const MANIFEST: &[u8] =
    br#"{"app": {"id": "dev.exact.fixture.harbour", "name": "Harbour", "version": "1"}}"#;

#[test]
fn a_run_time_dial_is_refused_by_name_where_no_host_shows_it() {
    let files: Files = &[
        ("app.contract", APP),
        ("app.forma", DESIGN),
        ("app.json", MANIFEST),
    ];
    for command in ["exact check web", "exact check linux"] {
        let (out, _scratch) = run(command, files);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
    let refusal = |shown: &str| {
        format!("`hue` changes while the app runs, which {shown} does not show yet. Target the web, or remove `runtime` and `setDial`")
    };
    for (command, shown) in [
        ("check --strict", "the preview"),
        ("check ios", "iOS"),
        ("check macos", "macOS"),
        ("check android", "Android"),
        ("check windows", "Windows"),
        ("build ios --unsigned", "iOS"),
        ("build macos --unsigned", "macOS"),
        ("build android", "Android"),
        ("build windows", "Windows"),
    ] {
        // This one asks for its own system before it reads the app.
        if command.starts_with("build macos") && !cfg!(target_os = "macos") {
            continue;
        }
        let (out, _scratch) = run(&format!("exact {command}"), files);
        let errors: Vec<_> = (out.findings.iter())
            .filter(|d| d.severity == Severity::Error)
            .collect();
        let [error] = errors.as_slice() else {
            panic!("{command}: {errors:?}");
        };
        // A build that compiles the app itself writes the place in the message.
        assert!(error.message.ends_with(&refusal(shown)), "{error:?}");
        match &error.range {
            Some(range) => assert_eq!((range.file.as_str(), range.line), ("app.forma", 4)),
            None => assert!(error.message.contains("app.forma:4:"), "{error:?}"),
        }
    }
}
