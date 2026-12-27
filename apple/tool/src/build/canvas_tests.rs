use super::*;
use serde_json::json;

#[test]
fn unreadable_caltrain_fixture_is_internal() {
    let fixture = tempfile::tempdir().unwrap();
    fs::write(
        fixture.path().join("app.contract"),
        "data items: string[] from \"./missing.json\"\ncomponent App\n  view\n    text \"Ready\"\n",
    )
    .unwrap();
    let error = typecheck_caltrain(fixture.path(), &fixture.path().join("out")).unwrap_err();
    assert_eq!(error.class(), exact_diag::Class::Internal);
    assert!(error.to_string().contains("[data-unreadable]"), "{error}");
}

#[test]
fn canvas_button_hints_follow_the_plan_or_reload_capability() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    for (attribute, hints) in [
        ("", false),
        (r#"aria-description="Sends a copy""#, true),
        (r#"aria-describedby="note""#, true),
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Share" {attribute}
      text "Sends a copy" id="note"
"#
        );
        fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path_ported_for_target(&entry, "ios").unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("expected an ordinary plan");
        };
        let config = Configuration::for_plan(&plan, false);
        for [ibex_carrier, app_http, app_upload, app_download, app_secrets] in [
            [false; 5],
            [true, false, false, false, false],
            [true, true, false, false, false],
            [true, true, true, false, false],
            [true, true, true, true, false],
            [true, false, false, false, true],
        ] {
            let fixed = Host::Standalone {
                ibex_carrier,
                app_http,
                app_upload,
                app_download,
                app_secrets,
            };
            let flags = config.rust_flags(fixed, false);
            assert_eq!(flags.contains("exact_advisory"), hints);
            assert!(!flags.contains("exact_popover_"));
            assert_eq!(flags.contains("exact_app_http"), app_http);
            assert_eq!(flags.contains("exact_app_upload"), app_upload);
            assert_eq!(flags.contains("exact_app_download"), app_download);
            assert_eq!(flags.contains("exact_app_secrets"), app_secrets);
        }
        let flags = Configuration::for_plan(&plan, true)
            .rust_flags(Host::Resident(ResidentKind::Canvas), true);
        assert!(flags.contains("exact_advisory"));
        assert!(flags.contains("exact_popover_side"));
        assert!(!flags.contains("exact_app_http"));
    }
}

#[test]
fn a_canvas_app_reads_languages_when_it_declares_one_and_the_shared_host_always() {
    let source = "component App:\n  view:\n    column:\n      text \"One\"\n";
    for (source, declared) in [
        (source.to_owned(), false),
        (source.replace("\"One\"", "\"One\" lang=\"ja\""), true),
    ] {
        let plan = contract::compile(&source).unwrap();
        let fixed = Host::Standalone {
            ibex_carrier: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
        };
        for (host, reads) in [
            (fixed, declared),
            (Host::Resident(ResidentKind::Canvas), true),
        ] {
            let resident = matches!(host, Host::Resident(_));
            let flags = Configuration::for_plan(&plan, resident).rust_flags(host, false);
            assert_eq!(flags.contains("exact_text_language"), reads, "{flags}");
        }
    }
    let shared = prebuilt::Recipe::new(ResidentKind::Core).rust_flags(true, None);
    assert!(shared.contains("exact_text_language"));
}

#[test]
fn canvas_links_the_systems_distances_for_its_gap_or_an_edit() {
    for (gap, links) in [("8", false), ("\"-exact-system\"", true)] {
        let source =
            format!("component App:\n  view:\n    column gap={gap}:\n      text \"One\"\n");
        let plan = contract::compile(&source).unwrap();
        let fixed = Host::Standalone {
            ibex_carrier: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
        };
        let config = Configuration::for_plan(&plan, false);
        for (host, development, links) in [
            (fixed, false, links),
            (fixed, true, true),
            (Host::Resident(ResidentKind::Canvas), false, true),
        ] {
            let flags = config.rust_flags(host, development);
            assert_eq!(!flags.contains("exact_no_system_spacing"), links, "{flags}");
        }
    }
}

#[test]
fn canvas_shim_selects_the_call_provider_for_each_host() {
    let app = root().join("apple/tool/tests/canvas/resident");
    let out = tempfile::tempdir().unwrap();
    let canvas: &[_] = &["canvas-draw"];
    let bundled: &[_] = &["canvas-draw", "ibex-carrier"];
    let remote: &[_] = &["canvas-draw", "app-calls"];
    let resident = Host::Resident(ResidentKind::CanvasCalls);
    for (host, session, development) in [
        (
            Host::Standalone {
                ibex_carrier: true,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            bundled,
            canvas,
        ),
        (
            Host::Standalone {
                ibex_carrier: false,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            canvas,
            canvas,
        ),
        (resident, canvas, remote),
    ] {
        let shim = Shim::write(&app, out.path(), host, false).unwrap();
        let manifest: toml::Value =
            toml::from_str(&fs::read_to_string(shim.manifest).unwrap()).unwrap();
        for (name, expected) in [
            ("exact-apple-session", session),
            ("exact-apple-development", development),
        ] {
            assert_eq!(
                manifest["dependencies"][name]["features"],
                toml::Value::try_from(expected).unwrap(),
                "{name}"
            );
        }
    }
}

#[test]
fn a_refused_data_crate_is_a_finding_about_the_app() {
    let app = tempfile::tempdir().unwrap();
    fs::create_dir(app.path().join("data")).unwrap();
    let manifest = app.path().join("data/Cargo.toml");
    fs::write(manifest, "[package]\nname = \"empty-data\"\n").unwrap();
    let plan = contract::compile(include_str!("../../tests/canvas/resident/app.contract")).unwrap();
    let refusal = crate::selection::canvas(&plan, app.path()).unwrap_err();
    assert!(matches!(refusal, Failure::Check(_)), "{refusal}");
    assert!(refusal
        .to_string()
        .contains("implements DataSource 0 times"));
}

#[cfg(unix)]
#[test]
fn the_canvas_takes_the_apps_lock_configuration_and_state() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path().join("app");
    resident::copy(&root().join("apple/tool/tests/canvas/workspace"), &app).unwrap();
    // A path in a manifest is relative to it.
    let edit = |file: &str, from: &str, to: &str| {
        let text = fs::read_to_string(app.join(file)).unwrap();
        assert!(text.contains(from), "{file}: {from}");
        fs::write(app.join(file), text.replace(from, to)).unwrap();
    };
    edit("Cargo.toml", "../../../../..", root().to_str().unwrap());
    let host = Host::Resident(ResidentKind::Canvas);
    let target = scratch.path().join("target");
    let command = || -> Result<_> {
        let shim = Shim::write(&app, scratch.path(), host, false)?;
        let flags = "['--cfg','exact_canvas_draw']";
        let triple = catalogue::target(true);
        let mut args = cargo_args(&["build"], triple, &target, &shim.manifest, flags)?;
        let cargo = shim.cargo(&target, &mut args)?;
        Ok((shim, cargo, args))
    };

    let (shim, cargo, args) = command().unwrap();
    // A `--config` in `args` replaces each one before the subcommand.
    assert_eq!(cargo.get_args().count(), 0);
    let data = app.canonicalize().unwrap().join("data");
    assert_eq!(cargo.get_current_dir(), Some(data.as_path()));
    assert!(args.iter().any(|arg| arg == "--locked"), "{args:?}");
    assert!(!args.iter().any(|arg| arg == "--offline"), "{args:?}");
    let shim = shim.manifest.parent().unwrap();
    let read = |file: &str| fs::read_to_string(shim.join(file)).unwrap();
    assert!(read("Cargo.lock").contains("harbor.invalid"));
    assert!(read("link.rs").contains("app_data::feeds::Feeds"));

    // The app has a table for the target, so Cargo reads no `build.rustflags`.
    assert!(
        !args.iter().any(|arg| arg.starts_with("build.rustflags")),
        "{args:?}"
    );
    assert!(!read("release.toml").contains("rustflags"));
    let joined = args
        .iter()
        .filter_map(|arg| arg.strip_prefix("target."))
        .collect::<String>();
    for flag in ["--cfg harbor", "--cfg exact_canvas_draw", "=.=exact3"] {
        assert!(joined.contains(flag), "{flag}: {joined}");
    }

    fs::remove_file(app.join("Cargo.lock")).unwrap();
    let refusal = command().err().unwrap().to_string();
    let expected = "does not use tides 1.2.0. Run cargo generate-lockfile --manifest-path";
    assert!(refusal.contains(expected), "{refusal}");
}

#[test]
fn canvas_catalogs_select_the_reader_and_device_languages() {
    let source = include_str!("../../tests/canvas/resident/app.contract");
    let file = root().join("semantics/corpus/localized/texts.contract");
    let plain = contract::compile(source).unwrap();
    let translated = source.replace("text \"Change\"", "text t(\"plain\")");
    let translated = contract::compile_path_source(&file, &translated).unwrap();
    for (plan, localized) in [(plain, false), (translated, true)] {
        assert_eq!(plan.locale.is_some(), localized);
        for host in [
            Host::Standalone {
                ibex_carrier: false,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            Host::Resident(ResidentKind::Canvas),
        ] {
            let resident = matches!(host, Host::Resident(_));
            let flags = Configuration::for_plan(&plan, resident).rust_flags(host, false);
            assert_eq!(flags.contains("exact_localized"), localized, "{flags}");
            assert_eq!(flags.contains("exact_wall_clock"), localized, "{flags}");
        }
    }
}

#[test]
fn canvas_clock_follows_the_plan_without_adding_an_archive() {
    for (source, clock) in [
        (
            include_str!("../../tests/canvas/retired-wake.contract"),
            true,
        ),
        (
            include_str!("../../tests/canvas/resident/app.contract"),
            false,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let selected = Configuration::for_plan(&plan, false);
        assert!(!selected.field_events);
        assert_eq!(selected.clock, clock);
    }
    for simulator in [false, true] {
        assert_eq!(super::super::archive_recipes(simulator).len(), 50);
    }
}

#[test]
fn canvas_input_only_registry_matches_the_product_capture_entries() {
    use super::super::captured_inputs::{emit_field_entries, FieldEntries};

    let plan = contract::compile(
        r#"component App
  state revealed = false
  state saved = ""
  action store(value: string)
    saved = value
  view
    column
      canvas surface=rectangle(2) width=12 height=12
      input type=(revealed ? "text" : "password") value=saved input=store aria-label="Editor"
"#,
    )
    .unwrap();
    assert!(crate::selection::native(&plan, "Canvas"));
    let selected = Configuration::for_plan(&plan, false);
    assert!(selected.secure_field && !selected.field_events);
    let (mut product_header, mut product_swift) = (String::new(), String::new());
    emit_field_entries(
        &mut Vec::new(),
        &mut product_header,
        &mut product_swift,
        FieldEntries {
            origin: None,
            canvas: true,
            selected: None,
            companion: false,
            submit: selected.field_submit,
            completion: true,
            commands: true,
            autofocus: true,
            next: false,
            prompt_return: false,
            image_queue_probe: false,
            secure: selected.secure_field,
            shown: selected.field_events,
        },
    );
    assert!(product_header.contains("exact_canvas_field_edit_queued"));
    assert!(!product_header.contains("field_completed"));
    assert!(!product_swift.contains("var capture = FieldCapture()"));
    let (registry_header, registry_swift) = crate::selection::swift(&plan.encode()).unwrap();
    for (output, registry, product) in [
        ("header", registry_header, product_header),
        ("Swift", registry_swift, product_swift),
    ] {
        assert!(!product.contains("text_with_capture"));
        assert_eq!(
            registry.contains("text_with_capture"),
            product.contains("text_with_capture"),
            "Canvas input-only registry {output} must agree with the product's capture entries"
        );
    }
}

#[test]
fn canvas_archive_must_be_reported_by_the_selected_manifest() {
    let record = |manifest: &str, crate_type: &str, output: &str| {
        json!({
            "reason": "compiler-artifact",
            "manifest_path": manifest,
            "target": {"crate_types": [crate_type]},
            "filenames": [output]
        })
    };
    let manifest = Path::new("canvas-link/Cargo.toml");
    let path = "cargo-products/selected.a";
    let dependency = record(
        "dependency/Cargo.toml",
        "staticlib",
        "cargo-products/dependency.a",
    );
    let wrong_type = record(manifest.to_str().unwrap(), "rlib", path);
    let selected = record(manifest.to_str().unwrap(), "staticlib", path);
    let without_product = format!("{dependency}\n{wrong_type}");
    assert!(product_archive(&without_product, manifest)
        .unwrap_err()
        .to_string()
        .contains("did not report the Canvas product archive"));
    assert_eq!(
        product_archive(&format!("{without_product}\n{selected}"), manifest).unwrap(),
        Path::new(path)
    );
    assert!(
        product_archive(&format!("{selected}\n{selected}"), manifest)
            .unwrap_err()
            .to_string()
            .contains("more than one Canvas product archive")
    );
}

#[test]
fn canvas_resident_defines_follow_plan_status_and_inert() {
    let stub = contract::compile_path(&root().join("apple/development/app.contract")).unwrap();
    assert!(!crate::selection::status_announcements(&stub));
    assert!(!prebuilt::authored_inert(&stub));

    for (name, source, want_status, want_inert) in [
        (
            "plain",
            "component App\n  view\n    canvas surface=tile width=40 height=40\n",
            false,
            false,
        ),
        (
            "status",
            "component App\n  view\n    column\n      canvas surface=tile width=40 height=40\n      text \"Ready\" role=\"status\"\n",
            true,
            false,
        ),
        (
            "inert",
            "component App\n  state held = false\n  view\n    column inert=held\n      canvas surface=tile width=40 height=40\n",
            false,
            true,
        ),
        (
            "both",
            "component App\n  state held = false\n  view\n    column inert=held\n      canvas surface=tile width=40 height=40\n      text \"Ready\" role=\"status\"\n",
            true,
            true,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let config = Configuration::for_plan(&plan, true);
        assert_eq!(config.status_announcements, want_status, "{name}");
        assert_eq!(config.authored_inert, want_inert, "{name}");
        for (label, kind) in [
            ("canvas", ResidentKind::Canvas),
            ("canvas-calls", ResidentKind::CanvasCalls),
        ] {
            let defines = config.resident_swift_defines(kind);
            let has = |flag: &str| defines.windows(2).any(|pair| pair == ["-D", flag]);
            assert_eq!(has("STATUS_ANNOUNCEMENTS"), want_status, "{name} {label}");
            assert_eq!(has("AUTHORED_INERT"), want_inert, "{name} {label}");
        }
    }
}

#[cfg(unix)]
#[test]
fn canvas_archives_use_the_snapshot_with_a_workspace_wrapper_configured() {
    use std::{env, process::Command};

    const CHILD: &str = "EXACT_TEST_CANVAS_WRAPPER";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "build::canvas::tests::canvas_archives_use_the_snapshot_with_a_workspace_wrapper_configured",
            ])
            .env(CHILD, "1")
            .env("RUSTC_WORKSPACE_WRAPPER", "/usr/bin/env")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let workspace = env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("canvas-wrapper-{}", std::process::id()));
    fs::create_dir(&workspace).unwrap();
    let _cleanup = prebuilt::Building(workspace.clone());
    fs::create_dir_all(workspace.join("toolchain/device")).unwrap();
    let input = catalogue::REMAP_WRAPPER;
    fs::copy(root().join(input), workspace.join(input)).unwrap();
    let manifest = workspace.join("Cargo.toml");
    fs::write(&manifest, "[package]\nname = 'canvas-probe'\nversion = '0.0.0'\n[lib]\npath = 'lib.rs'\ncrate-type = ['staticlib']\n").unwrap();
    let source = workspace.join("wrapper-source.rs");
    fs::write(
        &source,
        r#"
#[no_mangle]
pub extern "C" fn canvas_source() -> *const u8 { file!().as_ptr() }
"#,
    )
    .unwrap();
    fs::write(workspace.join("lib.rs"), format!("include!({source:?});\n")).unwrap();
    let version = run("rustc", &strings(&["-vV"])).unwrap();
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    let wrapper = workspace.join(catalogue::REMAP_WRAPPER);
    let original = fs::read(&wrapper).unwrap();
    let configuration = Configuration::for_plan(
        &contract::compile("component App\n  view\n    text \"Canvas\"\n").unwrap(),
        true,
    );
    for kind in [ResidentKind::Canvas, ResidentKind::CanvasCalls] {
        fs::write(&wrapper, &original).unwrap();
        let target = workspace.join(kind.calls().to_string());
        let mut args = cargo_args(
            &["build", "--message-format=json-render-diagnostics"],
            host,
            &target,
            &manifest,
            &configuration.rust_flags(Host::Resident(kind), true),
        )
        .unwrap();
        if !kind.calls() {
            let mut seed = Command::new("cargo");
            seed.env_remove("RUSTC_WRAPPER");
            let refusal = catalogue::run_recipe_command(&workspace, seed, "cargo", &args)
                .unwrap_err()
                .to_string();
            assert!(
                refusal.contains("toolchain/device/remap-rustc /usr/bin/env ")
                    && (refusal.contains("env: illegal option -- p")
                        || refusal.contains("env: unrecognized option '--print'")),
                "{refusal}"
            );
        }
        let cargo = catalogue::device_cargo(&workspace, &target, &mut args).unwrap();
        fs::write(&wrapper, "#!/bin/sh\necho live wrapper >&2\nexit 73\n").unwrap();
        let output = catalogue::run_recipe_command(&workspace, cargo, "cargo", &args).unwrap();
        let archive = product_archive(&output, &manifest).unwrap();
        let bytes = fs::read(archive).unwrap();
        let remapped = b"exact3/wrapper-source.rs";
        assert!(bytes
            .windows(remapped.len())
            .any(|window| window == remapped));
    }
}

#[test]
fn resident_canvas_captures_presses_without_a_reader_in_the_initial_plan() {
    let plan = contract::compile(include_str!("../../tests/canvas/resident/app.contract")).unwrap();
    let standalone = Host::Standalone {
        ibex_carrier: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    for host in [
        standalone,
        Host::Resident(ResidentKind::Canvas),
        Host::Resident(ResidentKind::CanvasCalls),
    ] {
        let resident = matches!(host, Host::Resident(_));
        let config = Configuration::for_plan(&plan, resident);
        let rust = config.rust_flags(host, true);
        let swift = config
            .swift_input_flags()
            .any(|flag| flag == "CANVAS_FIELD_EVENTS");
        assert_eq!(rust.contains("exact_press_detail"), resident);
        assert_eq!(rust.contains("exact_canvas_field_events"), resident);
        assert_eq!(swift, resident);
    }
}

#[test]
fn a_development_host_takes_the_keys_of_the_apps_canvas() {
    for (attributes, chosen) in [
        ("", (false, false)),
        ("tabindex=0 keydown=hear", (true, false)),
        ("tabindex=0 keydown=hear inputmode=\"text\"", (true, true)),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state last = ""
  action hear(key: string):
    last = key
  view:
    canvas surface=rectangle(2) width=12 height=12 {attributes}
"#
        ))
        .unwrap();
        for resident in [false, true] {
            let config = Configuration::for_plan(&plan, resident);
            assert_eq!(
                (config.key_canvas, config.canvas_keyboard),
                chosen,
                "{attributes} {resident}"
            );
            assert_eq!(config.field_keys, chosen.0, "{attributes}");
        }
    }
}

#[test]
fn canvas_composition_uses_the_shown_native_entry() {
    for handler in ["input=edit", "compositionend=finish"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state text = ""
  action edit(value: string, e: InputEvent):
    text = value
  action finish(value: string):
    text = value
  view:
    column:
      canvas surface=rectangle(2) width=12 height=12
      input value=text {handler} aria-label="Word"
"#
        ))
        .unwrap();
        let config = Configuration::for_plan(&plan, false);
        assert!(
            config
                .swift_input_flags()
                .any(|f| f.contains("CANVAS_FIELD_EVENTS")),
            "{handler}"
        );
        assert!(config
            .rust_flags(
                Host::Standalone {
                    ibex_carrier: false,
                    app_http: false,
                    app_upload: false,
                    app_download: false,
                    app_secrets: false,
                },
                false
            )
            .contains("exact_canvas_field_events"));
    }
}

#[test]
fn popover_side_matches_the_resident_and_canvas_archive() {
    let plan = crate::build::scene_headers::panel(r#"position-anchor="--word""#);
    let fixed = Host::Standalone {
        ibex_carrier: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    let flags = Configuration::for_plan(&plan, false).rust_flags(fixed, false);
    assert!(flags.contains("exact_popover_side"), "{flags}");
    assert!(flags.contains("exact_popover_anchor"), "{flags}");
}
