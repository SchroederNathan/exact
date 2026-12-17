//! A separate XCTest process reads each native publication and taps its controls.
use exact_apple_tool::{
    build::{self, Options},
    root, run,
    simulator::Simulator,
    strings, Result,
};

const NO_DISMISSAL: &str = "sheet dismissal omitted the focus request for Open details";

fn dismissal_focus(events: &[Vec<String>]) -> std::result::Result<(), &'static str> {
    let mut phases = events.iter().filter(|row| {
        row.first()
            .is_some_and(|phase| matches!(phase.as_str(), "launch" | "show" | "close"))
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
        return Err("opening the sheet must focus Sheet details first");
    }
    let close = phases.next().ok_or(NO_DISMISSAL)?;
    if close.as_slice() != ["close", "Open details"] || phases.next().is_some() {
        return Err("expected one dismissal focus request targeting Open details");
    }
    Ok(())
}

#[test]
fn only_one_return_to_the_invoker_completes_a_sheet_visit() {
    let launch = vec!["launch".into()];
    let show = vec!["show".into(), "Sheet details".into()];
    let close = vec!["close".into(), "Open details".into()];
    let wrong = vec!["close".into(), "Sheet details".into()];
    let visit = [launch.clone(), show.clone(), close.clone()];
    assert_eq!(dismissal_focus(&visit), Ok(()));
    assert_eq!(dismissal_focus(&visit[..2]), Err(NO_DISMISSAL));
    for trace in [
        vec![],
        vec![launch.clone()],
        vec![show.clone(), close.clone()],
        vec![launch.clone(), close.clone(), show.clone()],
        vec![launch.clone(), show.clone(), wrong],
        vec![launch, show, close.clone(), close],
    ] {
        let error = dismissal_focus(&trace).unwrap_err();
        assert_ne!(error, NO_DISMISSAL, "{trace:?}");
    }
}

#[test]
#[ignore = "requires the simulator prebuild and reads UIKit accessibility from a separate process"]
fn dialog_accessibility_follows_uikit_presentation() -> Result<()> {
    assert!(
        std::env::var_os("EXACT_TEST_BOOTED_SIMULATOR").is_none(),
        "unset EXACT_TEST_BOOTED_SIMULATOR so the sheet probe owns its simulator"
    );
    let checkout = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(root(), checkout.canonicalize().unwrap());
    build::prebuild(true)?;
    let fixture = root().join("apple/tool/tests/dialog_access");
    let mut products = vec![];
    for (name, file) in [
        ("dialog-access", "app.contract"),
        ("sheet-access", "sheet.contract"),
        ("nested-sheet-access", "nested.contract"),
    ] {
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
    let project = fixture.join("Observe.xcodeproj");
    let derived = build::product_directory("dialog-xctest");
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
        let documents = device.documents(product)?;
        for trace in [
            "sheet",
            "no-focus",
            "nested",
            "nested-seed",
            "unrelated",
            "unrelated-seed",
        ] {
            let path = documents.join(format!("dialog-access-{trace}.json"));
            if let Err(error) = std::fs::remove_file(&path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(format!("clear {}: {error}", path.display()).into());
                }
            }
        }
    }
    let destination = format!("id={}", device.id);
    let mut command = common;
    command.extend(strings(&[
        "-destination",
        &destination,
        "test-without-building",
    ]));
    let mut failures = vec![];
    let mut refusal = None;
    match run("xcodebuild", &command) {
        Ok(report) => {
            for line in report
                .lines()
                .filter(|line| line.contains("Test Case") || line.contains("Executed "))
            {
                eprintln!("{line}");
            }
        }
        Err(error) => failures.push(error.to_string()),
    }
    for (name, development, product) in products {
        let documents = device.documents(&product)?;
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
            if refusal != Some(NO_DISMISSAL) {
                failures.push(format!(
                    "expected only the dismissal focus request to be missing: {seeded:?}"
                ));
            }
        }
    }
    device.delete()?;
    if !failures.is_empty() {
        return Err(failures.join("\n").into());
    }
    let refusal = refusal.ok_or("the sheet focus seed did not run")?;
    eprintln!("seed refused: skips-native-sheet-focus :: {refusal}");
    Ok(())
}
