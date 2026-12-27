use std::process::Command;

pub(super) fn text_comparison() -> &'static str {
    let text = include_str!("../../swift/Text.swift");
    &text[text.find("func macSameUTF8(").unwrap()..text.find("struct MacLabel:").unwrap()]
}

#[test]
fn accessibility_edits_and_composition_reach_the_field_once() {
    run(
        include_str!("fields.contract"),
        include_str!("FieldInput.swift"),
    );
}

#[test]
fn a_limit_cuts_every_edit_and_a_committed_composition() {
    let source = include_str!("fields.contract").replacen("input(", "input(maxlength=4, ", 1);
    run(&source, include_str!("FieldLength.swift"));
}

/// Run `script` with the field classes and the links of `contract`. The window stays off screen.
fn run(contract: &str, script: &str) {
    let fields = include_str!("../../swift/Field.swift");
    let part = |from: &str, to: &str| &fields[fields.find(from).unwrap()..fields.find(to).unwrap()];
    let plan = contract::compile(contract).unwrap();
    let config = exact_macos::MacosAppConfig::defaults_for("fields");
    let selected = exact_macos::build::select_for_plan(&plan, &config, true);
    let (_, links) = exact_macos::build::emit_links(&selected);
    let cells = &links[links.find("final class SceneTextFieldCell:").unwrap()..];
    let recipient = cells.find("final class SceneRecipientCell:").unwrap();
    // A plan without `maxlength` links stubs.
    let limit = match contract.contains("maxlength") {
        true => "@MainActor private enum MarkedEnds",
        false => "@inline(__always) func fittingText(",
    };
    let limit = links.find(limit).unwrap();
    let limit = &links[limit..links.find("typealias MacAreaView").unwrap()];
    let replacement = include_str!("../../swift/ReplaceText.swift");
    let replacement = &replacement[replacement.find("extension TextReplacement {").unwrap()..];
    let source = [
        part("import AppKit", "@MainActor func applyMacFieldBox"),
        part(
            "private let macAreaInset",
            "/// The height that the system's own field asks for",
        ),
        part(
            "private let macBareLight",
            "@MainActor final class MacFieldViews",
        ),
        "typealias MacLineCell = SceneTextFieldCell",
        part(
            "class SceneTextAreaView: NSTextView {",
            "final class SceneTextAreaScroll:",
        ),
        "final class SceneTextAreaScroll: NSScrollView {}",
        part(
            "final class SceneSecureTextField:",
            "extension SessionView {\n  // AppKit tests nextValidKeyView",
        ),
        &cells[..recipient + cells[recipient..].find("\n}\n").unwrap() + 3],
        text_comparison(),
        include_str!("../../swift/ActualSize.swift"),
        include_str!("../FieldSelectionStub.swift"),
        include_str!("../../swift/WritingSuggestionsStub.swift"),
        include_str!("../../swift/CompositionStartStub.swift"),
        include_str!("../../swift/Composition.swift")
            .split("extension SessionView")
            .next()
            .unwrap(),
        "typealias MacLimitedBase = SceneTextAreaView",
        limit,
        include_str!("../../../../apple/selection/TextReplacement.swift"),
        replacement,
        script,
    ]
    .join("\n");
    let output = Command::new("swift")
        .args(["-swift-version", "6", "-e", &source])
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
}
