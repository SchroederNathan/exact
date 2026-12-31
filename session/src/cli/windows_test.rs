//! Publish once per app and open a fresh private desktop for each case.
use super::*;
use crate::test_driver::{expect, TestResult};
use contract_syntax::{Step, TapForm};
use std::collections::BTreeMap;
use test_files::Case;
use web_test::{Problem, Unpublished};

/// A crop in the window's own pixels, of which a logical pixel can have several.
pub struct Shot {
    pub width: usize,
    /// Three bytes for each pixel, in rows from the top.
    pub rgb: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum WindowsInput<'a> {
    Tap,
    Type(&'a str, bool),
    Key {
        code: u16,
        phase: Option<&'a str>,
        duration: Option<f64>,
    },
    Drag(&'a Step),
}

pub trait WindowsTestHost {
    fn input(&mut self, id: &str, input: WindowsInput<'_>) -> Result<(), Problem>;
    fn expect(
        &mut self,
        id: &str,
        check: &dyn Fn(&str, bool, bool) -> Option<String>,
    ) -> Result<(), Problem>;
    /// `rect` has the left, top, width and height in logical pixels of the element.
    fn screenshot(&mut self, id: &str, rect: [u32; 4]) -> Result<Shot, Problem>;
}

pub type Start = Box<dyn Fn(Option<(&str, &Path)>) -> Result<Box<dyn WindowsTestHost>, String>>;
pub(super) type Publish = fn(&Path, &Path) -> Result<Start, Unpublished>;

pub fn windows_test(request: &Request, publish: Publish) -> Outcome {
    run_tests(request, None, Some(Driver::Windows(publish)))
}

enum Action<'a> {
    Display(&'a str, String),
    Input(&'a str, WindowsInput<'a>),
    Check(&'a str, &'a Step),
    Screenshot(&'a str, [u32; 4], &'a str, Option<u8>),
}

impl<'a> Action<'a> {
    /// Whether later steps can run after this one finds a mismatch.
    fn is_independent(&self) -> bool {
        matches!(self, Self::Check(..) | Self::Screenshot(.., Some(_)))
    }

    fn execute(
        self,
        window: &mut dyn WindowsTestHost,
        inputs: &mut Vec<String>,
        screenshots: &mut BTreeMap<&'a str, Shot>,
    ) -> Result<(), Problem> {
        match self {
            Self::Display(..) => Ok(()), // Supplied before launch.
            Self::Input(id, input) => {
                let verb = match input {
                    WindowsInput::Tap => "tap",
                    WindowsInput::Type(..) => "type",
                    WindowsInput::Key { .. } => "key",
                    WindowsInput::Drag(_) => "drag",
                };
                window.input(id, input)?;
                inputs.push(format!("{verb} {id}"));
                Ok(())
            }
            Self::Check(id, step) => window.expect(id, &|text, focused, disabled| match step {
                Step::ExpectText { value, .. } => (text != value)
                    .then(|| format!("Expected text {id:?} to be {value:?}, got {text:?}.")),
                Step::ExpectFocused { .. } => expect::focused(id, Ok(focused)),
                Step::ExpectDisabled { .. } => expect::disabled(step, Some(disabled)),
                _ => unreachable!("only admitted checks"),
            }),
            Self::Screenshot(id, rect, name, within) => {
                let shot = window.screenshot(id, rect)?;
                let Some(tolerance) = within else {
                    screenshots.insert(name, shot);
                    return Ok(());
                };
                let Some(saved) = screenshots
                    .get(name)
                    .filter(|s| (s.width, s.rgb.len()) == (shot.width, shot.rgb.len()))
                else {
                    return Err(Problem::Incomplete(format!(
                        "The window's scale changed after screenshot {name:?}."
                    )));
                };
                let why = expect::screenshot(
                    (id, name, tolerance),
                    (&saved.rgb, &shot.rgb),
                    (shot.width, 3),
                    (rect[2], rect[3]),
                );
                why.map_or(Ok(()), |why| Err(Problem::Failed(why)))
            }
        }
    }
}

/// Virtual keys for the DOM names in the browser driver.
fn virtual_key(key: &str) -> Option<u16> {
    Some(match key {
        "Backspace" => 8,
        "Tab" => 9,
        "Enter" => 13,
        "Shift" => 16,
        "Control" => 17,
        "Alt" => 18,
        "Escape" => 27,
        "PageUp" => 33,
        "PageDown" => 34,
        "End" => 35,
        "Home" => 36,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Insert" => 45,
        "Delete" => 46,
        "Meta" => 91,
        " " => 32,
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
            u16::from(key.as_bytes()[0].to_ascii_uppercase())
        }
        _ => {
            let n = key.strip_prefix('F')?.parse::<u16>().ok()?;
            if !(1..=12).contains(&n) || key != format!("F{n}") {
                return None;
            }
            111 + n
        }
    })
}

fn admit(
    test: &contract_syntax::TestDecl,
) -> Result<Vec<Action<'_>>, (contract_syntax::Span, String)> {
    if !test.hosts.is_empty() && !test.hosts.iter().any(|host| host == "windows") {
        return Err((
            test.span,
            format!("requires a host from {}", test.hosts.join(", ")),
        ));
    }
    test.steps.iter().enumerate().map(|(index, step)| {
        match step {
            Step::AnswerCall { source, body, span } => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Display {
                    image: String,
                }
                if index != 0 {
                    return Err((*span, format!("Put the answer for {source:?} first so captureScreens can run at startup.")));
                }
                let display: Display = serde_json::from_str(body).map_err(|_| (*span, format!(r#"Windows tests can answer only captureScreens. Give {source:?} a PNG beside the test, for example `with {{"image":"display.png"}}`."#)))?;
                Ok(Action::Display(source, display.image))
            }
            _ => action(step),
        }
    }).collect()
}

fn action(step: &Step) -> Result<Action<'_>, (contract_syntax::Span, String)> {
    match step {
        Step::Tap {
            target,
            form: TapForm::Press,
            modifiers,
            ..
        } if modifiers.is_empty() => Ok(Action::Input(target, WindowsInput::Tap)),
        Step::Type {
            target,
            text,
            append,
            ..
        } => Ok(Action::Input(target, WindowsInput::Type(text, *append))),
        Step::Key {
            target,
            key,
            phase,
            duration,
            ..
        } => {
            let Some(code) = virtual_key(key) else {
                let why = format!("Unknown key {key:?}. Use a key name such as `Enter` or type text without `key`.");
                return Err((step.span(), why));
            };
            if duration.is_some_and(|ms| ms > 20_000.) {
                return Err((
                    step.span(),
                    "Hold a key for at most 20000 milliseconds.".into(),
                ));
            }
            Ok(Action::Input(
                target,
                WindowsInput::Key {
                    code,
                    phase: phase.as_deref(),
                    duration: *duration,
                },
            ))
        }
        Step::Drag {
            target,
            release: None,
            into: None,
            during,
            path,
            press,
            over,
            hold,
            ..
        } if during.is_empty() && path.iter().all(|leg| leg.during.is_empty()) => {
            let times = [*press, *over, *hold]
                .into_iter()
                .chain(path.iter().flat_map(|leg| [leg.over, leg.hold]));
            if times.flatten().any(|ms| !(0. ..=20_000.).contains(&ms)) {
                return Err((
                    step.span(),
                    "Use 0 to 20000 milliseconds for each drag time.".into(),
                ));
            }
            Ok(Action::Input(target, WindowsInput::Drag(step)))
        }
        Step::ExpectText { target, .. }
        | Step::ExpectFocused { target, .. }
        | Step::ExpectDisabled { target, .. }
            if !target.is_empty() =>
        {
            Ok(Action::Check(target, step))
        }
        Step::ScreenshotRegion {
            target,
            rect,
            name,
            within,
            ..
        } => Ok(Action::Screenshot(target, *rect, name, *within)),
        _ => {
            if let Some(why) = step.host_refusal("windows") {
                return Err((step.span(), why));
            }
            let why = format!(
                    "Windows tests do not support `{}`. Use a tap, drag, edit, key, text or control check, or screenshot comparison with a testId.",
                    step.kind()
                );
            Err((step.span(), why))
        }
    }
}

pub(super) fn run(
    publish: Publish,
    app: &Path,
    cases: &[Case<'_>],
    findings: &mut Vec<Diagnostic>,
) -> Vec<(TestResult, Vec<String>)> {
    let mut built = None;
    let mut rows: Vec<_> = cases
        .iter()
        .map(|_| (TestResult::default(), Vec::new()))
        .collect();
    for (case, (result, inputs)) in cases.iter().zip(&mut rows) {
        let test = case.test;
        let steps = match admit(test) {
            Ok(steps) => steps,
            Err(reason) => {
                result.unknown = Some(reason);
                continue;
            }
        };
        let display = if let Some(Action::Display(source, image)) = steps.first() {
            let Some(path) = case
                .root
                .canonicalize()
                .ok()
                .and_then(|root| crate::test_driver::fixture(&root, image))
            else {
                result.unknown = Some((
                    test.steps[0].span(),
                    format!("Put {image:?} beside the test file."),
                ));
                continue;
            };
            Some((*source, path))
        } else {
            None
        };
        let published =
            built.get_or_insert_with(|| case.publish(app, "windows", findings, publish));
        let mut window = match published
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|(start, _)| {
                start(display.as_ref().map(|(name, path)| (*name, path.as_path())))
            }) {
            Ok(window) => window,
            Err(why) => {
                result.unknown = Some((test.span, why));
                continue;
            }
        };
        let mut screenshots = BTreeMap::new();
        for (step, action) in test.steps.iter().zip(steps) {
            let independent = action.is_independent();
            if let Err(problem) = action.execute(&mut *window, inputs, &mut screenshots) {
                let independent = independent && matches!(problem, Problem::Failed(_));
                problem.record(step.span(), result);
                if !independent {
                    break;
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_answer_precedes_launch() {
        let file = contract_syntax::parse(
            r#"test "overlay" on windows:
  answer call "captureScreens" with {"image":"display.png"}
  tap "stage" drag 360 220 from 40 40 mouse
"#,
        )
        .unwrap();
        let mut test = file.tests.into_iter().next().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("display.png"), b"fixture").unwrap();
        let case = Case {
            root: dir.path(),
            source: "",
            test: &test,
        };
        let rows = run(
            |_, _| {
                Ok(Box::new(|path| {
                    assert_eq!(std::fs::read(path.unwrap().1).unwrap(), b"fixture");
                    Ok(Box::new(Meter(0)))
                }))
            },
            dir.path(),
            &[case],
            &mut Vec::new(),
        );
        assert_eq!(rows[0].0.unknown, None);
        assert_eq!(rows[0].1, ["drag stage"]);
        if let Step::AnswerCall { source, .. } = &mut test.steps[0] {
            *source = "snap".into();
        }
        assert!(admit(&test).is_ok());
        test.steps.reverse();
        assert!(admit(&test).is_err());
    }

    #[test]
    fn windows_plans_edits_keys_drags_and_control_checks() {
        let source = r#"test "label" on windows:
  expect enabled "field"
  type "field" "Ink"
  expect focused "field"
  type "field" key "Enter"
  expect disabled "save"
  type "pad" "手"
  type "pad" key "Control" down
  type "pad" key "z"
  type "pad" key "Control" up
  tap "pad" drag 24 -8 from 12 16 mouse
"#;
        let file = contract_syntax::parse(source).unwrap();
        let test = &file.tests[0];
        let actions = admit(test).unwrap();
        let mut inputs = Vec::new();
        let mut meter = Meter(0);
        let mut shots = BTreeMap::new();
        for action in actions {
            assert!(action.execute(&mut meter, &mut inputs, &mut shots).is_ok());
        }
        assert_eq!(
            inputs,
            [
                "type field",
                "key field",
                "type pad",
                "key pad",
                "key pad",
                "key pad",
                "drag pad"
            ]
        );
        let plan = admit(test).unwrap();
        let keys: Vec<_> = plan
            .iter()
            .filter_map(|action| match action {
                Action::Input(_, WindowsInput::Key { code, phase, .. }) => Some((*code, *phase)),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            [(13, None), (17, Some("down")), (90, None), (17, Some("up"))]
        );
        assert!(matches!(
            plan[1],
            Action::Input("field", WindowsInput::Type("Ink", false))
        ));
        assert!(matches!(
            plan[9],
            Action::Input(
                "pad",
                WindowsInput::Drag(Step::Drag {
                    from: Some((12., 16.)),
                    dx: 24.,
                    dy: -8.,
                    ..
                })
            )
        ));
    }

    #[test]
    fn named_keys_and_drag_paths_preserve_their_arguments() {
        for (name, code) in [
            ("Alt", 18),
            ("Shift", 16),
            ("Meta", 91),
            ("ArrowLeft", 37),
            ("F12", 123),
        ] {
            assert_eq!(virtual_key(name), Some(code));
        }
        for name in ["F0", "F13", "F001", "Control+z"] {
            assert_eq!(virtual_key(name), None);
        }
        let source = r#"test "path":
  type "field" "more" append
  type "pad" key "Shift" for 200
  tap "pad" drag to "bin" over 100 mouse
  tap "pad" drag 8 0 then -8 0
test "too long":
  type "pad" key "Shift" for 20001
test "hostless":
  tap "pad" drag 8 0 from 1 1 release 2 3
"#;
        let file = contract_syntax::parse(source).unwrap();
        let actions = admit(&file.tests[0]).unwrap();
        assert!(matches!(
            actions[0],
            Action::Input("field", WindowsInput::Type("more", true))
        ));
        assert!(matches!(
            actions[1],
            Action::Input(
                "pad",
                WindowsInput::Key {
                    code: 16,
                    duration: Some(200.),
                    ..
                }
            )
        ));
        assert!(admit(&file.tests[1]).is_err());
        assert!(admit(&file.tests[2]).is_err());
    }

    #[test]
    fn each_control_mismatch_is_reported_and_invalid_keys_never_launch() {
        let source = r#"test "wrong states":
  expect disabled "field"
  expect focused "save"
  expect enabled "save"
test "bad key":
  type "field" key "Entr"
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|_| Ok(Box::new(Meter(0))))),
            root,
            &cases,
            &mut vec![],
        );
        assert_eq!(rows[0].0.failures.len(), 3);
        assert!(rows[1].0.unknown.as_ref().unwrap().1.contains("Entr"));
    }

    struct Window;

    impl WindowsTestHost for Window {
        fn input(&mut self, _: &str, _: WindowsInput<'_>) -> Result<(), Problem> {
            Err(Problem::Failed("missed".into()))
        }

        fn expect(
            &mut self,
            id: &str,
            _: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            Err(Problem::Failed(id.into()))
        }

        fn screenshot(&mut self, _: &str, _: [u32; 4]) -> Result<Shot, Problem> {
            Err(Problem::Incomplete("no picture".into()))
        }
    }

    /// A meter at 150% whose bar ends at the left of the crop until a tap on `high`.
    struct Meter(u8);

    impl WindowsTestHost for Meter {
        fn input(&mut self, id: &str, _: WindowsInput<'_>) -> Result<(), Problem> {
            self.0 = if id == "high" { 90 } else { self.0 };
            Ok(())
        }

        fn expect(
            &mut self,
            id: &str,
            check: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            check("", id == "field", id == "save").map_or(Ok(()), |why| Err(Problem::Failed(why)))
        }

        fn screenshot(&mut self, _: &str, [.., w, h]: [u32; 4]) -> Result<Shot, Problem> {
            let [width, height] = [w, h].map(|n| n as usize * 3 / 2);
            let mut rgb = vec![204; width * height * 3];
            // The fourth row and column in the window's pixels.
            rgb[(3 * width + 3) * 3 + 2] = 204 - self.0;
            Ok(Shot { width, rgb })
        }
    }

    #[test]
    fn a_crop_is_compared_with_the_one_of_its_name() {
        let source = r#"test "same":
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "meter"
  expect screenshot "meter" at 144 12 size 32 24 matches before
test "moved":
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "high"
  expect screenshot "meter" at 144 12 size 32 24 matches before within 90
  expect screenshot "meter" at 144 12 size 32 24 matches before within 89
  expect screenshot "meter" at 144 12 size 32 24 matches before
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|_| Ok(Box::new(Meter(0))))),
            root,
            &cases,
            &mut vec![],
        );
        assert!(rows.iter().all(|(result, _)| result.unknown.is_none()));
        assert!(rows[0].0.failures.is_empty());
        let failures = &rows[1].0.failures;
        assert_eq!(
            failures
                .iter()
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>(),
            [
                r#"screenshot "meter" differs from "before" at crop pixel (2, 2) by more than 89"#,
                r#"screenshot "meter" differs from "before" at crop pixel (2, 2) by more than 0"#,
            ]
        );
    }

    #[test]
    fn admit_before_launch_and_continue_only_independent_checks() {
        let source = r#"test "excluded" on ios
  tap "title"
test "unsupported":
  tap "title"
  expect tree has "title"
test "checks" on windows
  expect text "one" == "1"
  expect text "two" == "2"
  tap "missing"
  expect text "three" == "3"
test "secret":
  expect stored secret "token" none
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|_| Ok(Box::new(Window)))),
            root,
            &cases,
            &mut vec![],
        );
        assert!(rows[0].0.unknown.as_ref().unwrap().1.contains("ios"));
        assert!(rows[1]
            .0
            .unknown
            .as_ref()
            .unwrap()
            .1
            .contains("`ExpectTree`"));
        assert_eq!(
            rows[3].0.unknown.as_ref().unwrap().1,
            file.tests[3].steps[0].host_refusal("windows").unwrap()
        );
        assert_eq!(
            rows[2]
                .0
                .failures
                .iter()
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "missed"]
        );
    }

    #[test]
    fn refusals_name_the_windows_build() {
        let source = "test \"check\":\n  tap \"title\"\n";
        let test = &contract_syntax::parse(source).unwrap().tests[0];
        let root = Path::new(".");
        let rows = run(
            |_, _| Err(Unpublished::Refused(vec![])),
            root,
            &[Case { root, source, test }],
            &mut vec![],
        );
        assert!(rows[0].0.unknown.as_ref().unwrap().1.contains("Windows"));
    }
}
