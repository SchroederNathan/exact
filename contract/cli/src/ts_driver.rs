use crate::{sources::name_error, CompileError};
use contract_syntax::Span;
use std::path::PathBuf;

/// The folder that holds the TypeScript tools.
fn directory() -> PathBuf {
    std::env::var_os("EXACT_TS_TOOLS_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let cache = std::env::var_os("XDG_CACHE_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .or_else(|| std::env::var_os("USERPROFILE"))
                        .map(|home| PathBuf::from(home).join(".cache"))
                })?;
            Some(cache.join("exact/ts-tools"))
        })
        .unwrap_or_else(|| "<directory>".into())
}

/// The message for an installed program of another build, which is almost always an older one.
pub(crate) fn outdated() -> String {
    format!(
        "The installed exact-ts-build does not match this build of Exact and cannot compile this app.ts. Run this from the clone: cargo install --locked --force --path js/ts-build --root \"{}\"",
        directory().display()
    )
}

/// The program that compiles an app's `app.ts` to bytecode, or the command that installs it.
pub fn ts_driver() -> Result<PathBuf, CompileError> {
    let directory = directory();
    directory
        .join("bin/exact-ts-build")
        .with_extension(std::env::consts::EXE_EXTENSION)
        .canonicalize()
        .ok()
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            name_error(
                "contract-ts-tools-missing",
                format!(
                    "This build compiles app.ts with exact-ts-build, which is not installed. Run this from the clone: cargo install --locked --path js/ts-build --root \"{}\"",
                    directory.display()
                ),
                Span::default(),
            )
        })
}
