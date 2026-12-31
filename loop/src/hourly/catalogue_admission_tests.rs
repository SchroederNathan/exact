use super::*;

#[test]
fn catalogue_release_config_follows_an_isolated_checkout_with_its_own_target() {
    let repo = Repo::new();
    let isolated = Repo::new();
    let checkout = isolated.directory.path().canonicalize().unwrap();
    let target = checkout.join("target");
    let release = "[profile.release]\nopt-level = 1\n";
    repo.write("toolchain/device/release.toml", release);
    isolated.write("apple/tool/release.toml", release);
    isolated.write("apple/tool/other.toml", release);
    let outside = checkout.join("outside-row");
    let redirect = format!("{release}\n[build]\nbuild-dir = {:?}\n", outside.display().to_string());
    let mut guard = Guard::new(repo.directory.path(), repo.cache.path(), true, 1).unwrap();
    guard.own_target(&repo.directory.path().join("target/hourly/catalogue"));
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut failures = Vec::new();
    published_wrapper(repo.directory.path());
    let (environment, wrapper) = device_snapshot(&checkout, &target.join("device-link-inputs"));
    for (native, config, contents, admitted) in [
        (1, "toolchain/device/release.toml", release, true),
        (1, "toolchain/device/release.toml", redirect.as_str(), false),
        (1, "apple/tool/release.toml", redirect.as_str(), false),
        (1, "apple/tool/other.toml", release, false),
        (0, "toolchain/device/release.toml", release, false),
    ] {
        isolated.write("toolchain/device/release.toml", contents);
        let output = guard
            .shell(
                &format!(
                    "cd '{}' && CARGO_TARGET_DIR='{}' EXACT_HOURLY_PRIVATE_TARGET='{}' \
                     EXACT_HOURLY_NATIVE_CACHE={native} {environment}cargo rustc --offline \
                     --release -p leaf --target-dir target/skelios/catalogue-build/device/key/rust \
                     --config {config} {wrapper}",
                    checkout.display(),
                    target.display(),
                    target.display(),
                ),
                deadline,
            )
            .unwrap();
        if if admitted {
            !output.success
        } else {
            output.code != Some(125) || !output.log.contains("private-target-override")
        } {
            failures.push(format!(
                "{native} {config} {contents:?}: exit {:?}, {}",
                output.code, output.log
            ));
        }
    }
    if outside.exists() {
        failures.push("release config redirected build output outside the row".into());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(target_os = "macos")]
#[test]
fn simulator_catalogue_and_controls_inherit_the_same_developer_directory() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    let developer = |row: &str| {
        let unit = units.units.iter().find(|u| u.id == row).expect(row);
        let mut guard = Guard::new(dir.path(), dir.path(), false, 1).unwrap();
        guard.catalogues(unit).unwrap();
        let output = guard.shell_command("printenv DEVELOPER_DIR").output().unwrap();
        assert!(output.status.success(), "{row} has no DEVELOPER_DIR");
        let path = String::from_utf8(output.stdout).unwrap();
        assert!(!path.trim().is_empty(), "{row}");
        path
    };
    let selected = developer("apple-tool-publish-simulator");
    for row in
        ["apple-native-control-sequences", "defects-ios-simulator", "apple-tool-publish-device"]
    {
        assert_eq!(developer(row), selected, "{row}");
    }
}
