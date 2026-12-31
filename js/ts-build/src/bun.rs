//! The options of `bun build` that every form of a bundle shares.
use crate::BuildError;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Bundles in `stage` for the web, without the settings of the directories above it.
pub(crate) fn build(
    bun: &Path,
    stage: &Path,
    defines: impl IntoIterator<Item = String>,
) -> Result<Command, BuildError> {
    // A parent tsconfig would change resolution and the semantics of class fields.
    fs::write(stage.join("tsconfig.json"), "{}")?;
    let mut command = Command::new(bun);
    command.current_dir(stage).args([
        "build",
        "--tsconfig-override=tsconfig.json",
        "--no-macros",
        "--env=disable",
        "--target=browser",
        "--format=esm",
    ]);
    for define in defines {
        let define = define.trim_start_matches("--define:");
        command.args(["--define", define]);
    }
    Ok(command)
}

/// The bundle without the line that Bun adds when it also writes a map. A page has the same bytes
/// with and without a map.
pub(crate) fn without_debug_id(bundle: &str) -> &str {
    match bundle.rsplit_once("\n//# debugId=") {
        Some((text, id)) if id.trim_end().bytes().all(|b| b.is_ascii_hexdigit()) => text,
        _ => bundle,
    }
}
