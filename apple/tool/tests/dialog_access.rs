//! A separate XCTest process reads each native publication and taps its controls.
use exact_apple_tool::{
    build::{self, Options},
    root, run,
    simulator::Simulator,
    strings, Result,
};

const SKIPPED_RETURN: &str = "the fixture recorded a skipped close focus call for Open details";

fn dismissal_focus(events: &[Vec<String>]) -> std::result::Result<(), &'static str> {
    let mut phases = events.iter().filter(|row| {
        row.first().is_some_and(|phase| {
            matches!(
                phase.as_str(),
                "launch" | "show" | "close" | "close-skipped"
            )
        })
    });
    if !phases
        .next()
        .is_some_and(|row| row.as_slice() == ["launch"])
    {
        return Err("missing sheet launch");
    }
    if !phases
        .next()
        .is_some_and(|row| row.as_slice() == ["show", "Sheet details"])
    {
        return Err("opening the sheet must request focus for Sheet details first");
    }
    let close = phases.next().ok_or("sheet dismissal did not complete")?;
    if phases.next().is_some() {
        return Err("expected exactly one focus request for the sheet invoker");
    }
    if close.as_slice() == ["close-skipped", "Open details", "dismissed"] {
        return Err(SKIPPED_RETURN);
    }
    if close.as_slice() != ["close", "Open details", "dismissed"] {
        return Err("expected a focus request for Open details after UIKit dismissed the sheet");
    }
    Ok(())
}

#[test]
fn only_one_return_to_the_invoker_completes_a_sheet_visit() {
    let launch = vec!["launch".into()];
    let show = vec!["show".into(), "Sheet details".into()];
    let close = vec!["close".into(), "Open details".into(), "dismissed".into()];
    let skipped = vec![
        "close-skipped".into(),
        "Open details".into(),
        "dismissed".into(),
    ];
    let wrong = vec!["close".into(), "Sheet details".into(), "dismissed".into()];
    let early = vec!["close".into(), "Open details".into(), "presented".into()];
    let visit = |end: Vec<String>| vec![launch.clone(), show.clone(), end];
    assert_eq!(dismissal_focus(&visit(close.clone())), Ok(()));
    assert_eq!(
        dismissal_focus(&visit(skipped.clone())),
        Err(SKIPPED_RETURN)
    );
    for trace in [
        vec![],
        vec![launch.clone()],
        vec![show.clone(), close.clone()],
        vec![launch.clone(), close.clone(), show.clone()],
        vec![launch.clone(), show.clone()],
        visit(wrong),
        visit(early),
        visit(vec![
            "close-skipped".into(),
            "Open details".into(),
            "presented".into(),
        ]),
        visit(vec![
            "close-skipped".into(),
            "Sheet details".into(),
            "dismissed".into(),
        ]),
        vec![launch.clone(), show.clone(), skipped, close.clone()],
        vec![launch, show, close.clone(), close],
    ] {
        let error = dismissal_focus(&trace).unwrap_err();
        assert_ne!(error, SKIPPED_RETURN, "{trace:?}");
    }
}

#[test]
fn removing_only_the_focus_post_invalidates_the_sheet_seed() {
    use build::seed_patches::{apply_to_source, SeedSelection};
    let source = include_str!("../../swift/Dialogs.swift");
    let missing = source.replace(
        "UIAccessibility.post(notification: .screenChanged, argument: target)",
        "",
    );
    let error = apply_to_source("Dialogs.swift", &missing, SeedSelection::All)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("skips-native-sheet-focus") && error.contains("found 0"),
        "{error}"
    );
}

#[test]
#[ignore = "requires the simulator prebuild and reads UIKit accessibility from a separate process"]
fn dialog_accessibility_follows_uikit_presentation() -> Result<()> {
    observe_dialogs(false)
}

#[test]
#[ignore = "requires the simulator prebuild and checks sheet dismissal through XCTest"]
fn sheet_dismissal_restores_editor_focus() -> Result<()> {
    observe_dialogs(true)
}

fn observe_dialogs(sheet_only: bool) -> Result<()> {
    assert!(
        std::env::var_os("EXACT_TEST_BOOTED_SIMULATOR").is_none(),
        "unset EXACT_TEST_BOOTED_SIMULATOR so the sheet probe owns its simulator"
    );
    let checkout = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(
        root(),
        checkout.canonicalize().unwrap(),
        "unset EXACT_TOOLCHAIN_ROOT so the sheet products come from this checkout"
    );
    // Direct Cargo invocations share both the app bundles and XCTest products.
    let derived = build::product_directory("dialog-xctest");
    std::fs::create_dir_all(&derived).map_err(|error| error.to_string())?;
    let lock = std::fs::File::options()
        .create(true)
        .append(true)
        .open(derived.join("observer.lock"))
        .map_err(|error| error.to_string())?;
    lock.lock().map_err(|error| error.to_string())?;
    build::prebuild(true)?;
    let fixture = root().join("apple/tool/tests/dialog_access");
    let mut products = vec![];
    for (name, file) in [
        ("dialog-access", "app.contract"),
        ("sheet-access", "sheet.contract"),
        ("nested-sheet-access", "nested.contract"),
    ] {
        if sheet_only && name != "sheet-access" {
            continue;
        }
        for development in [true, false] {
            products.push((
                name,
                development,
                build::build_app_from(
                    Options {
                        simulator: true,
                        development,
                        reference: false,
                    },
                    name,
                    &fixture.join(file),
                )?,
            ));
        }
    }
    let source = include_str!("dialog_access/sheet.contract");
    let focus = r#"focus("draft")"#;
    assert_eq!(source.matches(focus).count(), 1);
    let seeded = derived.join("wrong-editor");
    std::fs::create_dir_all(&seeded).map_err(|error| error.to_string())?;
    std::fs::copy(fixture.join("app.json"), seeded.join("app.json"))
        .map_err(|error| error.to_string())?;
    let contract = seeded.join("app.contract");
    std::fs::write(&contract, source.replace(focus, r#"focus("alternate")"#))
        .map_err(|error| error.to_string())?;
    let wrong_editor = build::build_app_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "sheet-wrong-editor",
        &contract,
    )?;
    let project = fixture.join("Observe.xcodeproj");
    // Other simulator rows can build their test bundles at the same time.
    let common = strings(&[
        "-project",
        project.to_str().unwrap(),
        "-scheme",
        "Observe",
        "-derivedDataPath",
        derived.to_str().unwrap(),
        "-jobs",
        "1",
        "-parallel-testing-enabled",
        "NO",
        "ARCHS=arm64",
        "CODE_SIGNING_ALLOWED=NO",
    ]);
    let mut command = common.clone();
    command.extend(strings(&[
        "-destination",
        "generic/platform=iOS Simulator",
        "-quiet",
        "build-for-testing",
    ]));
    run("xcodebuild", &command)?;

    let mut device =
        Simulator::named_for_automation(&format!("dialog-access-{}", std::process::id()))?;
    for (_, _, product) in &products {
        device.install(product)?;
    }
    device.install(&wrong_editor)?;
    let destination = format!("id={}", device.id);
    let mut command = common;
    let visits = [
        "testDevelopmentSheet",
        "testReleaseSheet",
        "testSheetFocusSeed",
        "testMisdirectedSheet",
    ];
    if sheet_only {
        command.extend(visits.map(|name| format!("-only-testing:Observe/Observe/{name}")));
    }
    command.extend(strings(&[
        "-destination",
        &destination,
        "test-without-building",
    ]));
    let mut failures = vec![];
    let mut refusal = None;
    match run("xcodebuild", &command) {
        Ok(report) => {
            for visit in visits {
                let prefix = format!("Test Case '-[Observe.Observe {visit}]' passed");
                if report
                    .lines()
                    .filter(|line| line.starts_with(&prefix))
                    .count()
                    != 1
                {
                    failures.push(format!("expected one passing XCTest for {visit}"));
                }
            }
            for line in report.lines().filter(|line| {
                line.contains("Test Case")
                    || line.contains("Executed ")
                    || line.contains("Sheet editors after dismissal")
            }) {
                eprintln!("{line}");
            }
        }
        Err(error) => failures.push(error.to_string()),
    }
    for (name, development, product) in products {
        let documents = match device.documents(&product) {
            Ok(directory) => directory,
            Err(error) => {
                failures.push(error.to_string());
                continue;
            }
        };
        let read = |witness: &str| -> Vec<Vec<String>> {
            let path = documents.join(format!("dialog-access-{witness}.json"));
            match std::fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => vec![],
                Err(error) => panic!("dialog accessibility witness {witness}: {error}"),
            }
        };
        let expect = |actual: &[Vec<String>], phase: &str, label: &str| {
            actual.iter().any(|row| {
                row.first().is_some_and(|first| first == phase)
                    && row.iter().any(|word| word == label)
            })
        };
        let (trace, wanted) = match name {
            "dialog-access" => ("unrelated", vec![("unrelated", "Visible sibling")]),
            "sheet-access" => ("sheet", vec![]),
            _ => (
                "nested",
                vec![
                    ("detached", "Visible sibling"),
                    ("show", "Outer sheet"),
                    ("show", "Inner sheet"),
                    ("close", "Open inner"),
                ],
            ),
        };
        let witness = read(trace);
        for (phase, label) in wanted {
            let matched = witness
                .iter()
                .filter(|row| expect(std::slice::from_ref(row), phase, label))
                .count();
            if matched != 1 {
                failures.push(format!(
                    "{name} development={development}: {matched} occurrences of {phase} {label:?} in {witness:?}"
                ));
            }
        }
        if name == "nested-sheet-access" {
            if !witness
                .iter()
                .any(|row| row.first().is_some_and(|kind| kind == "inner-cover"))
                || expect(&witness, "inner-cover", "Outer content")
            {
                failures.push(format!(
                    "the nested sheet left its presenter reachable: {witness:?}"
                ));
            }
            if development {
                let seeded = read("nested-seed");
                if !expect(&seeded, "inner-cover", "Outer content")
                    || !seeded
                        .iter()
                        .any(|row| row.first().is_some_and(|kind| kind == "detached"))
                    || expect(&seeded, "detached", "Visible sibling")
                {
                    failures.push(format!("the unscoped seed did not expose the parent and hide the background: {seeded:?}"));
                } else {
                    eprintln!("unscoped seed refused: inner sheet exposes its presenter and a detached sheet hides the background");
                }
            }
        }
        if name == "dialog-access" && development {
            let seeded = read("unrelated-seed");
            if !seeded
                .iter()
                .any(|row| row.first().is_some_and(|kind| kind == "unrelated"))
                || expect(&seeded, "unrelated", "Visible sibling")
            {
                failures.push(format!(
                    "the unscoped seed did not hide the unrelated background: {seeded:?}"
                ));
            } else {
                eprintln!("unscoped seed refused: a plain UIKit presentation hides the background");
            }
        }
        if name == "sheet-access" {
            if let Err(error) = dismissal_focus(&witness) {
                failures.push(format!(
                    "{name} development={development}: {error} in {witness:?}"
                ));
            }
            if !development {
                continue;
            }
            let seeded = read("no-focus");
            refusal = dismissal_focus(&seeded).err();
            if refusal != Some(SKIPPED_RETURN) {
                failures.push(format!(
                    "expected the fixture to record only the skipped close focus call: {seeded:?}"
                ));
            }
        }
    }
    if let Err(error) = device.delete() {
        failures.push(error.to_string());
    }
    if !failures.is_empty() {
        return Err(failures.join("\n").into());
    }
    let refusal = refusal.ok_or("the sheet focus seed did not run")?;
    eprintln!("seed refused: skips-native-sheet-focus :: {refusal}");
    eprintln!("seed refused: misdirects-sheet-editor-focus :: Alternate received the next digit after sheet dismissal");
    Ok(())
}
