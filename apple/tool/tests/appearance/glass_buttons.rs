use exact_apple_tool::simulator::{simctl, Simulator};
use exact_apple_tool::{root, run_swift, sdk_tool, strings, Result};
use std::fs;
use std::path::{Path, PathBuf};

fn compile_probe(
    sdk: &str,
    dir: &Path,
    seed: Option<(&str, &str)>,
    defines: &[&str],
    name: &str,
) -> Result<PathBuf> {
    let sub = dir.join(name);
    fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
    let out = sub.join(name);
    let mut args: Vec<String> = strings(&[
        "swiftc",
        "-parse-as-library",
        "-sdk",
        sdk,
        "-target",
        "arm64-apple-ios16.0-simulator",
        "-swift-version",
        "5",
    ]);
    for define in defines {
        args.push("-D".into());
        args.push((*define).into());
    }
    let mut matches = 0;
    for mut src in [
        root().join("apple/glass/GlassHost.swift"),
        root().join("apple/glass/ButtonConfiguration.swift"),
        root().join("apple/swift/Button.swift"),
        root().join("apple/swift/NativeAppearance.swift"),
    ] {
        if let Some((old, new)) = seed {
            let text = fs::read_to_string(&src).map_err(|e| e.to_string())?;
            if text.contains(old) {
                matches += text.matches(old).count();
                src = sub.join(src.file_name().unwrap());
                fs::write(&src, text.replacen(old, new, 1)).map_err(|e| e.to_string())?;
            }
        }
        args.push(src.display().to_string());
    }
    if seed.is_some() {
        assert_eq!(matches, 1, "expected one W1 seed anchor for {name}");
    }
    args.push(
        root()
            .join("apple/tool/tests/navigation/GlassButtonProbe.swift")
            .display()
            .to_string(),
    );
    args.push("-o".into());
    args.push(out.display().to_string());
    run_swift(&args, &sub)?;
    Ok(out)
}

#[test]
#[ignore = "exercises configured UIButton styling, WCAG contrast, and material hooks on an iOS simulator"]
fn configured_buttons_preserve_live_updates_disabled_contrast_and_legacy_title_guards() -> Result<()>
{
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;

    let full = ["APPEARANCE", "VISUAL_STYLE", "IMAGES", "BUTTON"];
    let no_visual = ["APPEARANCE", "IMAGES", "BUTTON"];
    let bin = compile_probe(&sdk, tmp.path(), None, &full, "glass_ok")?;
    let no_visual_bin = compile_probe(&sdk, tmp.path(), None, &no_visual, "glass_no_visual")?;

    let seeds = [
        (
            "no_handler_refresh",
            "if button.configurationUpdateHandler != nil { button.setNeedsUpdateConfiguration() }",
            "",
            "handler did not re-run on live configuration update",
        ),
        (
            "no_disabled_fill",
            "let keepFill = row.button_style == 4 || row.button_style == 8",
            "let keepFill = false",
            "disabled filled button lost fill",
        ),
        (
            "naive_srgb_luma",
            "let crossover: CGFloat = 0.179128784747792",
            "let crossover: CGFloat = 0.72",
            "initial light green chose non-black foreground on bright green",
        ),
        (
            "no_srgb_linearize",
            "return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)",
            "return c",
            "midtone #666666 must select white foreground via linear sRGB luminance",
        ),
        (
            "frozen_inherited_fill",
            "let fill = config.baseBackgroundColor",
            "let fill = config.baseBackgroundColor ?? button.tintColor",
            "ancestor tint flip left disabled filled button foreground undrawn",
        ),
        (
            "no_preinstall_material_lookup",
            "(session.snapshot?.row(id, .material) as ExactSceneMaterial?)?.button_style ?? 0 != 0",
            "false",
            "buttonFace must not overwrite legacy title before material configuration",
        ),
        (
            "no_legacy_title_clear",
            "if configuration == nil && title(for: .normal) != nil {\n      setTitle(nil, for: .normal)\n    }",
            "",
            "plain-to-configured transition kept stale legacy title",
        ),
        (
            "retire_without_entry_guard",
            "if entries[id] != nil { retire(id, restoringTo: hostView, on: session) }",
            "retire(id, restoringTo: hostView, on: session)",
            "Updated configuration was nil",
        ),
        (
            "no_configured_button_guard",
            "guard button.configuration == nil && !usesButtonMaterialStyle(self, id) else { return }",
            "if false { return }",
            "legacy title writes must leave configured buttons alone",
        ),
    ];

    let mut seed_bins = Vec::with_capacity(seeds.len());
    for (name, old, new, expected) in seeds {
        let built = compile_probe(&sdk, tmp.path(), Some((old, new)), &full, name)?;
        seed_bins.push((name, built, expected));
    }

    let mut sim = Simulator::named_for_automation("glass-button")?;
    let spawn =
        |path: &Path| -> Result<String> { simctl(&["spawn", &sim.id, path.to_str().unwrap()]) };

    let stdout = spawn(&bin)?;
    assert!(
        stdout.contains("GLASS_BUTTON_PROBE_PASSED"),
        "missing pass sentinel:\n{stdout}"
    );
    let no_visual_out = spawn(&no_visual_bin)?;
    assert!(
        no_visual_out.contains("GLASS_BUTTON_NO_VISUAL_STYLE_PASSED"),
        "missing no-VISUAL_STYLE pass sentinel:\n{no_visual_out}"
    );

    for (name, seed_bin, expected) in seed_bins {
        let err = spawn(&seed_bin)
            .expect_err(&format!("W1 seed `{name}` must fail"))
            .to_string();
        assert!(
            err.contains(expected),
            "W1 seed `{name}` failed with unexpected error (expected `{expected}`):\n{err}"
        );
    }
    sim.delete()
}
