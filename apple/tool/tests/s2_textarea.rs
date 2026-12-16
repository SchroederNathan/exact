#![cfg(target_os = "macos")]

//! Run the UIKit field and textarea sources on the pinned simulator (LLP 1245.000 S2).
//! Only temporary copies of those sources carry the failing mutations.

use exact_apple_tool::{
    build::{TEXT_INPUT_ALIGNMENT, TEXT_INPUT_DIRECTION},
    run_swift_in, sdk_tool,
    simulator::{simctl_output, Simulator},
    strings,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

fn mutate(source: &str, anchor: &str, replacement: &str) -> String {
    assert_eq!(
        source.matches(anchor).count(),
        1,
        "ambiguous or missing {anchor}"
    );
    source.replace(anchor, replacement)
}

#[test]
#[ignore = "runs on a reserved iOS simulator in the textarea defect unit"]
fn textarea_shared_protocol_ime_readonly_and_w1_seeds_on_simulator_1245_s2() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let swift = manifest.join("../swift");
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let harness = manifest.join("tests/s2_textarea/Harness.swift");
    let links = dir.join("Links.swift");
    fs::write(
        &links,
        format!("import UIKit\nextension SessionView {{\n{TEXT_INPUT_ALIGNMENT}{TEXT_INPUT_DIRECTION}}}\n"),
    ).unwrap();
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
    sources.push(links);
    let unobserved = compile("unobserved", false, &sources);
    sources.push(swift.join("FieldEvents.swift"));
    let canvas = compile("canvas", true, &sources);
    let core = compile("core", false, &sources);
    let seed = |name: &str, file: &str, anchor: &str, replacement: &str| {
        let mut inputs = sources.clone();
        let source = inputs.iter_mut().find(|path| path.ends_with(file)).unwrap();
        let text = fs::read_to_string(&*source).unwrap();
        *source = dir.join(format!("{name}-{file}"));
        fs::write(&*source, mutate(&text, anchor, replacement)).unwrap();
        compile(name, true, &inputs)
    };
    let marked_area = "let replacesDraft = !fieldCompletion(input, .assignment)\n    if input.markedTextRange != nil {";
    let marked_field = "let replacesDraft = !fieldCompletion(field, .assignment)\n        if field.markedTextRange != nil {";
    let overwritten = seed(
        "overwrite",
        "Field.swift",
        marked_area,
        "let replacesDraft = !fieldCompletion(input, .assignment)\n    if false {",
    );
    let seeds = [
        (
            seed(
                "field-overwrite", "Field.swift", marked_field,
                "let replacesDraft = !fieldCompletion(field, .assignment)\n        if false {",
            ),
            "scene assignment overwrote the single-line mark",
        ),
        (
            seed(
                "direction", "Typography.swift",
                "return raw - 1 == SceneKernelDirection.rtl.rawValue ? .rightToLeft : .leftToRight",
                "return .leftToRight",
            ),
            "textarea lost its RTL direction",
        ),
        (
            seed(
                "marked-direction", "Links.swift",
                "case .rightToLeft: input.semanticContentAttribute = .forceRightToLeft",
                "case .rightToLeft: input.semanticContentAttribute = input.markedTextRange == nil ? .forceRightToLeft : .forceLeftToRight",
            ),
            "textarea lost its RTL direction after echo",
        ),
        (
            seed(
                "field-marked-direction", "Field.swift",
                "case .rightToLeft: field.semanticContentAttribute = .forceRightToLeft",
                "case .rightToLeft: field.semanticContentAttribute = field.markedTextRange == nil ? .forceRightToLeft : .forceLeftToRight",
            ),
            "field lost its RTL direction after echo",
        ),
        (
            seed(
                "field-direction", "Field.swift",
                "case .rightToLeft: field.semanticContentAttribute = .forceRightToLeft",
                "case .rightToLeft: field.semanticContentAttribute = .forceLeftToRight",
            ),
            "field lost its RTL direction",
        ),
        (
            seed(
                "rewrite", "Field.swift",
                "func writeTextInput(_ id: UInt32, _ input: TextInputView, _ live: String, _ value: String) {\n    guard live != value else { return }",
                "func writeTextInput(_ id: UInt32, _ input: TextInputView, _ live: String, _ value: String) {",
            ),
            "rewrote the mixed textarea value on commit",
        ),
        (
            seed(
                "field-rewrite", "Field.swift",
                "private func writeField(_ id: UInt32, _ field: UITextField, _ live: String, _ value: String) {\n    guard live != value else { return }",
                "private func writeField(_ id: UInt32, _ field: UITextField, _ live: String, _ value: String) {",
            ),
            "rewrote the mixed single-line value on commit",
        ),
        (
            unobserved,
            "single-line field must deliver only the subscribed focus event",
        ),
        (
            seed("traits", "TextArea.swift", "area.sceneTraits = traits", "area.accessibilityTraits = traits"),
            "scene replaced native editor traits",
        ),
        (
            seed(
                "readonly", "TextArea.swift",
                "let canEdit = enabled && editable && !readonly",
                "let canEdit = enabled && editable",
            ),
            "readonly textarea must set UITextView.isEditable = false",
        ),
        (
            seed("restyled", "GrowingTextArea.swift", "guard markedTextRange == nil else { return }", ""),
            "restyled marked textarea text",
        ),
        (
            seed(
                "missed-style", "GrowingTextArea.swift",
                "if line != next {", "if line != next, next == nil {",
            ),
            "the next style pass missed the new line height",
        ),
        (
            seed(
                "caret", "Field.swift",
                "if delivered?.utf8.elementsEqual(live.utf8) != false { writeTextInput(id, input, live, value) }",
                "if delivered?.utf8.elementsEqual(live.utf8) != false { writeTextInput(id, input, live, value) }\n    if live == value { (input as? UITextView)?.selectedRange = NSRange(location: 0, length: 0) }",
            ),
            "textarea commit expected caret {4, 0}, got {0, 0}",
        ),
        (
            seed(
                "field-caret", "Field.swift",
                "guard delivered?.utf8.elementsEqual(live.utf8) != false else { return }\n    writeField(id, field, live, value)",
                "guard delivered?.utf8.elementsEqual(live.utf8) != false else { return }\n    writeField(id, field, live, value)\n    if live == value { field.selectedTextRange = field.textRange(from: field.beginningOfDocument, to: field.beginningOfDocument) }",
            ),
            "single-line commit expected caret {4, 0}, got {0, 0}",
        ),
        (
            seed("selection", "Field.swift", marked_area,
                &format!("{marked_area}\n      (input as? UITextView)?.selectedRange.length = 0")),
            "bidi selection after echo expected {4, 1}, got {4, 0}",
        ),
        (
            seed("field-selection", "Field.swift", marked_field,
                &format!("{marked_field}\n          if let start = field.selectedTextRange?.start {{\n            field.selectedTextRange = field.textRange(from: start, to: start)\n          }}")),
            "single-line selection changed after echo",
        ),
        (
            seed(
                "field-duplicate", "Field.swift",
                "if !marked { textFieldDidChangeSelection(field) }\n      if repeated { return }",
                "if !marked { textFieldDidChangeSelection(field) }",
            ),
            "commit repeated the mixed single-line edit",
        ),
    ];
    let duplicate = seed(
        "duplicate",
        "Field.swift",
        "if !marked { textInputDidChangeSelection(input) }\n      if repeated { return }",
        "if !marked { textInputDidChangeSelection(input) }",
    );

    let mut sim =
        Simulator::named_for_automation(&format!("textarea-{}", std::process::id())).unwrap();
    let run = |bin: &Path, seconds| {
        simctl_output(
            &["spawn", &sim.id, bin.to_str().unwrap()],
            Duration::from_secs(seconds),
        )
        .unwrap()
    };
    // The first UIKit process also waits for services starting after SpringBoard.
    for (bin, seconds) in [(canvas, 120), (core, 30)] {
        let output = run(&bin, seconds);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.lines().any(|line| line == "S2_TEXTAREA_SIM_PASSED"),
            "{}: {output:?}",
            bin.display()
        );
    }
    let refusal = |bin: &Path| {
        let output = run(bin, 30);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}: {output:?}",
            bin.display()
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        stderr
            .lines()
            .find_map(|line| line.strip_prefix("FAIL: "))
            .unwrap_or_else(|| panic!("{}: {output:?}", bin.display()))
            .to_owned()
    };
    let ime_failure = refusal(&overwritten);
    assert!(
        ime_failure.starts_with("IME markedTextRange != nil MUST block engine overwrite"),
        "{ime_failure}"
    );
    for (bin, expected) in seeds {
        let observed = refusal(&bin);
        assert_eq!(observed, expected, "{}", bin.display());
        eprintln!(
            "{} refused: {observed}",
            bin.file_name().unwrap().to_string_lossy()
        );
    }
    let reason = refusal(&duplicate);
    assert_eq!(reason, "commit repeated the mixed textarea edit");
    sim.delete().unwrap();
    eprintln!("seed refused: textarea-repeats-bidi-commit :: {reason}");
}
