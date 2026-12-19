//! Authored alpha, inherited pointer gates, disabled ink and content-position snapping.
#[path = "hourly/mod.rs"]
mod hourly;
#[path = "appearance/solid_direct_corner_radius.rs"]
mod solid_direct_corner_radius;
use exact_apple_tool::{
    build::{self, Options},
    root,
    simulator::Simulator,
    Result,
};
use std::{fs, path::PathBuf};

fn appearance_lease() -> Result<fs::File> {
    let directory = build::product_directory("appearance");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join("fixture.lock"))
        .map_err(|error| error.to_string())?;
    file.lock().map_err(|error| error.to_string())?;
    Ok(file)
}

// The shared fixture also runs on hosts that refuse scroll-snap-stop.
const PAGING_FIXTURE: &str = concat!(
    include_str!("../../../apps/apple-appearance/app.contract"),
    r#"      scroll width=100 height=40 flex-shrink=0 scroll-snap-type="x mandatory" overflow-x="auto" overflow-y="hidden":
        row width=500 height=40:
          for i in range(5) key=i:
            column width=100 height=40 flex-shrink=0 scroll-snap-align="start" scroll-snap-stop=(stage == 0 || (stage == 1 && (i == 1 || i == 3)) ? "always" : "normal")
"#
);

#[test]
fn appearance_fixture_retires_the_four_style_refusals() {
    for plan in [
        contract::compile_path(&root().join("apps/apple-appearance/app.contract")).unwrap(),
        contract::compile(PAGING_FIXTURE).unwrap(),
    ] {
        assert!(exact_apple_tool::selection::appearance_effects(&plan));
        assert!(exact_apple_tool::selection::style_refusals(&plan).is_empty());
    }
}
#[test]
#[ignore = "compares UIKit appearance and snap delegates on an owned simulator"]
fn authored_appearance_matches_native_controls_and_refuses_mutations() -> Result<()> {
    let _lease = appearance_lease()?;
    hourly::catalogue(true)?;
    let path = appearance_source(PAGING_FIXTURE)?;
    let cases = [
        ("control", ""),
        ("css-alpha", "stage 0 alpha"),
        ("css-alpha-hit", "stage 0 opacity changes hit testing"),
        ("css-pointer", "stage 0 parent pointer gate"),
        ("css-pointer-auto", "stage 0 auto restores interaction"),
        ("css-disabled-dims", "stage 0 disabled alpha"),
        (
            "css-disabled-requires-button",
            "stage 0 disabled control missing",
        ),
        ("css-snap", "stage 0 snap at"),
    ];
    let mut device = Simulator::named(&format!("native-appearance-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        for (development, flavor, cases) in [
            (false, "release", &cases[..1]),
            (true, "development", &cases[..]),
        ] {
            let product = build::build_app_from(
                Options {
                    simulator: true,
                    development,
                    reference: false,
                },
                "apple-appearance",
                &path,
            )?;
            device.install(&product)?;
            for &(seed, expected) in cases {
                let path = device.documents(&product)?.join("appearance.json");
                let _ = fs::remove_file(path);
                let pid =
                    device.start(&product, &["--appearance-suite", "--applier-seed", seed])?;
                let row = device.tree(&product, "appearance.json", pid);
                device.stop(pid)?;
                let row = row?;
                let failures = row["failures"].as_array().ok_or("missing failures")?;
                eprintln!(
                    "{flavor} {seed}: {} comparisons; {} refusals: {failures:?}",
                    row["comparisons"],
                    failures.len()
                );
                if seed == "css-snap" {
                    for destination in [100, 300] {
                        let wrong = format!("stage 0 page at {destination}.0 expected 200.0");
                        assert!(failures.iter().any(|failure| failure == &wrong), "{row}");
                    }
                }
                if expected.is_empty() {
                    assert_eq!(row["comparisons"], 141, "{row}");
                    assert!(failures.is_empty(), "{row}");
                } else {
                    assert!(
                        failures
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .any(|failure| failure.starts_with(expected)),
                        "{seed} escaped {row}"
                    );
                }
            }
        }
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "reads the final interaction gates of a styled UIKit hover product"]
fn styled_labels_keep_their_hover_gate() -> Result<()> {
    let _lease = appearance_lease()?;
    hourly::catalogue(true)?;
    let path = styled_hover_source()?;
    let mut products = Vec::new();
    for development in [false, true] {
        products.push((
            development,
            build::build_app_from(
                Options {
                    simulator: true,
                    development,
                    reference: false,
                },
                "apple-appearance",
                &path,
            )?,
        ));
    }
    let mut simulator =
        Simulator::named_for_automation(&format!("styled-hover-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        for (development, product) in products {
            let seeds = if development {
                &["control", "style-drops-hover-label"][..]
            } else {
                &["control"][..]
            };
            simulator.install(&product)?;
            for seed in seeds {
                let arguments = [
                    "--appearance-suite",
                    "--appearance-hover",
                    "--applier-seed",
                    seed,
                ];
                let _ = fs::remove_file(simulator.documents(&product)?.join("appearance.json"));
                let pid = simulator.start(&product, &arguments)?;
                let row = simulator.tree(&product, "appearance.json", pid);
                simulator.stop(pid)?;
                let row = row?;
                assert_eq!(row["comparisons"], 4, "{row}");
                let expected = if *seed == "control" {
                    serde_json::json!([])
                } else {
                    serde_json::json!(["stage 0 Enabled hover"])
                };
                assert_eq!(row["failures"], expected, "{development} {seed}");
            }
        }
        Ok(())
    })();
    let deleted = simulator.delete();
    result?;
    deleted
}

#[test]
#[ignore = "checks the UIKit hit target over a Tier-2 button label"]
fn glyph_text_passes_hits_to_its_button_with_hover_and_visual_style() -> Result<()> {
    let _lease = appearance_lease()?;
    let path = appearance_source(include_str!("appearance/hover-button.contract"))?;
    let product = build::build_app_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "apple-appearance",
        &path,
    )?;
    let mut device =
        Simulator::named_for_automation(&format!("hover-button-{}", std::process::id()))?;
    device.install(&product)?;
    for (seed, expected) in [
        ("control", serde_json::json!([])),
        ("touching-labels", serde_json::json!(["stage 0 button hit"])),
    ] {
        let _ = fs::remove_file(device.documents(&product)?.join("appearance.json"));
        let pid = device.start(
            &product,
            &[
                "--appearance-suite",
                "--hover-button",
                "--applier-seed",
                seed,
            ],
        )?;
        let row = device.tree(&product, "appearance.json", pid)?;
        device.stop(pid)?;
        assert_eq!(row["comparisons"], 3, "{seed}: {row}");
        assert_eq!(row["failures"], expected, "{seed}: {row}");
    }
    device.delete()
}

fn styled_hover_source() -> Result<PathBuf> {
    appearance_source(include_str!("appearance/hover.contract"))
}

fn appearance_source(fixture: &str) -> Result<PathBuf> {
    let source = root().join("target/lane/appearance");
    fs::create_dir_all(&source).map_err(|error| error.to_string())?;
    fs::copy(
        root().join("apps/apple-appearance/app.json"),
        source.join("app.json"),
    )
    .map_err(|error| error.to_string())?;
    let path = source.join("app.contract");
    fs::write(&path, fixture).map_err(|error| error.to_string())?;
    Ok(path)
}

#[path = "appearance/gesture.rs"]
mod gesture;

#[path = "appearance/paint.rs"]
mod paint;

#[path = "appearance/glass_buttons.rs"]
mod glass_buttons;

#[test]
#[ignore = "exercises SceneContent hitTest on navigation routes and modal sheets on an iOS simulator"]
fn scene_content_hit_testing_on_routes_and_sheets() -> Result<()> {
    let dir = root()
        .join("target/scene-content-hit-probe")
        .join(format!("{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let bundle = dir.join("HitProbe.app");
    fs::create_dir_all(&bundle).map_err(|e| e.to_string())?;
    fs::write(dir.join("Scene.h"), exact_scene::ADMISSION_HEADERS[0].0)
        .map_err(|e| e.to_string())?;
    fs::write(dir.join("Scene.swift"), exact_scene::ADMISSION_HEADERS[0].1)
        .map_err(|e| e.to_string())?;

    let bridge_h = r#"#include <stddef.h>
#include <stdint.h>
#include "Scene.h"
const uint8_t *exact_snapshot_side_text(const void *s, uint32_t t, uint64_t k, size_t *n);
"#;
    let stubs_c = r#"#include "HitProbe.h"
const uint8_t *exact_snapshot_side_text(const void *s, uint32_t t, uint64_t k, size_t *n) {
    (void)s; (void)t; (void)k; *n = 0; return (const uint8_t *)"";
}
"#;
    let id = "org.exact.scene-content-hit-probe".to_string();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>HitProbe</string>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleName</key><string>HitProbe</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>MinimumOSVersion</key><string>16.0</string><key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict>
  <key>UIApplicationSupportsMultipleScenes</key><false/>
  <key>UISceneConfigurations</key><dict>
    <key>UIWindowSceneSessionRoleApplication</key><array><dict>
      <key>UISceneConfigurationName</key><string>Exact</string>
      <key>UISceneClassName</key><string>UIWindowScene</string>
      <key>UISceneDelegateClassName</key><string>HitProbe.SceneDelegate</string>
    </dict></array>
  </dict>
</dict>
</dict></plist>"#
    );
    fs::write(bundle.join("Info.plist"), plist).map_err(|e| e.to_string())?;
    fs::write(dir.join("HitProbe.h"), bridge_h).map_err(|e| e.to_string())?;
    fs::write(dir.join("stubs.c"), stubs_c).map_err(|e| e.to_string())?;

    let probe_swift = include_str!("appearance/HitProbe.swift");
    let probe_swift = probe_swift.replace("// Gesture input", &gesture::swift());
    fs::write(dir.join("Probe.swift"), probe_swift).map_err(|e| e.to_string())?;

    let sdk = exact_apple_tool::sdk_tool(
        "xcrun",
        &exact_apple_tool::strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = "arm64-apple-ios16.0-simulator";
    let stub_obj = dir.join("stubs.o");
    exact_apple_tool::run(
        "xcrun",
        &[
            "clang".into(),
            "-isysroot".into(),
            sdk.clone(),
            "-target".into(),
            triple.into(),
            "-c".into(),
            dir.join("stubs.c").display().to_string(),
            "-I".into(),
            dir.display().to_string(),
            "-o".into(),
            stub_obj.display().to_string(),
        ],
    )?;

    let executable = bundle.join("HitProbe");
    exact_apple_tool::run_swift(
        &[
            "swiftc".into(),
            "-parse-as-library".into(),
            "-sdk".into(),
            sdk,
            "-target".into(),
            triple.into(),
            "-swift-version".into(),
            "5".into(),
            "-module-name".into(),
            "HitProbe".into(),
            "-D".into(),
            "NAVIGATION".into(),
            "-D".into(),
            "ALERTS".into(),
            "-D".into(),
            "APPEARANCE".into(),
            "-D".into(),
            "VISUAL_STYLE".into(),
            "-D".into(),
            "HOVER".into(),
            "-D".into(),
            "BUTTON".into(),
            "-D".into(),
            "HREFS".into(),
            "-D".into(),
            "FIELD".into(),
            "-D".into(),
            "SCROLL".into(),
            "-import-objc-header".into(),
            dir.join("HitProbe.h").display().to_string(),
            dir.join("Scene.swift").display().to_string(),
            root().join("apple/swift/App.swift").display().to_string(),
            root()
                .join("apple/swift/NoTestIdentifiers.swift")
                .display()
                .to_string(),
            root()
                .join("apple/swift/ScrollTouch.swift")
                .display()
                .to_string(),
            root()
                .join("apple/swift/ScrollButton.swift")
                .display()
                .to_string(),
            root()
                .join("apple/selection/SelectableParagraph.swift")
                .display()
                .to_string(),
            root().join("apple/swift/Style.swift").display().to_string(),
            root()
                .join("apple/gradient/NativeGradient.swift")
                .display()
                .to_string(),
            root()
                .join("apple/gradient/UIKitGradient.swift")
                .display()
                .to_string(),
            root()
                .join("apple/swift/NativeAppearance.swift")
                .display()
                .to_string(),
            root().join("apple/swift/Hover.swift").display().to_string(),
            root()
                .join("apple/swift/ButtonCaption.swift")
                .display()
                .to_string(),
            root()
                .join("apple/swift/Button.swift")
                .display()
                .to_string(),
            root().join("apple/swift/Href.swift").display().to_string(),
            root()
                .join("apple/transform/TransitionTiming.swift")
                .display()
                .to_string(),
            root()
                .join("apple/transform/TransformHost.swift")
                .display()
                .to_string(),
            root()
                .join("apple/transform/LayoutPan.swift")
                .display()
                .to_string(),
            root()
                .join("apple/swift/GestureScroll.swift")
                .display()
                .to_string(),
            root()
                .join("apple/tool/tests/appearance/TransitionChoices.swift")
                .display()
                .to_string(),
            dir.join("Probe.swift").display().to_string(),
            stub_obj.display().to_string(),
            "-o".into(),
            executable.display().to_string(),
        ],
        &dir,
    )?;
    exact_apple_tool::run(
        "/usr/bin/codesign",
        &[
            "--force".into(),
            "--sign".into(),
            "-".into(),
            bundle.display().to_string(),
        ],
    )?;

    let product = build::Product {
        bundle: bundle.clone(),
        executable,
        identifier: id,
        executable_bytes: 0,
        bundle_bytes: 0,
        ledger: Default::default(),
    };
    let mut device = Simulator::named(&format!("hit-probe-{}", std::process::id()))?;
    let outcome = (|| -> Result<()> {
        device.install(&product)?;
        for (arguments, expected) in [
            (&[][..], serde_json::json!([])),
            (
                &["--stale-gradient"][..],
                serde_json::json!(["the gradient reversed or missed the box"]),
            ),
            (
                &["--unsnapped-gradient"][..],
                serde_json::json!(["a stop change lost the pixel-aligned gradient frame"]),
            ),
            (
                &["--flush-gesture"][..],
                serde_json::json!(["gesture drew before the rest of the frame"]),
            ),
            (
                &["--start-transform-early"][..],
                serde_json::json!(["translation ran before the first commit"]),
            ),
            (
                &["--omit-fade-shadow"][..],
                serde_json::json!(["the outer shadows did not follow the highlight opacity"]),
            ),
            (
                &["--omit-translation-shadow"][..],
                serde_json::json!(["translation missed the shadow"]),
            ),
            (
                &["--omit-gesture-shadow"][..],
                serde_json::json!(["outer shadow missed the first gesture sample"]),
            ),
            (
                &["--scroll-surface-occludes"][..],
                serde_json::json!(["front scroller hides overflowing control behind it"]),
            ),
            (
                &["--unconditional-label-gate"][..],
                serde_json::json!([
                    "plain label with edit menu lost touch hit",
                    "plain label with context menu lost touch hit",
                ]),
            ),
        ] {
            let _ = fs::remove_file(device.documents(&product)?.join("result.json"));
            let pid = device.start(&product, arguments)?;
            let record = device.tree(&product, "result.json", pid);
            device.stop(pid)?;
            let record = record?;
            assert_eq!(record["failures"], expected, "{arguments:?}");
            eprintln!(
                "SceneContent hit-testing {arguments:?}: {}",
                record["failures"]
            );
        }
        Ok(())
    })();
    let deleted = device.delete();
    let _ = fs::remove_dir_all(&dir);
    outcome?;
    deleted
}
