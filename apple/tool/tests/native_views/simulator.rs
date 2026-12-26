use super::{fs, repo_root, xctest, Path};
use exact_apple_tool::simulator::Simulator;

#[path = "scanner.rs"]
mod scanner;

pub(super) fn check_keychain_sections(
    executable: &Path,
    expected: &[(&str, usize)],
) -> exact_apple_tool::Result<()> {
    let bytes = fs::read(executable)?;
    let commands = exact_apple_tool::sdk_tool(
        "xcrun",
        &exact_apple_tool::strings(&["otool", "-l", executable.to_str().unwrap()]),
    )?;
    let fields: Vec<_> = commands.split_whitespace().collect();
    for name in ["__entitlements", "__ents_der"] {
        let section = fields
            .windows(10)
            .find(|entry| entry[..4] == ["sectname", name, "segname", "__TEXT"])
            .unwrap_or_else(|| panic!("missing Simulator section {name}"));
        assert_eq!((section[6], section[8]), ("size", "offset"));
        let size = usize::from_str_radix(section[7].trim_start_matches("0x"), 16).unwrap();
        let offset = section[9].parse::<usize>().unwrap();
        let data = &bytes[offset..offset + size];
        for &(value, count) in expected {
            assert_eq!(
                data.windows(value.len())
                    .filter(|s| *s == value.as_bytes())
                    .count(),
                count,
                "{name} in {}: {value}",
                executable.display()
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "links the recording widget for Simulator"]
fn widget_links_shared_keychain_groups_in_both_sections() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build::{build_path, Options};
    let fixture = repo_root().join("modules/packages/media/tests/record-control");
    let app = tempfile::tempdir()?;
    let source = app.path().join("app.contract");
    fs::copy(fixture.join("app.contract"), &source)?;
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.join("app.json"))?)?;
    let shared = "org.example.signin";
    manifest["host"]["ios"]["keychainGroups"] = serde_json::json!([shared]);
    fs::write(app.path().join("app.json"), manifest.to_string())?;
    let options = Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let product = build_path(options, "widget-keychain", &source, true)?;
    let executable = product
        .bundle
        .join("PlugIns/ExactWidgets.appex/ExactWidgets");
    let id = format!("{}.widgets", product.identifier);
    check_keychain_sections(&executable, &[(&id, 2), (shared, 1)])
}

pub(super) fn check_native_fixture(
    name: &str,
    contract: &str,
    test: &str,
    source: &str,
) -> exact_apple_tool::Result<()> {
    check_fixture_on(Simulator::named, name, contract, test, source)
}

pub(super) fn check_fixture_on(
    device: fn(&str) -> exact_apple_tool::Result<Simulator>,
    name: &str,
    contract: &str,
    test: &str,
    source: &str,
) -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build;
    let product = build::build_app_core_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        name,
        &repo_root().join("apple/tool/tests").join(contract),
    )?;
    check_product_on(device, name, &product, test, source)
}

fn check_product_on(
    device: fn(&str) -> exact_apple_tool::Result<Simulator>,
    name: &str,
    product: &exact_apple_tool::build::Product,
    test: &str,
    source: &str,
) -> exact_apple_tool::Result<()> {
    let mut device = device(&format!("{name}-{}", std::process::id()))?;
    let result = device.install(product).and_then(|()| {
        let source = source.replace("PRODUCT_IDENTIFIER", &product.identifier);
        xctest::run_xctest(&device, test, &source)
    });
    device.delete()?;
    result
}

#[test]
#[ignore = "opens the system dictionary of an owned iOS simulator"]
fn the_system_dictionary_closes_with_its_route() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "dictionary",
        "../../../modules/packages/dictionary/tests/words/app.contract",
        "testLookUp",
        include_str!("../../../../modules/packages/dictionary/tests/words/Observe.swift"),
    )
}

#[test]
#[ignore = "types into the fields of an account app on an owned iOS simulator"]
fn an_app_with_an_origin_limits_its_fields() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build;
    let product = build::build_app_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "account-limits",
        &repo_root().join("apple/tool/tests/account_limits/app.contract"),
    )?;
    check_product_on(
        Simulator::named,
        "account-limits",
        &product,
        "testLimits",
        include_str!("../account_limits/Observe.swift"),
    )
}

#[test]
#[ignore = "drags a MapKit view on an owned iOS simulator"]
fn map_reports_a_pan_and_a_camera_change_across_the_date_line() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "map-camera",
        "../../../modules/packages/maps/tests/places/app.contract",
        "testMapCamera",
        include_str!("../../../../modules/packages/maps/tests/places/Observe.swift"),
    )
}

#[test]
#[ignore = "answers the paste prompts of an owned iOS simulator"]
fn a_press_reads_the_clipboard_after_the_person_allows_it() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "clipboard-read",
        "../../../modules/packages/clipboard/tests/paste/app.contract",
        "testPaste",
        include_str!("../../../../modules/packages/clipboard/tests/paste/Observe.swift"),
    )
}

#[test]
#[ignore = "answers Face ID prompts on an owned iOS simulator"]
fn face_id_answers_reach_the_app() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "local-auth",
        "../../../modules/packages/local-auth/tests/unlock/app.contract",
        "testUnlock",
        include_str!("../../../../modules/packages/local-auth/tests/unlock/Unlock.swift"),
    )
}

#[test]
#[ignore = "plays a sound on an owned iOS simulator"]
fn the_level_of_a_playing_sound_reaches_the_app() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "playback-level",
        "../../../modules/packages/media/tests/playback/app.contract",
        "testLevel",
        include_str!("../../../../modules/packages/media/tests/playback/Observe.swift"),
    )
}

#[test]
fn seeded_map_registration_requires_a_placed_view_and_its_schema() {
    use exact_apple_tool::build::native_views::local;
    let dir = repo_root().join("modules/packages/maps/tests/places");
    let mut placed = contract::compile_path(&dir.join("app.contract")).unwrap();
    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    for provider in [local::ios, local::macos] {
        let packages = provider(&placed, &dir).unwrap();
        assert!(packages.views && packages.selected() && !packages.calls);
        assert!(packages.purposes.is_empty());
        assert!(!provider(&hello, &dir).unwrap().selected());
    }
    use exact_module_schema::{local as schema, Target};
    let missing = tempfile::tempdir().unwrap();
    let error = schema::apple_provider(
        &dir,
        Target::Ios,
        &placed,
        schema::MAPS_PROVIDER,
        missing.path(),
        (
            exact_pkg_media::schema,
            exact_pkg_notifications::schema,
            exact_pkg_in_app_browser::schema,
            exact_pkg_clipboard::schema,
            exact_pkg_contacts::schema,
            exact_pkg_device::schema,
            exact_pkg_local_auth::schema,
            exact_pkg_local_network::schema,
            exact_pkg_location::schema,
            exact_pkg_passkeys::schema,
        ),
    )
    .err()
    .unwrap();
    assert!(error.message.contains(schema::MAPS) && error.message.contains("MapProvider.swift"));
    placed.views[0].extension = placed.views[0].tag;
    for provider in [local::ios, local::macos] {
        assert!(provider(&placed, &dir).err().unwrap().contains("Recompile"));
    }
}

#[test]
#[ignore = "compiles the MapKit projection against the generated Swift types"]
fn map_viewport_bounds_and_invalid_geometry() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build::native_views::local, run, run_swift, strings};
    let package = repo_root().join("modules/packages/maps");
    let app = package.join("tests/places");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    let sdk = run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"]))?;
    let ctx = local::Build {
        out,
        cache: out,
        resources: out,
        sdk: &sdk,
        sdk_name: "macosx",
        triple: "arm64-apple-macos14",
        has_exact_modules: false,
    };
    let camera = tempfile::tempdir()?;
    let bare = contract::compile_path(&app.join("camera.contract")).unwrap();
    let bare_ctx = local::Build {
        out: camera.path(),
        ..ctx
    };
    local::macos(&bare, &app)?.attach(&bare_ctx, &mut vec![])?;
    let bindings = std::fs::read_to_string(camera.path().join("ExactMapsBindings.swift"))?;
    assert!(!bindings.contains("MapPolyline"));
    local::macos(&plan, &app)?.attach(&ctx, &mut vec![])?;
    let bin = out.join("viewport");
    run_swift(
        &strings(&[
            "swiftc",
            "-parse-as-library",
            "-swift-version",
            "6",
            "-I",
            out.to_str().unwrap(),
            "-L",
            out.to_str().unwrap(),
            "-lExactAppModules",
            "-lExactModules",
            out.join("ExactMapsBindings.swift").to_str().unwrap(),
            package.join("swift/MapProvider.swift").to_str().unwrap(),
            package.join("swift/MapLayers.swift").to_str().unwrap(),
            package.join("tests/Viewport.swift").to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]),
        out,
    )?;
    run(bin.to_str().unwrap(), &[])?;
    Ok(())
}

#[test]
#[ignore = "animates an app-owned view on an owned iOS simulator"]
fn a_mounted_view_can_animate_a_changed_prop() -> exact_apple_tool::Result<()> {
    let app = tempfile::tempdir()?;
    fs::create_dir_all(app.path().join("modules/apple"))?;
    fs::write(
        app.path().join("app.json"),
        r#"{"name":"Motion","app":{"id":"dev.exact.motion","name":"Motion"},"modules":["motion-panel"]}"#,
    )?;
    let source = app.path().join("app.contract");
    fs::write(
        &source,
        r#"component App:
  state right = false
  action move(text: string):
    right = !right
  view:
    main:
      column align-items="flex-start":
        motion-panel moved=right message=move width=(right ? 300 : 200) height=40
"#,
    )?;
    fs::write(
        app.path().join("modules/apple/Motion.swift"),
        include_str!("UpdateAnimation.swift"),
    )?;
    super::run_native_panel(&source, "animation")
}

#[test]
#[ignore = "taps the system's contact picker on an owned simulator"]
fn a_person_chooses_contacts_in_the_system_picker() -> exact_apple_tool::Result<()> {
    super::check_native_fixture(
        "invite",
        "../../../modules/packages/contacts/tests/invite/app.contract",
        "testChoose",
        include_str!("../../../../modules/packages/contacts/tests/Choose.swift"),
    )
}
