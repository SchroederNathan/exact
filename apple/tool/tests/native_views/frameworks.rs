use super::*;

#[test]
fn swift_package_sources_stay_out_of_the_app_module() {
    let app = tempfile::tempdir().unwrap();
    let base = app.path().join("modules/apple");
    let package = base.join("SDK/Tiles");
    fs::create_dir_all(package.join("Sources")).unwrap();
    fs::write(package.join("Package.swift"), "").unwrap();
    fs::write(package.join("Sources/Tiles.swift"), "").unwrap();
    fs::write(base.join("View.swift"), "").unwrap();
    assert_eq!(
        discover_swift_sources(app.path()).unwrap(),
        [base.join("View.swift").canonicalize().unwrap()]
    );
}

#[test]
fn only_link_the_selected_sdk_and_copy_its_resources() {
    let app = tempfile::tempdir().unwrap();
    let bundle = tempfile::tempdir().unwrap();
    let base = app.path().join("modules/apple/Frameworks");
    for sdk in ["iphoneos", "iphonesimulator"] {
        let dir = base.join(sdk).join("Tiles.framework");
        fs::create_dir_all(dir.join("Tiles.bundle")).unwrap();
        fs::write(dir.join("Tiles"), b"!<arch>\n").unwrap();
        fs::write(dir.join("Tiles.bundle/icon"), sdk).unwrap();
        fs::write(dir.join("internal.swift"), "").unwrap();
    }
    assert!(discover_swift_sources(app.path()).unwrap().is_empty());
    let mut args = vec![];
    link_frameworks(app.path(), "iphonesimulator", bundle.path(), &mut args).unwrap();
    assert!(args.ends_with(&["-framework".into(), "Tiles".into()]));
    assert_eq!(
        fs::read_to_string(bundle.path().join("Tiles.bundle/icon")).unwrap(),
        "iphonesimulator"
    );
    let duplicate = base.join("iphonesimulator/Other.framework/Tiles.bundle");
    fs::create_dir_all(&duplicate).unwrap();
    fs::write(duplicate.parent().unwrap().join("Other"), b"!<arch>\n").unwrap();
    assert!(link_frameworks(app.path(), "iphonesimulator", bundle.path(), &mut args).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn versioned_archives_own_resources_only_at_their_real_version() {
    use std::os::unix::fs::symlink;
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let base = root.join("Frameworks/macosx/StaticMap.framework");
    let version = base.join("Versions/A");
    let target = root.join("Contents/Resources");
    fs::create_dir_all(version.join("Resources/Map.bundle")).unwrap();
    fs::write(version.join("Resources/Map.bundle/marker"), "map").unwrap();
    fs::write(version.join("StaticMap"), b"!<arch>\n").unwrap();
    symlink("A", base.join("Versions/Current")).unwrap();
    symlink("Versions/Current/StaticMap", base.join("StaticMap")).unwrap();
    let link = || {
        let mut graph = sdk::Graph::default();
        graph.frameworks(root, "macosx")?;
        graph.link(&target, "arm64-apple-macos14", &mut vec![])
    };
    symlink("Versions/A/Resources", base.join("Resources")).unwrap();
    assert!(link().is_err());
    fs::remove_file(base.join("Resources")).unwrap();
    symlink("Versions/Current/Resources", base.join("Resources")).unwrap();
    link().unwrap();
    assert!(target.join("Map.bundle/marker").is_file());
    assert!(!root.join("Contents/Frameworks").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn sdk_rejects_an_unloadable_framework_and_embeds_only_the_requested_slice() {
    use std::process::Command;
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/apple/Frameworks/iphonesimulator/Tiles.framework");
    let bundle = root.join("Demo.app");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Info.plist"),r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleExecutable</key><string>Tiles</string><key>CFBundleIdentifier</key><string>dev.tiles</string><key>CFBundlePackageType</key><string>FMWK</string><key>CFBundleVersion</key><string>1</string></dict></plist>"#).unwrap();
    let source = root.join("tiles.c");
    fs::write(&source, "int tiles(void) {return 7;}").unwrap();
    let binary = dir.join("Tiles");
    let compile = |sdk: &str, triple: &str, install_name: &str, dep: Option<&Path>| {
        let mut build = Command::new("xcrun");
        build
            .args([
                "--sdk",
                sdk,
                "clang",
                "-target",
                triple,
                "-dynamiclib",
                "-install_name",
                install_name,
                "-o",
            ])
            .arg(&binary)
            .arg(&source);
        if let Some(dep) = dep {
            build
                .arg("-Xlinker")
                .arg("-needed_library")
                .arg("-Xlinker")
                .arg(dep);
        }
        assert!(build.status().unwrap().success());
    };
    let link = || {
        let mut args = vec![];
        link_frameworks(root, "iphonesimulator", &bundle, &mut args)?;
        Ok::<_, String>(args)
    };
    let id = "@rpath/Tiles.framework/Tiles";
    let triple = "arm64-apple-ios17.0-simulator";
    let swift = root.join("Async.swift");
    fs::write(&swift, "public func load() async { await Task.yield() }").unwrap();
    assert!(Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "swiftc"])
        .args(["-target", "arm64-apple-ios13.0-simulator", "-emit-library"])
        .args(["-Xlinker", "-install_name", "-Xlinker", id])
        .arg(&swift)
        .arg("-o")
        .arg(&binary)
        .status()
        .unwrap()
        .success());
    link().unwrap();
    fs::remove_dir_all(bundle.join("Frameworks")).unwrap();
    compile("iphonesimulator", triple, "/tmp/Tiles", None);
    assert!(link().unwrap_err().contains("@rpath"));
    compile("iphoneos", "arm64-apple-ios17.0", id, None);
    assert!(link().unwrap_err().contains("IOSSIMULATOR"));
    compile("iphonesimulator", "arm64-apple-ios26.0-simulator", id, None);
    assert!(link().unwrap_err().contains("minimum"));
    for dependency in [
        "@rpath/Peer.framework/Peer",
        "@rpath/libswift_Concurrency.dylib",
    ] {
        compile("iphonesimulator", triple, dependency, None);
        let peer = root.join("Peer");
        fs::rename(&binary, &peer).unwrap();
        compile("iphonesimulator", triple, id, Some(&peer));
        assert!(link().unwrap_err().contains(dependency));
    }
    compile(
        "iphonesimulator",
        "x86_64-apple-ios17.0-simulator",
        id,
        None,
    );
    assert!(link().unwrap_err().contains("no arm64 slice"));
    let intel = root.join("intel");
    fs::rename(&binary, &intel).unwrap();
    compile("iphonesimulator", triple, id, None);
    assert!(Command::new("xcrun")
        .args(["lipo", "-create"])
        .arg(&binary)
        .arg(&intel)
        .arg("-output")
        .arg(&binary)
        .status()
        .unwrap()
        .success());
    fs::create_dir_all(dir.join("Nested.framework")).unwrap();
    assert!(link().unwrap_err().contains("Nested.framework"));
    fs::remove_dir(dir.join("Nested.framework")).unwrap();
    fs::create_dir_all(dir.join("Icons.bundle")).unwrap();
    fs::write(dir.join("Icons.bundle/label"), "marker").unwrap();
    let args = link().unwrap();
    assert!(args.iter().any(|a| a == "@executable_path/Frameworks"));
    assert!(!bundle.join("Icons.bundle").exists());
    let embedded = bundle.join("Frameworks/Tiles.framework");
    assert!(embedded.join("Tiles").is_file());
    let arches = Command::new("xcrun")
        .args(["lipo", "-archs"])
        .arg(embedded.join("Tiles"))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(arches.stdout).unwrap().trim(), "arm64");
    assert_eq!(
        fs::read_to_string(embedded.join("Icons.bundle/label")).unwrap(),
        "marker"
    );
    sign_frameworks(&bundle, "-", false).unwrap();
    let verify = || {
        Command::new("/usr/bin/codesign")
            .arg("--verify")
            .arg(&embedded)
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(verify());
    fs::write(embedded.join("Icons.bundle/label"), "changed").unwrap();
    assert!(!verify());
    super::super::publication::prepare_bundle(&bundle).unwrap();
    assert!(!embedded.exists());
}
