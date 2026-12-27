//! The watch app inside the iPhone app (LLP 1126.002 D7, D10).
use super::*;
use exact_apple_stamp::plist::PlistOptions;
use serde_json::{json, Value};

/// The first watchOS on arm64.
const MINIMUM_OS: &str = "26.0";

/// `Watch/<Name>.app`, from the name of the phone's bundle.
pub(crate) fn path(phone: &Path) -> PathBuf {
    Path::new("Watch").join(phone.file_name().unwrap_or_default())
}

struct Platform {
    sdk: &'static str,
    name: &'static str,
    target: &'static str,
    suffix: &'static str,
}

fn platform(simulator: bool) -> Platform {
    if simulator {
        Platform {
            sdk: "watchsimulator",
            name: "WatchSimulator",
            target: "aarch64-apple-watchos-sim",
            suffix: "-simulator",
        }
    } else {
        Platform {
            sdk: "watchos",
            name: "WatchOS",
            target: "aarch64-apple-watchos",
            suffix: "",
        }
    }
}

fn info(phone: &PlistOptions, platform: &Platform) -> Value {
    let mut info = json!({
        "CFBundleIdentifier": format!("{}.watchkitapp", phone.bundle_id),
        "CFBundleName": phone.bundle_name,
        "CFBundleDisplayName": phone.display_name.as_ref().unwrap_or(&phone.bundle_name),
        "CFBundleExecutable": phone.executable_name,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": phone.short_version,
        "CFBundleVersion": phone.build_version,
        "CFBundleSupportedPlatforms": [platform.name],
        "DTPlatformName": platform.sdk,
        "MinimumOSVersion": MINIMUM_OS,
        "UIDeviceFamily": [4],
        "WKApplication": true,
        "WKCompanionAppBundleIdentifier": phone.bundle_id,
        "WKRunsIndependentlyOfCompanionApp": true,
    });
    publication::declare_languages(&mut info, phone);
    info
}

/// What a built iPhone app gives its watch app: the names, the versions and the ID.
pub(crate) fn given(phone: &Path) -> Result<PlistOptions> {
    let path = phone.join("Info.plist").display().to_string();
    let read = strings(&["-convert", "json", "-o", "-", &path]);
    let plist: Value = serde_json::from_str(&run("/usr/bin/plutil", &read)?)?;
    let text = |key: &str| plist[key].as_str().map(str::to_owned);
    let need = |key: &str| text(key).ok_or_else(|| format!("the iPhone app has no {key}"));
    let mut given = PlistOptions::minimal(need("CFBundleIdentifier")?, need("CFBundleName")?);
    given.display_name = text("CFBundleDisplayName");
    given.executable_name = need("CFBundleExecutable")?;
    given.short_version = need("CFBundleShortVersionString")?;
    given.build_version = need("CFBundleVersion")?;
    Ok(given)
}

/// The Info.plist of the watch app of an iPhone app on a simulator.
pub(crate) fn simulator_info(phone: &PlistOptions) -> Value {
    info(phone, &platform(true))
}

/// Refuse before the phone's link, which takes minutes.
pub(super) fn require_target(simulator: bool) -> Result<()> {
    let target = platform(simulator).target;
    let library = run(
        "rustc",
        &strings(&["--print", "target-libdir", "--target", target]),
    )?;
    reject_if!(!Path::new(library.trim()).is_dir() =>
        Failure::environment(format!("The watch app needs a Rust target. Run `rustup target add {target}`.")));
    Ok(())
}

fn session(platform: &Platform, settings: bool) -> Result<PathBuf> {
    let target = platform.target;
    let base = Path::new("target/skelios");
    let mut args = rust_archive_in(target, "target/skelios/rust-watch", "exact-apple-session");
    if settings {
        push_rustflags(&mut args, &["--cfg", "exact_root_settings"]);
    }
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), base, &mut args)?;
    cargo.env("WATCHOS_DEPLOYMENT_TARGET", MINIMUM_OS);
    core_product::run_archive(cargo, &args, "exact_apple_session")
}

/// Build the watch app into the phone's bundle, before the phone's signature seals it.
pub(super) fn package(ctx: &swift_link::SwiftLinkInputs<'_>, phone: &PlistOptions) -> Result<()> {
    let_or_return!(Some(entry) = &ctx.own.watch => Ok(()));
    let watch = Watch {
        entry,
        plan: &plan(ctx.app_dir, entry)?,
        phone,
        simulator: ctx.options.simulator,
    };
    let bundle = ctx.bundle.join(path(ctx.bundle));
    watch.build(&bundle, &ctx.out.join("watch"), ctx.swift_cache_root)
}

pub(crate) fn plan(app: &Path, entry: &contract::WatchEntry) -> Result<exact_plan::Plan> {
    contract::watch::compile_drawn(app, entry)
        .map_err(|errors| Failure::check(contract::format_compile_errors(&errors)))
}

/// Build the watch app of an iPhone app on a simulator that does not carry it.
pub(crate) fn for_host(
    entry: &contract::WatchEntry,
    plan: &exact_plan::Plan,
    phone: &PlistOptions,
    out: &Path,
) -> Result<PathBuf> {
    require_target(true)?;
    let watch = Watch {
        entry,
        plan,
        phone,
        simulator: true,
    };
    let bundle = out.join("Watch.app");
    if bundle.exists() {
        fs::remove_dir_all(&bundle)?;
    }
    watch.build(&bundle, &out.join("work"), out)?;
    Ok(bundle)
}

struct Watch<'a> {
    entry: &'a contract::WatchEntry,
    plan: &'a exact_plan::Plan,
    phone: &'a PlistOptions,
    simulator: bool,
}

impl Watch<'_> {
    fn build(&self, bundle: &Path, work: &Path, swift_cache_root: &Path) -> Result<()> {
        let Self {
            entry, plan, phone, ..
        } = self;
        let platform = platform(self.simulator);
        let archive = session(&platform, plan.root_settings_required())?;
        publication::prepare_extension(bundle, &info(phone, &platform))?;
        fs::write(bundle.join("watch.plan"), plan.encode())?;
        fs::create_dir_all(work)?;
        fs::write(work.join("Scene.h"), exact_scene::C_HEADER)?;
        let scene = work.join("Scene.swift");
        fs::write(&scene, exact_scene::SWIFT)?;

        let sdk = sdk_tool(
            "xcrun",
            &strings(&["--sdk", platform.sdk, "--show-sdk-path"]),
        )?;
        let triple = format!("arm64-apple-watchos{MINIMUM_OS}{}", platform.suffix);
        let executable = bundle.join(&phone.executable_name);
        let mut args = strings(&["--sdk", platform.sdk]);
        args.extend(swift_link::optimized_module(
            "ExactWatch",
            "5",
            &sdk,
            &triple,
        ));
        let mut sources = vec!["WatchApp", "WatchDriver"];
        if !entry.sync.is_empty() {
            args.extend(strings(&["-D", "WATCH_SYNC"]));
            sources.push("PhoneLink");
        }
        args.extend([
            "-I".into(),
            work.display().to_string(),
            "-import-objc-header".into(),
            root().join("apple/include/Session.h").display().to_string(),
            scene.display().to_string(),
        ]);
        args.extend(sources.iter().map(|name| {
            let file = root().join(format!("apple/watch/{name}.swift"));
            file.display().to_string()
        }));
        args.extend([
            archive.display().to_string(),
            "-Xlinker".into(),
            "-dead_strip".into(),
            "-o".into(),
            executable.display().to_string(),
        ]);
        run_swift(&args, swift_cache_root)?;
        publication::finish_extension(bundle, &executable, self.simulator)
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
