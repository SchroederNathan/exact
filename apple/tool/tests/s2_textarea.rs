#![cfg(target_os = "macos")]

//! Run the UIKit field and textarea sources on the pinned simulator (LLP 1245.000 S2).
//! Only temporary copies of those sources carry the failing mutations.

use exact_apple_tool::{
    build::{scene_headers, TEXT_INPUT_ALIGNMENT, TEXT_INPUT_DIRECTION, TEXT_INPUT_HINTS},
    run_swift_in, sdk_tool,
    simulator::simctl_output,
    strings,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const WITNESS: &str = "textarea-collapses-bidi-selection";

#[path = "support/automation.rs"]
mod automation;

#[test]
fn failed_startup_and_assertions_keep_the_cleanup_error_and_retry_deletion() {
    automation::check_cleanup(
        textarea_shared_protocol_ime_readonly_and_w1_seeds_on_simulator_1245_s2,
    );
}

// Build one additional copy for all writer mutations. Every launch chooses one
// mutation, and the same copy with no mutation must pass the same checks as the clean build.
fn seeded_sources(
    dir: &Path,
    sources: &[PathBuf],
) -> (Vec<PathBuf>, BTreeMap<&'static str, String>) {
    let copies = dir.join("mutations");
    fs::create_dir(&copies).unwrap();
    let mut inputs = sources.to_vec();
    let mut cases = BTreeMap::new();
    let mut seed =
        |name: &'static str, file: &str, anchor: &str, replacement: &str, expected: &str| {
            let path = inputs.iter_mut().find(|path| path.ends_with(file)).unwrap();
            let text = fs::read_to_string(&*path).unwrap();
            assert_eq!(
                text.matches(anchor).count(),
                1,
                "ambiguous or missing {anchor}"
            );
            assert!(replacement.contains("$active"));
            let condition = format!("(CommandLine.arguments.last == \"{name}\")");
            let changed = text.replace(anchor, &replacement.replace("$active", &condition));
            *path = copies.join(file);
            fs::write(&*path, changed).unwrap();
            assert!(cases.insert(name, expected.to_owned()).is_none());
        };
    for (file, alignment, hints, editor) in [
        ("Links.swift", "alignment", "hints", "textarea"),
        ("Field.swift", "field-alignment", "field-hints", "field"),
    ] {
        seed(
            alignment,
            file,
            "textAlignment($0.alignment - 1)",
            "($active ? .left : textAlignment($0.alignment - 1))",
            &format!("{editor} lost its right alignment"),
        );
        seed(
            hints,
            file,
            "field_returnkey(r.returnkey)",
            "($active ? .default : field_returnkey(r.returnkey))",
            &format!("{editor} missed the Done return key"),
        );
    }
    seed(
        "direction",
        "Typography.swift",
        "return raw - 1 == SceneKernelDirection.rtl.rawValue",
        "return !$active && raw - 1 == SceneKernelDirection.rtl.rawValue",
        "textarea lost its RTL direction",
    );
    seed(
        "field-direction",
        "Field.swift",
        "switch writingDirection(id) {",
        "switch $active ? NSWritingDirection.leftToRight : writingDirection(id) {",
        "field lost its RTL direction",
    );
    for (name, file, view, failure) in [
        (
            "marked-direction",
            "Links.swift",
            "input",
            "textarea lost its RTL direction after echo",
        ),
        (
            "field-marked-direction",
            "Field.swift",
            "field",
            "field lost its RTL direction after echo",
        ),
    ] {
        let assignment = format!("case .rightToLeft: {view}.semanticContentAttribute = ");
        seed(
            name,
            file,
            &format!("{assignment}.forceRightToLeft"),
            &format!("{assignment}$active && {view}.markedTextRange != nil ? .forceLeftToRight : .forceRightToLeft"),
            failure,
        );
    }
    let marked_area = "let replacesDraft = !fieldCompletion(input, .assignment)";
    let marked_field = "let replacesDraft = !fieldCompletion(field, .assignment)";
    seed(
        "overwrite",
        "Field.swift",
        &format!("{marked_area}\n    if input.markedTextRange != nil {{"),
        &format!("{marked_area}\n    if !$active && input.markedTextRange != nil {{"),
        "scene assignment overwrote the textarea mark",
    );
    seed(
        "field-overwrite",
        "Field.swift",
        &format!("{marked_field}\n        if field.markedTextRange != nil {{"),
        &format!("{marked_field}\n        if !$active && field.markedTextRange != nil {{"),
        "scene assignment overwrote the single-line mark",
    );
    seed(
        WITNESS,
        "Field.swift",
        marked_area,
        &format!(
            "{marked_area}
            if $active && input.markedTextRange != nil {{
              (input as? UITextView)?.selectedRange.length = 0
            }}"
        ),
        "A😀אבגZ after echo expected UTF-16 selection {4, 1}, got {4, 0}",
    );
    seed(
        "field-selection",
        "Field.swift",
        marked_field,
        &format!(
            "{marked_field}
            if $active, field.markedTextRange != nil, let start = field.selectedTextRange?.start {{
              field.selectedTextRange = field.textRange(from: start, to: start)
            }}"
        ),
        "single-line selection changed after echo",
    );
    for (name, signature, expected) in [
        (
            "rewrite",
            "func writeTextInput(_ id: UInt32, _ input: TextInputView, _ live: String, _ value: String) {",
            "rewrote the mixed textarea value on commit",
        ),
        (
            "field-rewrite",
            "private func writeField(_ id: UInt32, _ field: UITextField, _ live: String, _ value: String) {",
            "rewrote the mixed single-line value on commit",
        ),
    ] {
        seed(
            name,
            "Field.swift",
            &format!("{signature}\n    guard live != value else {{ return }}"),
            &format!("{signature}\n    guard $active || live != value else {{ return }}"),
            expected,
        );
    }
    for (name, notify, expected) in [
        (
            "duplicate",
            "textInputDidChangeSelection(input)",
            "commit repeated the mixed textarea edit",
        ),
        (
            "field-duplicate",
            "textFieldDidChangeSelection(field)",
            "commit repeated the mixed single-line edit",
        ),
    ] {
        let end = format!("if !marked {{ {notify} }}\n      if repeated");
        seed(
            name,
            "Field.swift",
            &format!("{end} {{ return }}"),
            &format!("{end} && !$active {{ return }}"),
            expected,
        );
    }
    let area_commit = "if delivered?.utf8.elementsEqual(live.utf8) != false { writeTextInput(id, input, live, value) }";
    let field_commit = "guard delivered?.utf8.elementsEqual(live.utf8) != false else { return }\n    writeField(id, field, live, value)";
    seed(
        "caret",
        "Field.swift",
        area_commit,
        &format!(
            "{area_commit}
            if $active && live == value {{
              (input as? UITextView)?.selectedRange = NSRange(location: 0, length: 0)
            }}"
        ),
        "textarea commit expected caret {4, 0}, got {0, 0}",
    );
    seed(
        "field-caret",
        "Field.swift",
        field_commit,
        &format!(
            "{field_commit}
            if $active && live == value {{
              let start = field.beginningOfDocument
              field.selectedTextRange = field.textRange(from: start, to: start)
            }}"
        ),
        "single-line commit expected caret {4, 0}, got {0, 0}",
    );
    seed(
        "traits",
        "TextArea.swift",
        "area.sceneTraits = traits",
        "if $active { area.accessibilityTraits = traits } else { area.sceneTraits = traits }",
        "scene replaced native editor traits",
    );
    seed(
        "readonly",
        "TextArea.swift",
        "let canEdit = enabled && editable && !readonly",
        "let canEdit = enabled && editable && ($active || !readonly)",
        "readonly textarea must set UITextView.isEditable = false",
    );
    seed(
        "restyled",
        "GrowingTextArea.swift",
        "guard markedTextRange == nil else { return }",
        "guard $active || markedTextRange == nil else { return }",
        "restyled marked textarea text",
    );
    seed(
        "missed-style",
        "GrowingTextArea.swift",
        "if line != next {",
        "if line != next, !$active || next == nil {",
        "the next style pass missed the new line height",
    );
    (inputs, cases)
}

#[test]
#[ignore = "runs on a reserved iOS simulator in the textarea defect unit"]
fn textarea_shared_protocol_ime_readonly_and_w1_seeds_on_simulator_1245_s2() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let swift = manifest.join("../swift");
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let harness = manifest.join("tests/s2_textarea/Harness.swift");
    let (header, scene) = scene_headers(false, false, true, true, false, false);
    let bridge = dir.join("Scene.h");
    fs::write(&bridge, header).unwrap();
    fs::write(dir.join("Scene.swift"), scene).unwrap();
    let links = dir.join("Links.swift");
    let methods = [TEXT_INPUT_HINTS, TEXT_INPUT_ALIGNMENT, TEXT_INPUT_DIRECTION].concat();
    fs::write(
        &links,
        format!("import UIKit\nextension SessionView {{\n{methods}}}\n"),
    )
    .unwrap();
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let target = format!("{arch}-apple-ios16.0-simulator");
    let compile = |name: &str, canvas: bool, sources: &[PathBuf]| {
        let bin = dir.join(name);
        let mut args = strings(&[
            "swiftc",
            "-parse-as-library",
            "-whole-module-optimization",
            "-sdk",
            &sdk,
            "-target",
            &target,
            "-swift-version",
            "5",
            "-D",
            "FIELD",
            "-D",
            "NATIVE_HINTS",
            "-import-objc-header",
            bridge.to_str().unwrap(),
            "-D",
            "FIELD_POLICY",
            "-D",
            "FIELD_INPUT",
            "-D",
            "FIELD_CHANGE",
            "-D",
            "CAPTURED_SHOWN",
            "-D",
            "TEXT_STYLES",
            "-D",
            "TYPOGRAPHY",
        ]);
        if canvas {
            args.extend(strings(&["-D", "CANVAS_FIELD_EVENTS"]));
        }
        args.extend(sources.iter().map(|path| path.display().to_string()));
        args.extend([
            harness.display().to_string(),
            "-o".to_owned(),
            bin.display().to_string(),
        ]);
        run_swift_in(dir, &args, dir).unwrap();
        bin
    };
    let mut sources = [
        "Field.swift",
        "TextArea.swift",
        "InsetTextField.swift",
        "GrowingTextArea.swift",
        "Typography.swift",
        "TextStyle.swift",
    ]
    .map(|file| swift.join(file))
    .to_vec();
    sources.push(dir.join("Scene.swift"));
    sources.push(links);
    let unobserved = compile("unobserved", false, &sources);
    sources.push(swift.join("FieldEvents.swift"));
    let canvas = compile("canvas", true, &sources);
    let core = compile("core", false, &sources);
    let (inputs, seeds) = seeded_sources(dir, &sources);
    let mutated = compile("mutated", true, &inputs);

    let refused = automation::with_simulator("textarea", |sim| {
        let run = |bin: &Path, name: &str, seconds| {
            simctl_output(
                &["spawn", &sim.id, bin.to_str().unwrap(), name],
                Duration::from_secs(seconds),
            )
            .unwrap()
        };
        // The first UIKit process also waits for services starting after SpringBoard.
        for (bin, seconds) in [(&canvas, 120), (&core, 30), (&mutated, 30)] {
            let output = run(bin, "clean", seconds);
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success()
                    && stdout.lines().any(|line| line == "S2_TEXTAREA_SIM_PASSED"),
                "{}: {output:?}",
                bin.display()
            );
        }
        let refuse = |bin: &Path, name: &str, expected: &str| {
            let output = run(bin, name, 30);
            assert_eq!(output.status.code(), Some(2), "{name}: {output:?}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            let observed = stderr
                .lines()
                .find_map(|line| line.strip_prefix("FAIL: "))
                .unwrap_or_else(|| panic!("{name}: {output:?}"));
            assert_eq!(observed, expected, "{name}");
            eprintln!("{name} refused: {observed}");
            observed.to_owned()
        };
        refuse(
            &unobserved,
            "unobserved",
            "single-line field must deliver only the subscribed focus event",
        );
        let mut witness = None;
        for (name, expected) in seeds {
            let observed = refuse(&mutated, name, &expected);
            if name == WITNESS {
                witness = Some(observed);
            }
        }
        witness.unwrap()
    });
    eprintln!("seed refused: textarea-collapses-bidi-selection :: {refused}");
}
