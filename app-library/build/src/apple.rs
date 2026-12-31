//! Apple targets, triples and SDK folders for the C, Swift and host builds.

use std::{path::PathBuf, process::Command};

/// Shared Apple target decomposition for C, Swift, and Apple host linking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppleTarget {
    pub sdk: &'static str,
    pub clang_system: &'static str,
    pub swift_system: &'static str,
    pub min_env: &'static str,
    pub default_min: &'static str,
    pub simulator: &'static str,
}

pub fn apple_target(target: &str) -> Result<AppleTarget, String> {
    match target {
        t if t.ends_with("-darwin") => Ok(AppleTarget {
            sdk: "macosx",
            clang_system: "macosx",
            swift_system: "macos",
            min_env: "MACOSX_DEPLOYMENT_TARGET",
            default_min: "14.0",
            simulator: "",
        }),
        t if t.ends_with("-ios-sim") => Ok(AppleTarget {
            sdk: "iphonesimulator",
            clang_system: "ios",
            swift_system: "ios",
            min_env: "IPHONEOS_DEPLOYMENT_TARGET",
            default_min: "16.0",
            simulator: "-simulator",
        }),
        t if t.ends_with("-ios") => Ok(AppleTarget {
            sdk: "iphoneos",
            clang_system: "ios",
            swift_system: "ios",
            min_env: "IPHONEOS_DEPLOYMENT_TARGET",
            default_min: "16.0",
            simulator: "",
        }),
        t if t.ends_with("-watchos-sim") => Ok(AppleTarget {
            sdk: "watchsimulator",
            clang_system: "watchos",
            swift_system: "watchos",
            min_env: "WATCHOS_DEPLOYMENT_TARGET",
            default_min: "26.0",
            simulator: "-simulator",
        }),
        t if t.ends_with("-watchos") => Ok(AppleTarget {
            sdk: "watchos",
            clang_system: "watchos",
            swift_system: "watchos",
            min_env: "WATCHOS_DEPLOYMENT_TARGET",
            default_min: "26.0",
            simulator: "",
        }),
        other => Err(format!("compiled app code does not target {other}")),
    }
}

pub fn apple_triple(target: &str, system: &str, minimum: &str, simulator: &str) -> String {
    let arch = target
        .split('-')
        .next()
        .unwrap_or_default()
        .replace("aarch64", "arm64");
    format!("{arch}-apple-{system}{minimum}{simulator}")
}

pub fn xcrun_sdk_path(sdk: &str) -> Result<PathBuf, String> {
    let output = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()
        .map_err(|e| format!("xcrun --sdk {sdk} --show-sdk-path: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "xcrun --sdk {sdk} --show-sdk-path:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}
