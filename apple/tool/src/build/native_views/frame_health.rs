use std::path::PathBuf;

pub(super) fn sources(sdk: &str, runtime: &mut Vec<PathBuf>) {
    let path = crate::root().join("apple/frame-health");
    if matches!(sdk, "macosx" | "iphoneos" | "iphonesimulator") {
        runtime.extend([
            path.join("FrameRollup.swift"),
            path.join("PassiveFrames.swift"),
        ]);
    }
    if matches!(sdk, "iphoneos" | "iphonesimulator") {
        runtime.push(path.join("UpdateLink.swift"));
    }
}

// Inspect the compiled calls so comments and inactive Swift branches cost nothing.
fn mac_host(providers: &[PathBuf], registry: &mut String) -> crate::Result<()> {
    if providers.is_empty() {
        return Ok(());
    }
    let mut args = crate::strings(&["nm", "-uj"]);
    args.extend(providers.iter().map(|path| path.display().to_string()));
    let symbols = crate::run("xcrun", &args)?;
    let candidates: Vec<_> = symbols
        .lines()
        .filter(|symbol| symbol.contains("FrameHealth"))
        .map(str::to_owned)
        .collect();
    if candidates.is_empty() {
        return Ok(());
    }
    let mut cmd = crate::tool_command("xcrun");
    cmd.args(["swift-demangle", "--compact"]);
    let names = crate::selection::symbols::run_demangler(&mut cmd, &candidates)?;
    if names.contains("ExactAppModules.ExactFrameHealth.readAndReset(") {
        registry.push_str(include_str!(
            "../../../../frame-health/MacFrameHealth.swift"
        ));
    }
    Ok(())
}

impl super::Packages {
    /// Swift keeps the report's conformance and the observer's class in the executable even when
    /// nothing calls them. An installed SDK also serves providers written later.
    pub(super) fn reads_frame_health(&self) -> bool {
        self.installed_abi
            || self
                .providers
                .iter()
                .flat_map(|provider| &provider.sources)
                .chain(&self.legacy)
                .any(|path| {
                    std::fs::read_to_string(path).map_or(true, |s| s.contains("ExactFrameHealth"))
                })
    }

    pub(super) fn mac_frame_health(
        &self,
        ctx: &super::Build<'_>,
        registry: &mut String,
    ) -> Result<(), String> {
        if ctx.sdk_name == "macosx" {
            mac_host(&self.provider_archives(ctx.out), registry).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_health_inputs_follow_native_sdk_and_provider_selection() {
        for (sdk, swift_files) in [
            ("macosx", 2),
            ("iphoneos", 3),
            ("iphonesimulator", 3),
            ("watchos", 0),
            ("watchsimulator", 0),
            ("xros", 0),
            ("xrsimulator", 0),
            ("", 0),
        ] {
            let mut runtime = Vec::new();
            sources(sdk, &mut runtime);
            assert_eq!(runtime.len(), swift_files, "{sdk}");
            assert!(runtime.iter().all(|path| path.is_file()), "{sdk}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_provider_reading_frame_health_selects_mac_timing() -> crate::Result<()> {
        let directory = tempfile::tempdir()?;
        let out = directory.path();
        let mut runtime = Vec::new();
        sources("macosx", &mut runtime);
        let mut args = crate::strings(&[
            "swiftc",
            "-swift-version",
            "6",
            "-emit-module",
            "-module-name",
            "ExactAppModules",
            "-enable-library-evolution",
            "-emit-module-interface-path",
            "ExactAppModules.swiftinterface",
            "-emit-library",
            "-static",
            "-o",
            "libExactAppModules.a",
        ]);
        args.extend(runtime.iter().map(|p| p.display().to_string()));
        crate::run_in(out, "xcrun", &args)?;
        let mut archives = Vec::new();
        let mut swift = String::new();
        mac_host(&archives, &mut swift)?;
        assert!(swift.is_empty());
        for (name, expression) in [
            ("Plain", "window.title"),
            ("Reader", "ExactFrameHealth.readAndReset(in: window)"),
        ] {
            std::fs::write(out.join("Provider.swift"), format!(
                "import AppKit\nimport ExactAppModules\n@MainActor public func show(_ window: NSWindow) {{ print({expression}) }}"
            ))?;
            let archive = format!("lib{name}.a");
            crate::run_in(
                out,
                "xcrun",
                &crate::strings(&[
                    "swiftc",
                    "-Osize",
                    "-I",
                    ".",
                    "-module-name",
                    name,
                    "-emit-library",
                    "-static",
                    "Provider.swift",
                    "-o",
                    &archive,
                ]),
            )?;
            archives.push(out.join(archive));
            mac_host(&archives, &mut swift)?;
            assert_eq!(swift.contains("ExactFrameHealth.record"), name == "Reader");
        }
        for name in ["ExactModules", "ExactRegistration"] {
            std::fs::write(out.join(format!("{name}.swiftinterface")), "")?;
        }
        let session =
            std::fs::read_to_string(crate::root().join("host/macos/swift/SessionView.swift"))?;
        let start = session.find("CATransaction.begin()").unwrap();
        let end = session[start..].find("try apply(revision)").unwrap();
        swift.push_str(
            &include_str!("../../../tests/clock/MacRollup.swift").replace(
                "// Transaction from SessionView.take",
                &session[start..start + end],
            ),
        );
        let src = out.join("AppModules.swift");
        std::fs::write(&src, swift)?;
        let flags = crate::strings(&[
            "--sdk",
            "macosx",
            "swiftc",
            "-module-name",
            "ExactHost",
            "-parse-as-library",
            "-whole-module-optimization",
            "-I",
            out.to_str().unwrap(),
        ]);
        crate::build::native_views::reuse::host_object(out, &flags, &[src])?;
        crate::run_in(
            out,
            "xcrun",
            &crate::strings(&[
                "swiftc",
                "ExactHost.o",
                "libExactAppModules.a",
                "-o",
                "probe",
            ]),
        )?;
        crate::run_in(out, "./probe", &[])?;
        Ok(())
    }
}
