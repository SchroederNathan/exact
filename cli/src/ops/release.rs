//! Release distribution, setup, offline symbolication, and exact2 migration CLI handlers
//! (`LLP 1209.002` D1–D3, `LLP 1209.004` D1–D2, `LLP 1209.008` D1/D4).

#[cfg(windows)]
use exact_android_tool::windows_host as android;
#[cfg(any(unix, test))]
mod build_log;
mod expressions;
mod installed;
mod macos;
mod push;
#[path = "sets.rs"]
mod sets;
mod setup;
#[path = "store.rs"]
mod store;
pub(super) mod windows;
mod xcode;
use macos::build_macos;
pub(super) use macos::macos_build_refusal;
pub use push::push;
pub use setup::*;
pub use store::publish;

use super::check_admit::{self as admit, check_source_fix, source_finding};
use exact_apple_stamp::classify::{classify_with_manifest, ClassifyRequest, DevelopmentHost};
use exact_apple_stamp::host_manifest::{HostPackManifest, HostPartPin, HOST_MANIFEST_REL_PATH};
use exact_apple_stamp::plist::{self, info_keys, BundleOverrides};
use exact_apple_stamp::stamp::{assemble, LinkModules, PrepareSigner, StampRequest, Tools};
use exact_apple_stamp::{SdkTarget, StepEvent};
use exact_apple_tool::build::module_pack;
use exact_apple_tool::developer_dir::{self, has_sdk};
use exact_apple_tool::sign;
use exact_delivery::{check_beta_ota_evolution, symbolicate as resolve_fault, EvolutionManifest};
use exact_diag::{ids, Applicability, Diagnostic, Fix};
use exact_op::{Outcome, Request, Verdict};
use exact_toolchain_api::{
    plan_host_target, DistributionProfile, HostBuildMode, HostEnvironment, Refusal,
    ReleasePlatform, Target, BETA_OS_SUPPORT_POLICY, STABILITY_INVENTORY, TARGET,
};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;
use xcode::{xcode_not_selected, xcode_sdk};

/// Emits one structured NDJSON build-step progress event on `stderr` (`LLP 1172.010` E5, `LLP 1242` D6).
fn emit_step_event(event: &StepEvent) {
    if let Ok(line) = serde_json::to_string(event) {
        let mut err = std::io::stderr().lock();
        let _ = writeln!(err, "{line}");
        let _ = err.flush();
    }
}

/// Refusal emitted when code signing is requested on a host without Apple `/usr/bin/codesign`.
pub fn signing_unavailable(host_tag: &str) -> Diagnostic {
    signing_refusal(format!(
        "Apple codesign is unavailable on `{host_tag}`; pass `--unsigned` to emit an unsigned .app bundle and entitlements.plist"
    ))
}

fn signing_refusal(message: String) -> Diagnostic {
    Diagnostic::new(ids::BUILD_SIGNING_UNAVAILABLE, message)
        .lost("No iOS app bundle was produced.")
        .fix(Fix::command(
            "Stamp an unsigned development .app bundle",
            Applicability::PossiblyWrong,
            ["exact", "build", "ios", "--unsigned"],
        ))
}

fn host_pin(core: &exact_toolchain::Manifest, part: &str) -> Option<HostPartPin> {
    core.parts.get(part).map(|p| HostPartPin {
        part: part.into(),
        sha256: p.sha256.clone(),
        archive_bytes: p.archive_bytes,
    })
}

fn load_host_metadata_for_plan(
    request: &Request,
    sdk: SdkTarget,
) -> Result<(HostPackManifest, Option<HostPartPin>), String> {
    if let Some(dir) = request.string("host-pack") {
        if request.flag("plan") {
            let (root, commit, pin) = resolve_host_pack_for_stamp(request, sdk)?;
            let unpinned = request.flag("allow-unpinned-host-pack");
            let host = HostPackManifest::load_and_verify(&root, commit.as_deref(), unpinned, sdk)
                .map_err(|e| e.to_string())?;
            host.stage_resources(None).map_err(|e| e.to_string())?;
            return Ok((host.manifest, pin));
        }
        let path = request.cwd.join(dir).join(HOST_MANIFEST_REL_PATH);
        let manifest = HostPackManifest::load_metadata_only(&path).map_err(|e| e.to_string())?;
        return Ok((manifest, None));
    }
    let Some(root) = std::env::var_os("EXACT_TOOLCHAIN_ROOT").map(PathBuf::from) else {
        return Ok((HostPackManifest::default_for(sdk), None));
    };
    let core = exact_toolchain::manifest(&root).map_err(|e| e.to_string())?;
    let part = sdk.part_name();
    let pin = host_pin(&core, part);
    let embedded = root.join(format!("share/host-manifests/{part}.json"));
    let cached = root
        .parent()
        .zip(pin.as_ref())
        .map(|(cache, p)| cache.join(&p.sha256).join(HOST_MANIFEST_REL_PATH));
    for path in [Some(embedded), cached].into_iter().flatten() {
        if path.is_file() {
            let m = HostPackManifest::load_metadata_only(&path).map_err(|e| e.to_string())?;
            return Ok((m, pin));
        }
    }
    Ok((HostPackManifest::default_for(sdk), pin))
}

fn resolve_host_pack_for_stamp(
    request: &Request,
    sdk: SdkTarget,
) -> Result<(PathBuf, Option<String>, Option<HostPartPin>), String> {
    if let Some(dir) = request.string("host-pack") {
        let core_commit = std::env::var_os("EXACT_TOOLCHAIN_ROOT")
            .map(PathBuf::from)
            .map(|root| exact_toolchain::manifest(&root).map(|m| m.commit))
            .transpose()
            .map_err(|e| e.to_string())?;
        return Ok((request.cwd.join(dir), core_commit, None));
    }
    installed_host_pack(&request.cwd, sdk, emit_step_event)
}

pub(super) fn installed_host_pack(
    app: &Path,
    sdk: SdkTarget,
    emit: impl Fn(&StepEvent),
) -> Result<(PathBuf, Option<String>, Option<HostPartPin>), String> {
    let Some(root) = std::env::var_os("EXACT_TOOLCHAIN_ROOT").map(PathBuf::from) else {
        return Err(
            "no `--host-pack <dir>` supplied and no packed toolchain in `EXACT_TOOLCHAIN_ROOT`"
                .into(),
        );
    };
    let core = exact_toolchain::manifest(&root).map_err(|e| e.to_string())?;
    let usage = match sdk {
        SdkTarget::Device => exact_toolchain::Use::IosDeviceStamp,
        SdkTarget::Simulator => exact_toolchain::Use::IosSimStamp,
    };
    let part_name = sdk.part_name();
    emit(&StepEvent::start("fetch-host"));
    let t = Instant::now();
    let installed =
        exact_toolchain::install_core_parts(&root, &core, usage, app).map_err(|e| e.to_string())?;
    let entry = installed
        .get(part_name)
        .ok_or_else(|| format!("toolchain did not install `{part_name}`"))?;
    let status = if entry.fetched_bytes > 0 {
        "rebuilt"
    } else {
        "reused"
    };
    emit(&StepEvent::done(
        "fetch-host",
        status,
        t.elapsed().as_millis() as u64,
    ));
    let pin = host_pin(&core, part_name);
    Ok((entry.directory.clone(), Some(core.commit), pin))
}

fn build_ios(
    request: &Request,
    profile: DistributionProfile,
    manifest: Option<&contract::Manifest>,
) -> Outcome {
    let release = request.flag("release");
    let planning = release || request.flag("plan");
    let refuse = |message: String, fix: &str, argv: &[&str]| {
        let lost = if planning {
            "No iOS build plan or bundle was produced."
        } else {
            "No iOS development bundle was stamped."
        };
        Outcome::refused(vec![Diagnostic::new(ids::BUILD_STAMP_REFUSED, message)
            .lost(lost)
            .fix(Fix::command(fix, Applicability::None, argv.iter().copied()))])
    };
    let help = ["exact", "help", "build"];
    let plan = ["exact", "build", "ios", "--plan", "--json"];
    let sdk = match SdkTarget::parse(request.string("sdk").unwrap_or("device")) {
        Ok(s) => s,
        Err(e) => return refuse(e.message, "Use --sdk device or --sdk simulator", &help),
    };
    if let Some(refusal) = super::check::browser_refusal(request, manifest) {
        return refusal;
    }
    let unsigned = request.flag("unsigned");
    let device_signing = request.string("sign-identity").is_some();
    if cfg!(windows) && !planning && (device_signing || (sdk == SdkTarget::Device && !unsigned)) {
        let missing = Diagnostic::new(ids::BUILD_SIGNING_UNAVAILABLE, WINDOWS_IOS)
            .lost("No iOS app bundle was produced.");
        let mut argv = plan.to_vec();
        argv.extend(["--sdk", sdk.as_str(), "--profile", profile.as_str()]);
        let fix = Fix::command("Inspect the iOS plan", Applicability::None, argv);
        return Outcome::refused(vec![missing.fix(fix)]);
    }
    if device_signing && !cfg!(target_os = "macos") {
        return Outcome::refused(vec![signing_unavailable(current_target().tag())]);
    }
    if sdk == SdkTarget::Device && !planning && !unsigned && !device_signing {
        return Outcome::refused(vec![signing_refusal(
            "Use --sign-identity and --provisioning-profile for local development on macOS or pass --unsigned and sign externally.".into(),
        )]);
    }
    if cfg!(windows) && !planning {
        return windows_ios_refusal();
    }
    let allow_unpinned = request.flag("allow-unpinned-host-pack");
    let host_target = current_target();
    let env = detect_host_env(ReleasePlatform::Ios);

    let pack_help = "Check --host-pack <dir> or use a packed toolchain";
    let dev_pack = match (!release)
        .then(|| load_host_metadata_for_plan(request, sdk))
        .transpose()
    {
        Ok(v) => v,
        Err(e) => return refuse(e, pack_help, &help),
    };

    let (classification, manifest) = match classify_with_manifest(&ClassifyRequest {
        app_dir: &request.cwd,
        overrides: BundleOverrides {
            bundle_id: request.string("bundle-id"),
            version: request.string("version"),
            build_number: request.string("build-number"),
        },
        sdk,
        host_target,
        host_env: env,
        development_host: dev_pack.as_ref().map(|(manifest, pin)| DevelopmentHost {
            manifest,
            part_pin: pin.as_ref(),
        }),
        keeps_secrets: exact_apple_tool::build::keeps_secrets(&request.cwd),
    }) {
        Ok(c) => c,
        Err(e) if e.code == "stamp.compile-failed" => {
            return contract::module_findings(&request.cwd, "ios")
                .map_or_else(|| source_finding("ios", e.message), Outcome::refused);
        }
        Err(e) => return refuse(e.message, "Inspect app.contract and app.json", &plan),
    };

    if let Err(finding) = exact_apple_tool::build::check_worlds(&request.cwd, &manifest.json) {
        return Outcome::refused(vec![finding]);
    }

    let module_link = classification.module_link
        && matches!(
            profile,
            DistributionProfile::AppDrop | DistributionProfile::Direct
        );
    let archive = sdk == SdkTarget::Device && profile == DistributionProfile::AppDrop;
    if planning {
        let flavor = classification.flavor.as_str();
        let sdk = sdk.as_str();
        let prefix = format!("build ios --plan ({flavor}, {sdk})");
        let host = classification.host.as_ref();
        let mut summary = if module_link {
            format!(
                "build ios --plan ({sdk}): link the app with the installed module SDK and Xcode"
            )
        } else if let Some(host) = host.filter(|_| classification.stampable) {
            format!("{prefix}: stampable onto {}", host.host_id)
        } else {
            let count = classification.native_reasons.len();
            format!("{prefix}: native binary required ({count} blocker(s))")
        };
        for reason in &classification.native_reasons {
            summary.push('\n');
            summary.push_str(&reason.detail);
        }
        let mut outcome = Outcome::new(
            json!({
                "target": "ios",
                "release": release,
                "flavor": flavor,
                "sdk": sdk,
                "profile": profile.as_str(),
                "build_mode": classification.build_mode,
                "permits_native_code_ota": profile.permits_native_code_ota(),
                "distributable": false,
                "stampable": classification.stampable,
                "module_link": module_link,
                "plan_digest": classification.plan_digest,
                "host": classification.host,
                "native_reasons": classification.native_reasons,
                "grants": classification.grants,
                "entitlements": classification.entitlements,
                "info_plist": info_keys(&manifest.json, plist::Target::Ios).unwrap_or_default(),
                "privacy_manifest": classification.privacy_manifest,
                "symbol_archive": classification.symbol_archive,
            }),
            summary,
        );
        if cfg!(windows) && !release {
            block_ios(&mut outcome);
        }
        return outcome;
    }

    if !classification.stampable && !module_link {
        let detail = classification
            .native_reasons
            .iter()
            .map(|r| format!("{}: {}", r.kind, r.detail))
            .collect::<Vec<_>>()
            .join("; ");
        return refuse(
            format!("app is not stampable onto prebuilt iOS development host: {detail}"),
            "Inspect structured blockers with --plan --json",
            &plan,
        );
    }

    if module_link && !cfg!(target_os = "macos") {
        return Outcome::refused(vec![Diagnostic::new(
            ids::BUILD_HOST_UNAVAILABLE,
            "An app that links local native code or a custom URL scheme needs macOS with Xcode.",
        )
        .lost("No iOS development bundle was produced.")
        .fix(Fix::command(
            "List what needs the link",
            Applicability::None,
            plan,
        ))]);
    }

    let source_simulator = cfg!(target_os = "macos")
        && sdk == SdkTarget::Simulator
        && request.string("host-pack").is_none()
        && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none();
    let (host_pack_dir, expected_commit, resolved_pin) =
        match resolve_host_pack_for_stamp(request, sdk) {
            Ok(v) => v,
            Err(mut e) if source_simulator => {
                e.push_str(". In a source clone, use `exact dev ios` for the Simulator");
                let fix = "Build and open the app in the Simulator";
                return refuse(e, fix, &["exact", "dev", "ios"]);
            }
            Err(e) => return refuse(e, pack_help, &help),
        };

    let destination = if device_signing {
        "device-signed"
    } else {
        sdk.as_str()
    };
    let out_dir = request
        .string("out")
        .map(|p| request.cwd.join(p))
        .unwrap_or_else(|| request.cwd.join(".exact/build/ios").join(destination));
    let prepare = |entitlements: &_| {
        sign::prepare(
            request,
            sdk,
            module_link,
            &out_dir,
            entitlements,
            exact_toolchain::payload::unsigned_ios_file,
            #[cfg(not(test))]
            sign::development_driver,
            #[cfg(test)]
            tests::development_driver(&request.cwd),
        )
    };
    let stamped = match assemble(
        &StampRequest {
            app_dir: &request.cwd,
            host_pack_dir: &host_pack_dir,
            out_dir: &out_dir,
            sdk,
            host_target,
            host_env: env,
            expected_commit: expected_commit.as_deref(),
            allow_unpinned_host_pack: allow_unpinned,
            bundle_id_override: request.string("bundle-id"),
            version_override: request.string("version"),
            build_number_override: request.string("build-number"),
            part_pin: resolved_pin.as_ref(),
        },
        |ev| emit_step_event(&ev),
        Tools {
            link: module_link.then_some(&module_pack::link as &LinkModules),
            icons: Some(module_pack::stamp_icons),
            prepare_signer: (!unsigned).then_some(&prepare as &PrepareSigner),
            archive,
        },
    ) {
        Err(e) if e.code == "stamp.signing" => {
            return Outcome::refused(vec![signing_refusal(e.to_string())])
        }
        Ok(res) => res,
        Err(e) => {
            return refuse(
                e.to_string(),
                "Inspect host pack and app plan with --plan --json",
                &plan,
            )
        }
    };

    let signed = stamped.product.signed;
    let product = stamped.product.ipa.as_ref().unwrap_or(&stamped.bundle_path);
    Outcome::new(
        json!({
            "target": "ios",
            "release": false,
            "flavor": "development",
            "sdk": sdk.as_str(),
            "profile": profile.as_str(),
            "build_mode": if module_link {"local-xcode"}else{"local-stamp"},
            "permits_native_code_ota": profile.permits_native_code_ota(),
            "distributable": false,
            "stampable": stamped.classification.stampable,
            "module_link": module_link,
            "ipa": stamped.product.ipa,
            "plan_digest": stamped.classification.plan_digest,
            "host": stamped.classification.host,
            "native_reasons": [],
            "grants": stamped.classification.grants,
            "entitlements": stamped.classification.entitlements,
            "privacy_manifest": stamped.classification.privacy_manifest,
            "symbol_archive": stamped.classification.symbol_archive,
            "signed": signed,
            "unpinned_host_pack": stamped.product.unpinned_host_pack,
            "bundle": stamped.bundle_path.display().to_string(),
            "entitlements_path": stamped.entitlements_path.display().to_string(),
            "cohort_path": stamped.cohort_path.display().to_string(),
            "product_path": stamped.product_path.display().to_string(),
            "build_record_path": stamped.build_record_path.display().to_string(),
            "steps": stamped.build_record.steps,
        }),
        format!(
            "build ios ({}, {}): {} {}",
            sdk.as_str(),
            if signed { "signed" } else { "unsigned" },
            if module_link { "linked" } else { "stamped" },
            product.display()
        ),
    )
}

fn profile_refusal(raw: &str, refusal: Refusal) -> Outcome {
    let finding = Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED, refusal.reason).actual(raw);
    Outcome::refused(vec![finding])
}

/// `exact build [host] [--release] [--plan] [--unsigned] ...`: classifies or builds a target artifact.
pub fn build(request: &Request) -> Outcome {
    let mut outcome = build_admitted(request);
    // A refused build leaves the earlier app, which is then easily tested by mistake.
    let refused = Verdict::of(&outcome.findings, false) != Verdict::Pass && !request.flag("plan");
    let default = format!(".exact/build/{}", request.host.unwrap_or("web"));
    let out = request.cwd.join(request.string("out").unwrap_or(&default));
    let built = |p: &PathBuf| matches!(p.extension(), Some(e) if e == "apk" || e == "app");
    let files = std::fs::read_dir(out).into_iter().flatten().flatten();
    let old = files.map(|f| f.path()).find(|p| refused && built(p));
    let note = |p: PathBuf| format!("{} is from an earlier build.", p.display());
    let warning = old.map(|p| Diagnostic::new(ids::CHECK_WARNING, note(p)));
    outcome.findings.extend(warning);
    outcome
}

fn build_admitted(request: &Request) -> Outcome {
    if let Err(reason) = sign::check_inputs(request) {
        return usage(reason);
    }
    let host_str = request.host.unwrap_or("web");
    if request.flag("link-resources")
        && (host_str != "android" || request.string("host-pack").is_none())
    {
        return usage("--link-resources requires android --host-pack STAGE.");
    }
    let release = request.flag("release");
    let manifest = contract::Manifest::read_diagnostics(&request.cwd);
    // A store export takes its icon from `--icon`.
    let packages = manifest
        .as_ref()
        .ok()
        .filter(|_| request.string("store-input").is_none());
    if let Some(Err(why)) = packages.map(|m| m.check_files(&request.cwd, host_str)) {
        return Outcome::refused(vec![Diagnostic::new(ids::CHECK_FINDING, why)]);
    }
    // The prebuilt iOS hosts keep no secrets (LLP 1172.009.000 P9).
    let standalone = contract::Manifest::needs_standalone_build(&manifest, host_str, release)
        || host_str == "ios" && !release && exact_apple_tool::build::keeps_secrets(&request.cwd);
    if standalone {
        let mut target = request.clone();
        target.host = Some(host_str);
        let (checked, tools) = super::check::check_source(&target, "app.contract", false, None);
        if Verdict::of(&checked.findings, request.flag("strict")) != Verdict::Pass {
            return Outcome::refused(checked.findings);
        }
        if host_str == "ios" {
            let mut result = if cfg!(windows) && !release {
                match exact_apple_stamp::classify::standalone_plan(request) {
                    Err(why) => {
                        let title = "Correct the standalone build options and retry";
                        let fix = Fix::command(title, Applicability::None, &request.argv);
                        Outcome::refused(vec![Diagnostic::new(ids::CHECK_FINDING, why).fix(fix)])
                    }
                    Ok(_) if !request.flag("plan") || tools.is_some() => {
                        let mut refusal = windows_ios_refusal();
                        refusal.findings.extend(tools);
                        refusal
                    }
                    Ok((_, mut plan)) => {
                        block_ios(&mut plan);
                        plan
                    }
                }
            } else {
                exact_apple_tool::build::actor::link(request)
                    .unwrap_or_else(|err| err.outcome_of(request.argv.clone()))
            };
            result.findings.extend(checked.findings);
            if let (true, Some(m)) = (result.result.is_object(), packages) {
                let keys = info_keys(&m.json, plist::Target::Ios).unwrap_or_default();
                result.result["info_plist"] = serde_json::json!(keys);
            }
            return result;
        }
    }
    let manifest = manifest.as_ref().ok().filter(|_| !standalone);
    let mut warnings = super::check::build_name_warnings(request);
    warnings.extend(super::check::build_grant_warning(request));
    if request.flag("strict") && !warnings.is_empty() {
        return Outcome::refused(warnings);
    }
    let mut outcome = build_target(request, host_str, manifest);
    outcome.findings.append(&mut warnings);
    outcome
}

fn build_target(
    request: &Request,
    host_str: &str,
    manifest: Option<&contract::Manifest>,
) -> Outcome {
    let platform = match host_str {
        "web" => ReleasePlatform::Web,
        "ios" => ReleasePlatform::Ios,
        "android" => ReleasePlatform::Android,
        "macos" => ReleasePlatform::Macos,
        "windows" => ReleasePlatform::Windows,
        "linux" => return super::linux::build(request),
        other => {
            return Outcome::refused(vec![Diagnostic::new(
                ids::CLI_HOST_UNSUPPORTED,
                format!("unsupported build target `{other}`"),
            )]);
        }
    };
    let profile_raw = request.string("profile").unwrap_or("direct");
    let profile = match DistributionProfile::parse(profile_raw) {
        Ok(p) => p,
        Err(refusal) => return profile_refusal(profile_raw, refusal),
    };
    let release = request.flag("release");
    let dmg = request.flag("dmg");
    if (dmg || request.string("notary-profile").is_some() || request.flag("export-host-pack"))
        && platform != ReleasePlatform::Macos
    {
        return Outcome::refused(vec![Diagnostic::new(
            ids::CLI_HOST_UNSUPPORTED,
            "`--dmg`, `--notary-profile` and `--export-host-pack` require host `macos`",
        )
        .lost("No build was started.")
        .expected("`exact build macos --release [--dmg] [--sign-identity <identity>]`")]);
    }
    if request.string("store-input").is_some() || request.string("expect").is_some() {
        if platform == ReleasePlatform::Android && request.string("host-pack").is_some() {
            return usage("Android store exports do not accept --host-pack.");
        }
        return store::export(request, platform, profile);
    }
    if platform == ReleasePlatform::Web {
        return build_web(request, profile, release);
    }
    if platform == ReleasePlatform::Macos {
        return build_macos(request, profile, release, dmg, manifest);
    }
    if platform == ReleasePlatform::Windows {
        if profile != DistributionProfile::Direct {
            return usage("Use the direct profile for a Windows build plan.");
        }
        for (name, value) in &request.args {
            if value.is_some() && !matches!(*name, "profile" | "out") {
                return usage(format!("Windows builds do not accept --{name}."));
            }
        }
        if request.flag("unsigned") || request.flag("allow-unpinned-host-pack") {
            return usage("Omit --unsigned and --allow-unpinned-host-pack for Windows.");
        }
        return match windows::source_hello(request) {
            true => windows::build(request, profile),
            false => super::windows::build(request),
        };
    }
    build_mobile(request, platform, profile, release, manifest)
}

fn usage(message: impl Into<String>) -> Outcome {
    Outcome::refused(vec![Diagnostic::new(ids::CLI_UNEXPECTED_ARGUMENT, message)
        .lost("No build was started.")
        .fix(super::help::step("build", "Inspect build options"))])
}

fn package_refusal(
    host: &str,
    profile: DistributionProfile,
    release: bool,
    finding: Diagnostic,
) -> Outcome {
    let mut fix = vec!["exact", "build", host, "--plan", "--json"];
    if release {
        fix.extend(["--release", "--profile", profile.as_str()]);
    }
    Outcome::refused(vec![finding
        .lost("No package or symbol archive was produced.")
        .fix(Fix::command(
            "Inspect the build plan",
            Applicability::None,
            fix,
        ))])
}

/// Why `delivery.sh` leaves the app's `delivery.json` out of an APK.
fn no_android_updates(app: &Path) -> Option<String> {
    let bytes = std::fs::read(app.join("delivery.json")).ok()?;
    let file: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    match file["target"].as_str() {
        Some(target) if target != "android-arm64" => {
            Some(format!("The file is for {target}, not android-arm64"))
        }
        _ if cfg!(windows) => Some("A Windows build has no Android update library".into()),
        _ if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() => {
            Some("Only a source checkout has the Android update library".into())
        }
        _ => None,
    }
}

fn build_mobile(
    request: &Request,
    platform: ReleasePlatform,
    profile: DistributionProfile,
    release: bool,
    manifest: Option<&contract::Manifest>,
) -> Outcome {
    let ios = platform == ReleasePlatform::Ios;
    let app_drop = profile == DistributionProfile::AppDrop
        && (!ios
            || SdkTarget::parse(request.string("sdk").unwrap_or("device")).ok()
                == Some(SdkTarget::Device));
    if (ios && profile == DistributionProfile::Play)
        || (!ios && profile == DistributionProfile::AppStore)
        || (!release && profile != DistributionProfile::Direct && !app_drop)
    {
        return usage("Use app-store for an iOS release, play for an Android release, direct for development, or app-drop for device IPAs and Android APKs.");
    }
    if ios && release && request.string("sdk").is_some_and(|sdk| sdk != "device") {
        return usage("An iOS release requires --sdk device.");
    }
    if !ios
        && (request.flag("unsigned")
            || request.flag("allow-unpinned-host-pack")
            || ["sdk", "bundle-id", "version", "build-number"]
                .iter()
                .any(|arg| request.string(arg).is_some()))
    {
        return usage("Android plans do not accept Apple SDK, stamp or bundle options.");
    }
    let pack = request.string("host-pack").filter(|_| !ios);
    if pack.is_some() {
        if release || profile != DistributionProfile::Direct {
            return usage("Use --profile direct and omit --release with an Android host pack.");
        }
        if let Some(refusal) = super::check::browser_refusal(request, manifest) {
            return refusal;
        }
        if !cfg!(windows) {
            return usage("Use an Android host pack only on Windows.");
        }
        if let Err(reason) = exact_android_tool::check_plain_app(&request.cwd) {
            return usage(reason);
        }
    }
    let mut root = pack.map(|dir| request.cwd.join(dir));
    if ios && !release {
        return build_ios(request, profile, manifest);
    }
    if !ios && !request.flag("plan") && !request.cwd.join("app.contract").is_file() {
        if let Err(e) = plan_host(platform, root.as_deref(), Some(&request.cwd)) {
            return host_unavailable(e);
        }
    }
    let (mut check, _) = super::check::check_source(request, "app.contract", false, None);
    if let Some(reason) = (!ios).then(|| no_android_updates(&request.cwd)).flatten() {
        let message = format!("{reason}, so the APK leaves out delivery.json and cannot receive signed updates. See toolchain/guides/app.md.");
        check
            .findings
            .push(Diagnostic::new(ids::CHECK_WARNING, message).actual("delivery.json"));
    }
    if Verdict::of(&check.findings, request.flag("strict")) != Verdict::Pass {
        return Outcome::refused(check.findings);
    }
    let mut outcome = if ios {
        build_ios(request, profile, None)
    } else {
        if let Err(message) = contract::Manifest::read(&request.cwd) {
            return source_finding("android", message);
        }
        Outcome::new(
            json!({
                "target":"android","profile":profile.as_str(),"release":release,
                "permits_native_code_ota":profile.permits_native_code_ota(),
                "privacy_manifest":null, "symbol_archive":null,
            }),
            String::new(),
        )
    };
    if !outcome.findings.is_empty() {
        return outcome;
    }
    let format = match (platform, profile) {
        (ReleasePlatform::Ios, _) => "ipa",
        (_, DistributionProfile::Play) => "aab",
        _ => "apk",
    };
    let host = request.host.unwrap();
    let local_apk = !ios && (profile == DistributionProfile::Direct || app_drop);
    let plan = request.flag("plan");
    let mut blockers = Vec::new();
    let mode = plan_host(platform, root.as_deref(), Some(&request.cwd));
    #[cfg(windows)]
    if local_apk && mode.is_ok() {
        let from_source = root.is_none() && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none();
        if release || profile != DistributionProfile::Direct {
            blockers.push("Windows Android builds require the direct development profile.".into());
        } else if plan && (request.flag("link-resources") || from_source) {
            if let Err(reason) = android::compile(&request.cwd, root.as_deref(), true) {
                blockers.push(reason);
            }
        }
    }

    let resolve = if plan { !cfg!(windows) } else { mode.is_ok() };
    if !local_apk {
        let missing = match (platform, profile) {
            (ReleasePlatform::Ios, DistributionProfile::AppStore) => "Supply a prepared device archive from a Mac with --store-input and its approved digest with --expect.",
            (ReleasePlatform::Ios, DistributionProfile::AppDrop) => "An iOS release requires a per-app catalogue link. Check preview support with exact build ios --profile app-drop --plan --json. If a native binary is required, follow the ios-payload and appdrop steps in toolchain/guides/store.md on a Mac.",
            (ReleasePlatform::Ios, _) => "Building an iOS release from source for this profile requires a per-app catalogue link on macOS with Xcode.",
            (_, DistributionProfile::Play) => "Supply a Play module with --store-input and --expect.",
            _ => "The Android APK packager is unavailable.",
        };
        blockers.push(missing.to_owned());
    } else if resolve && root.is_none() && blockers.is_empty() {
        match installed::builder(request, exact_toolchain::Use::AndroidBuild) {
            Ok(Some(dir)) if !cfg!(windows) && !dir.join("android/hybrid/build.sh").is_file() => {
                blockers.push("The Android builder is missing from this toolchain.".into())
            }
            Ok(dir) => root = dir,
            Err(message) => blockers.push(message),
        }
    }
    let mode = match mode {
        Ok(mode) => Some(mode),
        Err(error) if local_apk && !plan => return host_unavailable(error),
        Err(error) => {
            blockers.push(error.reason);
            None
        }
    };
    outcome.result["build_mode"] = json!(mode);
    outcome.findings = check.findings;
    if !plan && blockers.is_empty() {
        return build_android(request, root.as_deref(), outcome).unwrap_or_else(|message| {
            Outcome::refused(vec![Diagnostic::new(ids::BUILD_ANDROID_REFUSED, message)
                .lost("No new Android APK was published.")
                .fix(Fix::command(
                    "Retry after resolving the build errors",
                    Applicability::None,
                    request.argv.clone(),
                ))])
        });
    }
    if !plan {
        let id = if ios && profile != DistributionProfile::AppStore {
            ids::BUILD_RELEASE_REQUIRES_CATALOGUE_LINK
        } else {
            ids::BUILD_PRODUCER_UNAVAILABLE
        };
        let finding = Diagnostic::new(id, blockers.remove(0));
        return package_refusal(host, profile, release, finding);
    }
    if blockers.is_empty() {
        outcome.text = "Android local APK builder detected. Signing uses a test key.".into();
        outcome.result["state"] = json!("prepared");
    } else {
        outcome.text = format!(
            "build {host} --plan ({}, {format}): blocked. {}",
            profile.as_str(),
            blockers.join(" ")
        );
        outcome.result["state"] = json!("blocked");
    }
    outcome.result["format"] = json!(format);
    outcome.result["blockers"] = json!(blockers);
    if !ios {
        outcome.result["distributable"] = json!(false);
    }
    outcome
}

fn build_android(
    request: &Request,
    root: Option<&Path>,
    mut outcome: Outcome,
) -> Result<Outcome, String> {
    let app = &request.cwd;
    if !app.join("app.contract").is_file() {
        return Err("Run exact build android in an app directory with app.contract.".into());
    }
    #[cfg(windows)]
    let package = {
        let explicit = request.string("host-pack").is_some();
        android::prepare(app, root, explicit, request.flag("link-resources"))?
    };
    let out = app.join(request.string("out").unwrap_or(".exact/build/android"));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let staged = tempfile::tempdir_in(&out).map_err(|e| e.to_string())?;
    let apk = staged.path().join("app.apk");
    let development = cfg!(unix)
        && !request.flag("release")
        && request
            .string("profile")
            .is_none_or(|name| name == "direct");
    #[cfg(windows)]
    package(&apk)?;
    #[cfg(unix)]
    {
        let release = request.flag("release");
        let flavor = if release { "release" } else { "host-dev" };
        let mut builder = std::process::Command::new("sh");
        builder
            .current_dir(root.ok_or("Missing Android builder directory")?)
            .arg("android/hybrid/build.sh")
            .arg(app)
            .arg("--out")
            .arg(&apk)
            .args(["--profile", flavor, "--core", "--steps"])
            .args(development.then_some("--all-features"))
            .envs(exact_android_tool::builder_java()?)
            // Show the steps as they start. Standard output carries only the result.
            .stdout(std::io::stderr());
        let built = exact_apple_tool::stage("building for Android", || builder.output())
            .map_err(|e| format!("Cannot start the Android builder: {e}"))?;
        if !built.status.success() {
            let diagnostic = String::from_utf8_lossy(&built.stderr);
            // A single module refusal can span every archive in the app.
            if let Some((_, report)) = diagnostic.split_once("exact-android-tool: ") {
                return Err(report.trim_end().into());
            }
            return Err(format!(
                "Android build failed ({}).\n{}",
                built.status,
                build_log::cause(&diagnostic)
            ));
        }
    }
    let bytes = std::fs::read(&apk).map_err(|e| format!("No verified Android APK: {e}"))?;
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err("The Android builder did not return a packaged APK.".into());
    }
    let dest = out.join("app.apk");
    std::fs::rename(&apk, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let path = dest.display().to_string();
    outcome.result["bundle"] = json!(path);
    outcome.result["signing"] = json!("local-test");
    outcome.text = format!("Android APK for local testing (test key): {path}");
    if development {
        outcome.text += "\nThis development build can carry features that the app does not use. For an APK to give to someone, run exact build android --profile app-drop.";
    }
    outcome.artifacts.push(exact_op::Artifact {
        path,
        revision: exact_toolchain::digest(&bytes),
        bytes: bytes.len() as u64,
    });
    Ok(outcome)
}

fn publish_web(options: &exact_static_web::Build, toolchain: &str) -> exact_op::Envelope {
    let recording = exact_static_web::build_record::Recording {
        toolchain,
        previous: None,
        app_source_maps: false,
        surfaces: Some(crate::web_surfaces::compile),
    };
    // Compressing every file is slow, so only the largest page is measured.
    let mut envelope = exact_static_web::build_recorded_with_measure(
        options,
        Some(&recording),
        exact_static_web::Measure::RawOnly,
    );
    exact_static_web::report_largest_page(&mut envelope, &options.out);
    envelope
}

fn build_web(request: &Request, profile: DistributionProfile, release: bool) -> Outcome {
    let mode = match plan_host_target(
        current_target(),
        ReleasePlatform::Web,
        HostEnvironment::default(),
    ) {
        Ok(mode) => mode,
        Err(e) => return host_unavailable(e),
    };
    let flavor = if release { "release" } else { "development" };
    let mut result = json!({
        "target": "web",
        "release": release,
        "flavor": flavor,
        "sdk": null,
        "profile": profile.as_str(),
        "build_mode": mode,
        "permits_native_code_ota": profile.permits_native_code_ota(),
        "privacy_manifest": null,
        "symbol_archive": null,
        "bundle": null,
    });
    let profile = profile.as_str();
    if request.flag("plan") {
        return Outcome::new(result, format!("build web ({profile}, plan): ok"));
    }
    let revision = match crate::build_why::revision() {
        Ok(r) => r,
        Err(message) => {
            return Outcome::refused(vec![
                Diagnostic::new(ids::CLI_INTERNAL, message).lost("No web site was published.")
            ]);
        }
    };
    let options = exact_static_web::Build {
        app: request.cwd.clone(),
        out: request
            .cwd
            .join(request.string("out").unwrap_or(".exact/build/web")),
        development: !release,
        fragment: None,
    };
    let envelope = publish_web(&options, &revision);
    if envelope.verdict != Verdict::Pass {
        return Outcome::refused(envelope.findings);
    }
    result["bundle"] = json!(options.out.display().to_string());
    // A server needs the policies, statuses and workers beside the artifacts.
    for key in [
        "route_loading",
        "largest_page",
        "statuses",
        "regions",
        "head_policies",
        "reader_policies",
        "reader_worker",
        "local_workers",
    ] {
        if let Some(value) = envelope.result.get(key) {
            result[key] = value.clone();
        }
    }
    let mut outcome = Outcome::new(
        result,
        format!("build web ({profile}, {flavor}): {}", envelope.text),
    );
    outcome.artifacts = envelope.artifacts;
    outcome.findings = envelope.findings;
    outcome
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// `exact symbolicate <fault-json> --symbols <archive-json>`: resolves release fault envelopes
/// offline using digest-matched sidecar symbol maps (`LLP 1209.004` D1).
pub fn symbolicate(request: &Request) -> Outcome {
    let missing =
        |message| Outcome::refused(vec![Diagnostic::new(ids::CLI_MISSING_ARGUMENT, message)]);
    let Some(fault_path) = request.target.as_deref() else {
        return missing("supply a fault record JSON path");
    };
    let Some(sym_path) = request.path("symbols") else {
        return missing("supply --symbols <archive-json>");
    };
    let resolve = || {
        let fault = read_json(&request.cwd.join(fault_path))
            .map_err(|e| format!("cannot read fault `{fault_path}`: {e}"))?;
        let archive = read_json(&sym_path)
            .map_err(|e| format!("cannot read symbols `{}`: {e}", sym_path.display()))?;
        resolve_fault(&fault, &archive).map_err(|err| format!("symbolication refused: {err:?}"))
    };
    match resolve() {
        Ok(resolved) => Outcome::new(
            serde_json::to_value(&resolved).unwrap_or_default(),
            format!("{}: {}", resolved.release_id, resolved.summary),
        ),
        Err(message) => Outcome::refused(vec![Diagnostic::new(ids::CLI_INTERNAL, message)]),
    }
}

mod migration;
pub use migration::migrate;

#[cfg(test)]
mod tests;
