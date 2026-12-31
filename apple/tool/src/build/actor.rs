//! Standalone products link the selected source into a private archive.
use super::{app_bytecode, publication, BuildAction, Failure, Options, Product};
use crate::sign::Extensions;
use exact_apple_stamp::{
    plist::Entitlements,
    stamp::{SignBundle, Staged},
    SdkTarget, StampError,
};
use exact_op::{Outcome, Request};
use serde_json::json;
use std::path::Path;

pub fn check(plan: &exact_plan::Plan, map: &contract::SourceMap) -> Result<(), String> {
    check_module(plan, map, false)
}

pub fn check_module(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    release: bool,
) -> Result<(), String> {
    app_bytecode::resolve(map.compiled_app_root(), plan, map, !release, false).map(drop)
}

/// Link the app of `exact dev ios` that no prebuilt host runs. The next build in `out` keeps the
/// executable while nothing that the link reads changes.
pub fn link_interactive(app: &Path, out: &Path) -> super::Result<Product> {
    if !out.exists() {
        crate::first_build();
    }
    let action = BuildAction::LinkInteractive(out);
    Options::development(true).link_standalone("actor", &app.join("app.contract"), action)
}

/// A fresh token accompanies each executable linked for Simulator saves.
pub const EDIT_LINK: &str = "ExactEditLink";

pub fn has_widget_bundle(manifest: &contract::Manifest) -> bool {
    [
        "/widgets/0",
        "/live_activities/0",
        "/controls/0",
        "/host/ios/widgetBundle",
    ]
    .iter()
    .any(|key| manifest.json.pointer(key).is_some())
}

pub(super) type Prepare<'a> =
    dyn Fn(&Entitlements, Extensions) -> super::Result<Box<SignBundle>> + 'a;

pub(super) fn signing_error(error: StampError) -> Failure {
    use exact_diag::{ids, Applicability, Diagnostic, Fix};
    let unsigned = ["exact", "build", "ios", "--sdk", "device", "--unsigned"];
    Failure::Admission(vec![Diagnostic::new(
        ids::BUILD_SIGNING_UNAVAILABLE,
        error.to_string(),
    )
    .lost("No iOS app bundle was produced.")
    .fix(Fix::command(
        "Build for external signing",
        Applicability::PossiblyWrong,
        unsigned,
    ))])
}

pub fn link(
    request: &Request,
    prepare: impl Fn(&Path, &Entitlements, Extensions) -> Result<Box<SignBundle>, StampError>,
) -> super::Result<Outcome> {
    let (sdk, mut outcome) =
        exact_apple_stamp::classify::standalone_plan(request).map_err(Failure::check)?;
    return_if!(request.flag("plan") => Ok(outcome));
    let profile = request.string("profile").unwrap_or("direct");
    let wants_package = matches!(profile, "app-drop" | "app-store");
    let simulator = sdk == SdkTarget::Simulator;
    let signing = request.string("sign-identity").is_some();
    let out = crate::sign::ios_output(request, sdk);
    let options = if request.flag("release") {
        Options::release(simulator)
    } else {
        Options::development(simulator)
    };
    let source = request.cwd.join("app.contract");
    let signer =
        |app: &Entitlements, extensions| prepare(&out, app, extensions).map_err(signing_error);
    let raw_dsym = out.join("App.app.dSYM");
    if wants_package && raw_dsym.exists() {
        let _ = std::fs::remove_dir_all(&raw_dsym);
    }
    let action = if signing {
        BuildAction::SignPath {
            out: &out,
            dsym: wants_package,
            prepare: &signer,
        }
    } else if wants_package {
        BuildAction::LinkPathWithDsym {
            out: &out,
            dsym: &raw_dsym,
        }
    } else {
        BuildAction::LinkPath {
            core: true,
            out: Some(&out),
        }
    };
    let product = options.link_standalone("actor", &source, action)?;
    if !simulator && !signing {
        publication::signing_artifacts(&mut outcome, &product)?;
    }
    let bundle = product.bundle;
    if wants_package {
        let app_name = bundle
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("missing bundle name")?
            .to_owned();
        let named_dsym = out.join(format!("{app_name}.dSYM"));
        let dsym = if named_dsym.is_dir() {
            named_dsym
        } else if raw_dsym.is_dir() {
            if raw_dsym != named_dsym {
                let _ = std::fs::remove_dir_all(&named_dsym);
                std::fs::rename(&raw_dsym, &named_dsym)?;
            }
            named_dsym
        } else {
            return Err("device packaging produced no dSYM symbol bundle".into());
        };
        let symbols_zip = out.join("symbols.zip");
        if symbols_zip.exists() {
            let _ = std::fs::remove_file(&symbols_zip);
        }
        if profile == "app-drop" {
            exact_apple_stamp::ipa::write_dir(&dsym, &symbols_zip)
                .map_err(|e| Failure::check(e.message))?;
            let stem = bundle.file_stem().and_then(|n| n.to_str()).unwrap_or("App");
            let ipa = out.join(format!("{stem}.ipa"));
            if ipa.exists() {
                let _ = std::fs::remove_file(&ipa);
            }
            exact_apple_stamp::ipa::write(&bundle, &ipa).map_err(|e| Failure::check(e.message))?;
            outcome.result["bundle"] = json!(bundle);
            outcome.result["ipa"] = json!(ipa);
            outcome.result["dsym"] = json!(dsym);
            outcome.result["symbol_archive"] = json!(symbols_zip);
            outcome.result["signed"] = json!(signing);
            outcome.text = format!("Linked {}", ipa.display());
            return Ok(outcome);
        }
        let (archive, archive_app, archive_dsym) = write_xcarchive(&out, &bundle, &dsym)?;
        exact_apple_stamp::ipa::write_dir(&archive_dsym, &symbols_zip)
            .map_err(|e| Failure::check(e.message))?;
        outcome.result["archive"] = json!(archive);
        outcome.result["bundle"] = json!(archive_app);
        outcome.result["dsym"] = json!(archive_dsym);
        outcome.result["symbol_archive"] = json!(symbols_zip);
        outcome.result["signed"] = json!(signing);
        outcome.text = format!("Archived {}", archive.display());
        return Ok(outcome);
    }
    outcome.result["bundle"] = json!(bundle);
    outcome.result["signed"] = json!(simulator || signing);
    outcome.text = format!("Linked {}", bundle.display());
    Ok(outcome)
}

fn write_xcarchive(
    out: &Path,
    bundle: &Path,
    dsym: &Path,
) -> super::Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)> {
    let app_name = bundle
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("missing bundle name")?;
    let info = plist::Value::from_file(bundle.join("Info.plist"))
        .map_err(|e| format!("read Info.plist: {e}"))?;
    let dict = info
        .as_dictionary()
        .ok_or("Info.plist must be a dictionary")?;
    let str_key = |k: &str, fallback: &str| {
        dict.get(k)
            .and_then(plist::Value::as_string)
            .unwrap_or(fallback)
            .to_owned()
    };
    let bundle_id = str_key("CFBundleIdentifier", "org.exact.app");
    let short_version = str_key("CFBundleShortVersionString", "1.0");
    let bundle_version = str_key("CFBundleVersion", "1");
    let display_name = str_key(
        "CFBundleName",
        bundle.file_stem().and_then(|s| s.to_str()).unwrap_or("App"),
    );

    let archive = out.join("App.xcarchive");
    if archive.exists() {
        std::fs::remove_dir_all(&archive)?;
    }
    let apps_dir = archive.join("Products/Applications");
    let dsyms_dir = archive.join("dSYMs");
    std::fs::create_dir_all(&apps_dir)?;
    std::fs::create_dir_all(&dsyms_dir)?;
    let archive_app = apps_dir.join(app_name);
    let archive_dsym = dsyms_dir.join(format!("{app_name}.dSYM"));
    std::fs::rename(bundle, &archive_app)?;
    std::fs::rename(dsym, &archive_dsym)?;

    let mut props = plist::Dictionary::new();
    props.insert(
        "ApplicationPath".into(),
        plist::Value::String(format!("Applications/{app_name}")),
    );
    props.insert("CFBundleIdentifier".into(), plist::Value::String(bundle_id));
    props.insert(
        "CFBundleShortVersionString".into(),
        plist::Value::String(short_version),
    );
    props.insert(
        "CFBundleVersion".into(),
        plist::Value::String(bundle_version),
    );
    let mut root = plist::Dictionary::new();
    root.insert(
        "ApplicationProperties".into(),
        plist::Value::Dictionary(props),
    );
    root.insert("ArchiveVersion".into(), plist::Value::Integer(2.into()));
    root.insert("Name".into(), plist::Value::String(display_name.clone()));
    root.insert("SchemeName".into(), plist::Value::String(display_name));
    plist::Value::Dictionary(root)
        .to_file_xml(archive.join("Info.plist"))
        .map_err(|e| format!("write archive Info.plist: {e}"))?;
    Ok((archive, archive_app, archive_dsym))
}

pub(super) fn entitlements(
    own: &super::core_product::Selected,
    manifest: &contract::Manifest,
    identifier: &str,
    options: Options,
    origin: Option<&super::origin::Origin>,
) -> Entitlements {
    // Kept secrets live in the app's private Keychain group, as account records do.
    let account = origin.is_some_and(|origin| origin.account.is_some())
        || own.config.app_secrets
        || own.config.app_services.secrets
        || own
            .config
            .queries
            .as_deref()
            .is_some_and(super::queries::Selection::keeps_secrets);
    let sdk = if options.simulator {
        SdkTarget::Simulator
    } else {
        SdkTarget::Device
    };
    own.packages
        .ios_entitlements(manifest, identifier, sdk, options.development, account)
}

/// Only the verified app and its receipt leave the private build directory.
pub(super) fn signed_product(
    inputs: super::BuildInputs<'_>,
    out: &Path,
    with_dsym: bool,
    prepare: &Prepare<'_>,
    compiled: Vec<super::extensions::Compiled>,
) -> super::Result<Product> {
    let identifier = inputs.manifest_id.as_deref().expect("checked signing ID");
    let mut app = entitlements(
        &inputs.own,
        &inputs.manifest,
        identifier,
        inputs.options,
        inputs.admitted.origin.as_ref(),
    );
    // The selected activities are known before the link emits their push registry.
    if inputs.manifest.takes_activity_pushes() {
        app.enable_push(true);
    }
    let reads = inputs
        .admitted
        .share_handler
        .as_ref()
        .is_some_and(|h| !h.secrets.is_empty());
    let extensions = publication::declared_extensions(
        &app,
        &inputs.manifest,
        reads,
        compiled,
        SdkTarget::Device,
    );
    let signer = prepare(&app, extensions)?;
    let stage = Staged::new(out, SdkTarget::Device, true).map_err(|e| Failure::check(e.message))?;
    let work = tempfile::tempdir_in(stage.path())?;
    let work_dsym = with_dsym.then(|| work.path().join("App.app.dSYM"));
    let action = BuildAction::LinkSigned {
        out: work.path(),
        dsym: work_dsym.as_deref(),
        signer,
    };
    let mut signed =
        super::product_build::link(inputs, action)?.ok_or("signed build ended before linking")?;
    let bundle = signed.bundle;
    let name = bundle.file_name().unwrap();
    std::fs::rename(&bundle, stage.path().join(name))?;
    if let Some(dsym) = work_dsym.filter(|p| p.is_dir()) {
        let mut dsym_name = name.to_os_string();
        dsym_name.push(".dSYM");
        std::fs::rename(dsym, stage.path().join(dsym_name))?;
    }
    work.close()?;
    signed.bundle = out.join(name);
    signed.executable = signed.bundle.join(signed.executable.file_name().unwrap());
    let mut receipt = json!(signed);
    receipt["signed"] = true.into();
    receipt["distributable"] = false.into();
    publication::write_pretty(stage.path().join("product.json"), &receipt)?;
    stage.publish().map_err(|e| Failure::check(e.message))?;
    Ok(signed)
}
