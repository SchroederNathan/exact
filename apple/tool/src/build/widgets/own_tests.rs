use super::*;

fn app(manifest: Value, files: &[&str]) -> (tempfile::TempDir, contract::Manifest) {
    let app = tempfile::tempdir().unwrap();
    for name in files {
        let path = app.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    let manifest = contract::Manifest {
        json: manifest,
        ..Default::default()
    };
    (app, manifest)
}

fn own() -> Value {
    json!({"host": {"ios": {"widgetBundle": "ios/Widgets"}}})
}

#[test]
fn the_folder_holds_the_extension() {
    let (app, manifest) = app(
        own(),
        &[
            "ios/Widgets/Views/Streak.swift",
            "ios/Widgets/Bundle.swift",
            "ios/Widgets/Info.plist",
            "ios/Widgets/Widgets.entitlements",
            "ios/Widgets/.DS_Store",
            "ios/Widgets/Assets.xcassets/Contents.json",
            "ios/Widgets/de.lproj/Localizable.strings",
            "ios/Widgets/Data/words.json",
            "ios/Widgets/Data/Defaults.plist",
            "ios/Other.swift",
        ],
    );
    let folder = app.path().join("ios/Widgets");
    let paths = |names: &[&str]| names.iter().map(|name| folder.join(name)).collect();
    let expected = Files {
        swift: paths(&["Bundle.swift", "Views/Streak.swift"]),
        catalogs: paths(&["Assets.xcassets"]),
        copied: paths(&["Data/Defaults.plist", "Data/words.json", "de.lproj"]),
    };
    assert_eq!(files(app.path(), &manifest).unwrap(), Some(expected));
    let none = contract::Manifest::default();
    assert_eq!(files(app.path(), &none).unwrap(), None);
}

#[test]
fn a_bundle_that_cannot_be_built_is_refused_with_its_edit() {
    let swift = "ios/Widgets/Bundle.swift";
    let with = |key: &str| {
        let mut manifest = own();
        manifest[key] = json!([{"kind": "card"}]);
        manifest
    };
    let outside = json!({"host": {"ios": {"widgetBundle": "../Widgets"}}});
    for (manifest, files, said) in [
        (own(), &[][..], "holds no Swift file"),
        (own(), &["ios/Widgets/words.json"], "holds no Swift file"),
        (own(), &[swift, "ios/Widgets/a.metal"], "does not compile"),
        (own(), &[swift, "ios/Widgets/Assets.car"], "Rename this one"),
        (
            own(),
            &[swift, "ios/Widgets/_CodeSignature/x.json"],
            "Rename this one",
        ),
        (
            own(),
            &[swift, "ios/Widgets/notes.METAL"],
            "does not compile",
        ),
        (
            own(),
            &[swift, "ios/Widgets/en.lproj/Labels.xcstrings"],
            "does not compile",
        ),
        (
            own(),
            &[swift, "ios/Widgets/exactwidgets"],
            "Rename this one",
        ),
        (
            own(),
            &[swift, "ios/Widgets/a/i.png", "ios/Widgets/b/i.png"],
            "Rename one",
        ),
        (with("widgets"), &[swift], "Move the widgets into"),
        (with("controls"), &[swift], "Move the controls into"),
        (
            json!({"host": {"ios": {"widgetBundle": "ios/Widgets"}}, "controls": []}),
            &[swift],
            "Move the controls into",
        ),
        (outside, &[swift], "../Widgets"),
    ] {
        let (app, manifest) = app(manifest, files);
        let error = check(app.path(), &manifest).unwrap_err().to_string();
        assert!(error.contains(said), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_folder_is_refused() {
    let (app, manifest) = app(own(), &["ios/Widgets/Bundle.swift", "notes.json"]);
    let catalog = app.path().join("ios/Widgets/Assets.xcassets");
    fs::create_dir(&catalog).unwrap();
    let link = catalog.join("notes.json");
    std::os::unix::fs::symlink(app.path().join("notes.json"), link).unwrap();
    let error = check(app.path(), &manifest).unwrap_err().to_string();
    assert!(error.contains("follows no symbolic link"), "{error}");
}

#[test]
fn a_prebuilt_host_cannot_embed_an_apps_widget_bundle() {
    let fixture = crate::root().join("apple/tool/tests/fixtures/widget-bundle");
    let error = resident::admit_manifest(&fixture)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("host.ios.widgetBundle"), "{error}");
}

#[test]
#[ignore = "daily: builds an iOS simulator app"]
fn the_folder_is_packaged_as_the_apps_extension() -> Result<()> {
    let source = crate::root().join("apple/tool/tests/fixtures/widget-bundle/app.contract");
    let product = build_path(Options::development(true), "widget-bundle", &source, true)?;
    let extension = product.bundle.join(EXTENSION);
    for name in [NAME, "Assets.car"] {
        assert!(extension.join(name).is_file(), "{name}");
    }
    let group = b"<string>group.org.example.shelf</string>";
    for executable in [product.executable, extension.join(NAME)] {
        let bytes = fs::read(&executable)?;
        assert!(
            bytes.windows(group.len()).any(|w| w == group),
            "{}",
            executable.display()
        );
    }
    let info = extension.join("Info.plist").display().to_string();
    let info = run("plutil", &strings(&["-convert", "json", "-o", "-", &info]))?;
    let info: Value = serde_json::from_str(&info).unwrap();
    assert_eq!(info["CFBundleIdentifier"], "org.example.shelf.widgets");
    let point = &info["NSExtension"]["NSExtensionPointIdentifier"];
    assert_eq!(point, "com.apple.widgetkit-extension");
    Ok(())
}
