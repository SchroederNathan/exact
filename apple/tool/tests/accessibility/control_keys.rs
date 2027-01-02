use super::*;

#[test]
fn control_commands_wait_for_their_own_decision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let commands = include_str!("../../../keyboard/ControlFocus.swift");
    let start = commands.find("  func activationKeys(").unwrap();
    let end = commands
        .find("  override var preferredFocusEnvironments")
        .unwrap();
    let fields = include_str!("../../../keyboard/FieldKeys.swift");
    let held = &fields[..fields.find("// Observe one hardware press").unwrap()];
    let receive = &fields[fields.find("extension SessionView {").unwrap()
        ..fields.find("private func postControlKey").unwrap()];
    let source = dir.path().join("Commands.swift");
    fs::write(
        &source,
        format!(
            "{held}\n{receive}\nextension SessionView {{\n{}\n}}",
            &commands[start..end]
        ),
    )?;
    let bin = dir.path().join("keys");
    let probe = root().join("apple/tool/tests/accessibility/KeyDecisions.swift");
    let keys = root().join("apple/keyboard/ControlKey.swift");
    run(
        "xcrun",
        &strings(&[
            "swiftc",
            "-parse-as-library",
            "-module-alias",
            "UIKit=Foundation",
            source.to_str().unwrap(),
            keys.to_str().unwrap(),
            probe.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]),
    )?;
    run(bin.to_str().unwrap(), &[])?;
    Ok(())
}

#[test]
#[ignore = "sends the browser's keys to virtual lists on a dedicated iPad"]
fn window_keys_on_ipad() -> Result<()> {
    let cases = root().join("engine/core-engine/tests/contract/window-keys");
    let keys = fs::read_to_string(cases.with_extension("txt"))?;
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "window-keys",
        &cases.with_extension("contract"),
    )?;
    let mut device = Simulator::pad("f3-keyed-widgets-nested")?;
    device.install(&product)?;
    let report = device.launch_once(
        &product,
        "accessibility.json",
        &["--accessibility-suite", "--keyboard-focus", &keys],
    )?;
    device.delete()?;
    eprintln!("{report}");
    assert_eq!(report["failures"], serde_json::json!([]));
    assert_eq!(
        report["steps"].as_array().unwrap().len(),
        keys.lines().count()
    );
    Ok(())
}
