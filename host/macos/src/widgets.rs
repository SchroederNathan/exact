//! A Mac app's own or Contract WidgetKit extension (LLP 1126.000 D11, LLP 1126.001 WP16).
use super::*;
use crate::plist::string_entry;
use std::process::Command;

/// The extension only needs its own group. A team-prefixed group uses the
/// same signature as the app. A group. identifier needs two profiles.
pub(super) fn group(
    manifest: &contract::Manifest,
    packages: &local::Packages,
    id: &str,
) -> Option<String> {
    packages.declared_widgets().filter(|w| w.saves_values())?;
    let groups = plan::app_groups(manifest, None);
    let prefix = groups
        .iter()
        .find_map(|g| g.split_once('.').filter(|(team, _)| *team != "group"))
        .map_or("group", |(team, _)| team);
    Some(format!("{prefix}.{id}.widgets"))
}

pub(super) fn app_links(packages: &local::Packages, group: Option<&str>, swift: &mut String) {
    if let (Some(declared), Some(group)) = (packages.declared_widgets(), group) {
        swift.push_str(declared.app_swift());
        swift.push_str(&format!("let macWidgetGroup = {group:?}\n"));
    }
}

pub(super) fn embed(
    packages: &local::Packages,
    contents: &Path,
    config: &MacosAppConfig,
    group: Option<&str>,
    sdk: &str,
    (work, stage): (&Path, &Path),
    options: &MacosBuildOptions,
    app_code: Option<&exact_apple_tool::build::app_code::Build<'_>>,
) -> Result<(), String> {
    let Some(widgets) = packages.mac_widgets.as_deref() else {
        return Ok(());
    };
    let triple = swift_target_triple(&config.minimum_os);
    let driver = swift_driver(&triple, sdk);
    let bundle = contents.join("PlugIns/ExactWidgets.appex");
    let root = bundle.join("Contents");
    let resources = root.join("Resources");
    let bin = root.join("MacOS");
    for dir in [&resources, &bin] {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let id = format!("{}.widgets", config.bundle_id);
    let mut info =
        String::from(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>"#);
    for (key, value) in [
        ("CFBundleIdentifier", id.as_str()),
        ("CFBundleExecutable", "ExactWidgets"),
        ("CFBundlePackageType", "XPC!"),
        ("CFBundleName", &config.name),
        ("CFBundleDisplayName", &config.name),
        ("CFBundleVersion", &config.build_number),
        ("CFBundleShortVersionString", &config.version),
        ("LSMinimumSystemVersion", &config.minimum_os),
    ] {
        string_entry(&mut info, key, value);
    }
    info.push_str("<key>NSExtension</key><dict><key>NSExtensionPointIdentifier</key><string>com.apple.widgetkit-extension</string></dict></dict></plist>");
    fs::write(root.join("Info.plist"), info).map_err(|e| e.to_string())?;
    let generated = work.join("widgets");
    let (mut args, choices) = match widgets {
        local::MacWidgets::Own(files) => {
            files
                .copy_resources(&resources)
                .map_err(|e| e.to_string())?;
            if !files.catalogs.is_empty() {
                package::checked(
                    Command::new("/usr/bin/xcrun")
                        .args([
                            "actool",
                            "--platform",
                            "macosx",
                            "--target-device",
                            "mac",
                            "--minimum-deployment-target",
                            &config.minimum_os,
                            "--compile",
                        ])
                        .arg(&resources)
                        .args(&files.catalogs),
                    "compile Mac widget assets",
                )?;
            }
            let mut args = driver;
            args.extend(strings(&[
                "-O",
                "-parse-as-library",
                "-module-name",
                "ExactWidgets",
            ]));
            args.extend(path_args(files.swift.clone()));
            (args, false)
        }
        local::MacWidgets::Declared(declared) => {
            let (mut args, choices) = declared.module(&generated, &resources, sdk, &triple)?;
            let settings = generated.join("WidgetGroup.swift");
            let value = group.map_or("nil".into(), |id| format!("{id:?}"));
            let mut swift = format!("let macWidgetGroup: String? = {value}\n");
            // The AppKit style reader shares the app's measurement ABI. A widget
            // contains no native form controls, so there are no samples to supply.
            swift.push_str(crate::links::CONTROL_METRICS);
            swift.push_str("}\n");
            if declared.requires_secrets() {
                args.extend(strings(&["-D", "EXACT_WIDGET_AUTH"]));
                args.extend(path_args([
                    exact_apple_tool::root().join("apple/native-views/HttpSender.swift")
                ]));
                swift.push_str(exact_apple_tool::build::http_reader_link(false));
            }
            if declared.has_refresh() {
                args.extend(path_args([
                    exact_apple_tool::root().join("apple/widget/WidgetRefresh.swift")
                ]));
                if declared.has_library_refresh() {
                    let kinds = declared
                        .library_refresh_kinds()
                        .iter()
                        .map(|k| format!("{k:?}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    swift.push_str(&format!(
                        "import Foundation\nprivate let libraryWidgetKinds: Set<String> = [{kinds}]\n\
                         func refreshWidget(_ kind: String, at date: Date) -> String? {{\n  \
                         libraryWidgetKinds.contains(kind) ? refreshLibraryWidget(kind, at: date) : refreshScriptWidget(kind, at: date)\n}}\n"
                    ));
                }
            } else if !declared.has_library_refresh() {
                swift.push_str("import Foundation\nfunc refreshWidget(_: String, at: Date) -> String? { nil }\n");
            }
            fs::write(&settings, swift).map_err(|e| e.to_string())?;
            let archive = exact_apple_tool::build::mac_widget_archive(
                macos_target_triple(),
                &config.minimum_os,
                options.release,
                declared.has_refresh(),
                declared.requires_secrets(),
                declared.has_library_refresh(),
                declared.library_http(),
            )
            .map_err(|e| e.to_string())?;
            args.extend(path_args([settings, archive]));
            if declared.has_library_refresh() {
                let code =
                    app_code.ok_or("missing compiled app code build for Mac widget extension")?;
                let (objects, flags) = code.objects_with_flags(options.release)?;
                args.extend(path_args(objects));
                args.extend(flags);
            }
            args.extend(strings(&["-Xlinker", "-dead_strip"]));
            if group.is_some() {
                reload_library(contents, driver, work)?;
            }
            (args, choices)
        }
    };
    args.push("-application-extension".into());
    if options.release {
        args.extend(strings(&["-g", "-emit-executable", "-emit-module-path"]));
        args.push(work.join("ExactWidgets.swiftmodule").display().to_string());
    }
    args.extend(["-o".into(), bin.join("ExactWidgets").display().to_string()]);
    run_swift(&args, work).map_err(|e| e.to_string())?;

    if choices {
        exact_apple_tool::mac_widgets::extract(
            &generated,
            &resources,
            sdk,
            &triple,
            &config.minimum_os,
        )?;
    }
    if options.release {
        let symbols = stage.join("symbols");
        fs::create_dir_all(&symbols).map_err(|e| e.to_string())?;
        fs::rename(
            bin.join("ExactWidgets.dSYM"),
            symbols.join("ExactWidgets.dSYM"),
        )
        .map_err(|e| format!("collect widget symbols: {e}"))?;
        run_tool!("strip", "-S", "-x", bin.join("ExactWidgets") => "strip widget extension")?;
    }
    Ok(())
}

pub(super) fn shared_groups<'a>(
    packages: &local::Packages,
    groups: &'a [&'a str],
    generated: &'a Option<&'a str>,
) -> &'a [&'a str] {
    match packages.mac_widgets.as_deref() {
        Some(local::MacWidgets::Own(_)) => groups,
        Some(local::MacWidgets::Declared(_)) => generated.as_slice(),
        None => &[],
    }
}

pub(super) fn entitlements(
    packages: &local::Packages,
    contents: &Path,
    config: &MacosAppConfig,
    groups: &[&str],
    group: Option<&str>,
    stage: &Path,
    options: &MacosBuildOptions,
) -> Result<Option<PathBuf>, String> {
    if packages.mac_widgets.is_none() {
        return Ok(None);
    }
    let groups = shared_groups(packages, groups, &group);
    let id = format!("{}.widgets", config.bundle_id);
    let mut grants = local::Packages::default();
    grants.entitlements.insert("com.apple.security.app-sandbox");
    let authenticated = packages
        .declared_widgets()
        .is_some_and(|w| w.requires_secrets());
    let library_http = packages
        .declared_widgets()
        .is_some_and(|w| w.library_http());
    if authenticated || library_http {
        grants
            .entitlements
            .insert("com.apple.security.network.client");
    }
    if authenticated {
        // The Apple HTTP sender connects URLSession to a single-use loopback relay.
        grants
            .entitlements
            .insert("com.apple.security.network.server");
    }
    let plist = crate::plist::bundle_entitlements(
        &grants,
        &id,
        !options.release,
        groups,
        authenticated.then_some(config.bundle_id.as_str()),
    );
    let path = if options.unsigned {
        contents.join("PlugIns/ExactWidgets.appex/Contents/Resources/ExactWidgets.entitlements")
    } else {
        stage.join("ExactWidgets.entitlements")
    };
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&path, plist).map_err(|e| e.to_string())?;
    Ok((!options.unsigned).then_some(path))
}

fn reload_library(contents: &Path, mut args: Vec<String>, work: &Path) -> Result<(), String> {
    let frameworks = contents.join("Frameworks");
    fs::create_dir_all(&frameworks).map_err(|e| e.to_string())?;
    args.extend(strings(&[
        "-emit-library",
        "-Osize",
        "-module-name",
        "ExactWidgetReload",
        "-Xlinker",
        "-install_name",
        "-Xlinker",
        "@rpath/ExactWidgetReload.dylib",
    ]));
    args.push(
        root()
            .join("apple/widgets/MacReload.swift")
            .display()
            .to_string(),
    );
    args.push("-o".into());
    args.push(
        frameworks
            .join("ExactWidgetReload.dylib")
            .display()
            .to_string(),
    );
    run_swift(&args, work).map(drop).map_err(|e| e.to_string())
}
