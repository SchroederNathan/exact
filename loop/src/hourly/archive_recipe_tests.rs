//! The rows that build an optional Apple archive use the device recipe in their own directory.

use super::{
    super::{artifacts, artifacts::Guard, commands_in, unit_for, Dispatch, Tier},
    cargo_admission::published_wrapper,
};
use crate::{tests::Repo, units::Units};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[test]
fn scene_admission_builds_the_session_archive_in_its_private_target() {
    builds_its_archive_with_the_device_recipe(
        "apple-tool-scene-admission",
        "build:apple-session",
        "session",
    );
}

// The sign-in row builds the auth unit's archive as `delivery::build_archive` does: the device
// recipe through its wrapper snapshot, beside the row's products. Its `cache:apple-auth`
// reservation is what lets the row read the device recipe; without it the guard refuses.
#[test]
fn the_sign_in_row_builds_its_archive_with_the_device_recipe() {
    builds_its_archive_with_the_device_recipe(
        "apple-tool-sign-in-ignored",
        "cache:apple-auth",
        "auth",
    );
}

// The account-origin row builds its unit's archive the same way, under its own reservation.
#[test]
fn the_account_origin_row_builds_its_archive_with_the_device_recipe() {
    builds_its_archive_with_the_device_recipe(
        "apple-tool-account-origin-ignored",
        "cache:apple-account-origin",
        "account-origin",
    );
}

// The account Simulator row builds the same unit's archive under the same reservation.
#[test]
fn the_account_simulator_row_builds_its_archive_with_the_device_recipe() {
    builds_its_archive_with_the_device_recipe(
        "apple-account-simulator",
        "cache:apple-account-origin",
        "account-origin",
    );
}

/// Whether `row`, reserving `cache`, builds the opt-in unit `exact-apple-<name>` with the device
/// recipe in the compiler directory it owns, and is refused it without the reservation.
fn builds_its_archive_with_the_device_recipe(row: &str, cache: &str, name: &str) {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let units = Units::load(workspace, None).unwrap();
    let host = units.units.iter().find(|u| u.id == row).expect(row).hourly_host();
    let commands = commands_in(&units, host, Tier::All);
    let layout = Dispatch::new(workspace, &units, &commands);
    let i = commands.iter().position(|c| c.units.iter().any(|id| id == row)).expect(row);
    let declared_unit = unit_for(&units, &commands[i]).unwrap();
    assert!(declared_unit.exclusive.iter().any(|r| r == cache), "{row}");
    // The row owns a compiler directory, where `build_archive` builds the archive.
    assert!(layout.first_target(i).is_some(), "{row} owns no target");

    let repo = Repo::new();
    let root = repo.directory.path();
    repo.write("toolchain/device/release.toml", "[profile.release]\nopt-level = 1\n");
    let wrapper = published_wrapper(root);
    let published = repo.cache.path().join("published-remap-rustc");
    std::fs::write(&published, &wrapper).unwrap();
    let key = format!("{:x}", Sha256::digest(&wrapper));
    let invocation = format!(
        r#"directory="${{EXACT_HOURLY_PRIVATE_TARGET:-${{EXACT_HOURLY_PRODUCTS%/*}}}}/rust-{name}"; snapshot="$directory/remap-rustc-{key}"; mkdir -p "$directory" && rm -f "$snapshot" && cp '{published}' "$snapshot" && chmod 555 "$snapshot" && RUSTC_WRAPPER="$snapshot" RUSTC_WORKSPACE_WRAPPER= cargo rustc --help --locked -p exact-apple-{name} --release --lib --target aarch64-apple-ios-sim --crate-type staticlib --target-dir "$directory" --config toolchain/device/release.toml --message-format=json --config "build.build-dir=\"$directory/inputs-{key}\"" --config "build.rustc-wrapper=\"$snapshot\"""#,
        published = published.display(),
    );
    let mut failures = Vec::new();
    for reserved in [true, false] {
        let mut unit = declared_unit.clone();
        let mut resources = layout.jobs[i].exclusive.clone();
        if !reserved {
            // The row's own app builds under `build:apple-session`, which also admits the recipe.
            let kept = |r: &String| r != cache && r != "build:apple-session";
            unit.exclusive.retain(kept);
            resources.retain(kept);
        }
        let declared = unit.builds.is_some() && !artifacts::undeclared(&unit);
        let mut guard = Guard::new(root, repo.cache.path(), declared, 1).unwrap();
        if let Some(target) = &layout.first_target(i) {
            guard.own_target(&root.join("target/hourly").join(target));
        }
        guard.shared_build_directory = resources.iter().any(|r| r == "build-directory");
        guard.reserve_caches(Some(&unit), &resources);
        let output = guard.shell(&invocation, Instant::now() + Duration::from_secs(30)).unwrap();
        let held = if reserved {
            output.success
        } else {
            output.code == Some(125) && output.log.contains("private-target-override")
        };
        if !held {
            failures.push(format!("reserved {reserved}: {:?}\n{}", output.code, output.log));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
