use std::{fs, path::Path, process::Command};

/// Give the Swift probe a main bundle with a real named colour.
pub fn compile(dir: &Path, platform: &str, minimum: &str) {
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apple/tool/tests/fixtures/widget-bundle/ios/Widgets/Assets.xcassets");
    fs::write(
        dir.join("Info.plist"),
        r#"{ CFBundleIdentifier = "org.example.colours"; CFBundleExecutable = "probe"; }"#,
    )
    .unwrap();
    assert!(Command::new("xcrun")
        .args([
            "actool",
            "--platform",
            platform,
            "--minimum-deployment-target",
            minimum,
            "--compile"
        ])
        .arg(dir)
        .arg(catalog)
        .status()
        .unwrap()
        .success());
}
