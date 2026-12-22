//! The Apple developer directory that `xcrun` selects, found without starting a developer tool.
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const XCODE: &str = "/Applications/Xcode.app";

/// What chose the developer directory. A non-empty `DEVELOPER_DIR` overrides
/// the `xcode-select` choice, as it does for `xcrun`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Environment,
    XcodeSelect,
    Default,
}

pub fn selected() -> (PathBuf, Source) {
    select(
        std::env::var_os("DEVELOPER_DIR"),
        Path::new("/var/db/xcode_select_link"),
    )
}

fn select(variable: Option<OsString>, link: &Path) -> (PathBuf, Source) {
    match variable.filter(|dir| !dir.is_empty()) {
        Some(dir) => (dir.into(), Source::Environment),
        None if link.is_symlink() => (link.into(), Source::XcodeSelect),
        None => (XCODE.into(), Source::Default),
    }
}

/// Names the xcode-select link by its target, as `xcode-select -p` does.
pub fn shown(dir: PathBuf, source: Source) -> PathBuf {
    match source {
        Source::XcodeSelect => std::fs::read_link(&dir).unwrap_or(dir),
        _ => dir,
    }
}

/// The directory that holds `Platforms` and `Toolchains`. A selection can also
/// name the Xcode bundle around it (xcode-select(1), ENVIRONMENT).
fn contents(dir: PathBuf) -> PathBuf {
    let inner = dir.join("Contents/Developer");
    if inner.is_dir() {
        inner
    } else {
        dir
    }
}

/// The compilers and SDK record that identify an Xcode for Mac builds. Command
/// Line Tools has another layout, so none of these files exist there.
pub fn mac_tools(dir: PathBuf) -> [PathBuf; 4] {
    let developer = contents(dir);
    [
        "Toolchains/XcodeDefault.xctoolchain/usr/bin/swiftc",
        "Toolchains/XcodeDefault.xctoolchain/usr/bin/swift-frontend",
        "Toolchains/XcodeDefault.xctoolchain/usr/bin/clang",
        "Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/SDKSettings.json",
    ]
    .map(|name| developer.join(name))
}

/// Whether the selected Xcode has the SDK of `platform`, such as `MacOSX`.
/// Command Line Tools keeps its macOS SDK elsewhere and has no other.
pub fn has_sdk(dir: &Path, platform: &str) -> bool {
    contents(dir.into())
        .join(format!(
            "Platforms/{platform}.platform/Developer/SDKs/{platform}.sdk"
        ))
        .is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_versioned_xcode_bundle_or_its_developer_directory_has_the_sdk() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("Xcode-Beta.app");
        let developer = bundle.join("Contents/Developer");
        let sdks = developer.join("Platforms/MacOSX.platform/Developer/SDKs");
        std::fs::create_dir_all(&sdks).unwrap();
        assert!(!has_sdk(&bundle, "MacOSX"));
        std::fs::create_dir(sdks.join("MacOSX.sdk")).unwrap();
        for dir in [bundle, developer.clone()] {
            assert!(has_sdk(&dir, "MacOSX") && !has_sdk(&dir, "iPhoneOS"));
            assert_eq!(contents(dir.clone()), developer);
            assert!(mac_tools(dir)
                .iter()
                .all(|file| file.starts_with(&developer)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_variable_then_the_xcode_select_link_choose_the_directory() {
        use Source::*;
        let tmp = tempfile::tempdir().unwrap();
        let (link, tools) = (tmp.path().join("link"), tmp.path().join("CommandLineTools"));
        let chosen = |variable: Option<&str>| select(variable.map(Into::into), &link);
        assert_eq!(chosen(None), (XCODE.into(), Default));
        // A dangling link still names the directory it selects.
        std::os::unix::fs::symlink(&tools, &link).unwrap();
        for variable in [None, Some("")] {
            let (dir, source) = chosen(variable);
            assert_eq!((dir.as_path(), source), (link.as_path(), XcodeSelect));
            assert_eq!(shown(dir, source), tools);
        }
        let (dir, source) = chosen(Some(link.to_str().unwrap()));
        assert_eq!(source, Environment);
        assert_eq!(shown(dir, source), link);
    }
}
