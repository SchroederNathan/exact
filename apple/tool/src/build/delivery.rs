use super::*;
use sha2::{Digest, Sha256};

pub const EXPRESSION_RECORD: &str = "linked-expressions.json";

/// The exact wire keys selected for this executable. Only builds with a
/// bootstrap can serve as delivery evidence.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedExpressions<B = Vec<Vec<u8>>> {
    pub version: u32,
    pub target: String,
    pub executable_sha256: String,
    pub bootstrap_sha256: Option<String>,
    pub bodies: B,
}

impl<B> LinkedExpressions<B> {
    pub fn new(executable: &[u8], bootstrap: Option<&[u8]>, bodies: B) -> Self {
        let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        Self {
            version: 1,
            target: "ios-arm64".into(),
            executable_sha256: digest(executable),
            bootstrap_sha256: bootstrap.map(digest),
            bodies,
        }
    }
}

/// Collect the wire keys for a release after UIKit link generation has succeeded.
pub fn linked_bodies(
    plan: &exact_plan::Plan,
    images: bool,
) -> std::result::Result<Vec<Vec<u8>>, String> {
    let usage = exact_core_link::admit_ios(plan, images)?.used;
    let mut bodies = std::collections::BTreeSet::new();
    each_expression(plan, &usage, exact_core_link::DYNAMIC.opcodes, |_, key| {
        bodies.insert(key);
    });
    Ok(bodies.into_iter().map(|key| key.to_vec()).collect())
}

impl LinkedExpressions {
    /// Count repeated references separately and retain their offsets for diagnostics.
    pub fn each_missing(
        &self,
        plan: &exact_plan::Plan,
        mut missing: impl FnMut(u32),
    ) -> std::result::Result<(), String> {
        use exact_core_plan::AdmissionHost::UIKit;
        let usage = exact_core_link::DYNAMIC
            .admit_on(UIKit, plan, |_, _| {})?
            .used;
        // A candidate must account for every opcode, including ones the build lacks.
        each_expression(
            plan,
            &usage,
            |_| true,
            |offset, key| {
                if self
                    .bodies
                    .binary_search_by(|b| b.as_slice().cmp(&key))
                    .is_err()
                {
                    missing(offset);
                }
            },
        );
        Ok(())
    }
}

fn each_expression<'a>(
    plan: &'a exact_plan::Plan,
    usage: &exact_core_plan::Counts,
    opcodes: fn(&str) -> bool,
    mut visit: impl FnMut(u32, exact_plan::CodeSlice<'a>),
) {
    if exact_core_plan::needs_session(plan, usage, opcodes) {
        plan.each_code(&mut |row| {
            if row.len > 0 {
                visit(row.offset, plan.code_at(row));
            }
        });
    }
}

pub(super) fn record_expressions(
    product: &Product,
    bootstrap: Option<&[u8]>,
    bodies: Option<&[Vec<u8>]>,
) -> Result<()> {
    let path = product.bundle.with_file_name(EXPRESSION_RECORD);
    let Some(bodies) = bodies else {
        if path.try_exists().map_err(|e| e.to_string())? {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    };
    let executable = fs::read(&product.executable).map_err(|e| e.to_string())?;
    let record = LinkedExpressions::new(&executable, bootstrap, bodies);
    let dir = path.parent().unwrap();
    let temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut writer = std::io::BufWriter::new(temp);
    serde_json::to_writer(&mut writer, &record).map_err(|e| e.to_string())?;
    let temp = writer.into_inner().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// The C declarations of the delivery link unit, kept beside its source.
pub(super) const C_HEADER: &str = include_str!("../../../delivery/include/exact_delivery.h");

/// Validates `app_dir/delivery.json` when present (a build keeps the wall-clock root expiry
/// check that launch omits), appends the delivery header and Swift host source, and returns
/// the canonical JSON bytes to embed in the app bundle. An app without it gets nothing.
pub fn prepare(
    app_dir: &Path,
    header: &mut String,
    sources: &mut Vec<PathBuf>,
    packages: &native_views::local::Packages,
) -> Result<Option<Vec<u8>>> {
    let Some(mut cfg) = read(app_dir)? else {
        return Ok(None);
    };
    if let Some(bytes) = &packages.receipt {
        let release: exact_module_schema::local::Release =
            serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        cfg.linked_capabilities
            .extend(release.delivery_capabilities());
    }
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    exact_delivery::DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    header.push_str(C_HEADER);
    sources.push(root().join("apple/delivery/swift/DeliveryHost.swift"));
    Ok(Some(bytes))
}

fn read(app_dir: &Path) -> Result<Option<exact_delivery::DeliveryBootstrap>> {
    let path = app_dir.join("delivery.json");
    if !path.is_file() {
        return Ok(None);
    }
    let file = path.display();
    let raw = fs::read(&path)
        .map_err(|e| format!("read {file}: {e}; supply a readable delivery.json"))?;
    let (cfg, _) = exact_delivery::DeliveryBootstrap::parse_and_validate(&raw)
        .map_err(|e| format!("invalid {file}: {e}; fix the signed root or delivery.json fields"))?;
    use exact_module_schema::local::Release;
    reject_if!(cfg
        .linked_capabilities
        .iter()
        .any(|item| item.starts_with(Release::CAPABILITY_PREFIX)) =>
        "delivery.json cannot grant native module capabilities; these come from the linked providers".into());
    Ok(Some(cfg))
}

/// Records the Mac host features a build linked in its bundled `delivery.json`, bound to the
/// `plan.bin` it ships. The installed app and the signer refuse an update whose list names a
/// feature the installed executable lacks (LLP 1172.014 E2).
pub fn record_mac_host<'a>(
    bootstrap: &[u8],
    linked: impl IntoIterator<Item = &'a str>,
    plan: &[u8],
) -> Result<Vec<u8>> {
    use exact_delivery::{DeliveryBootstrap, MAC_HOST, MAC_PLAN};
    let mut cfg: DeliveryBootstrap =
        serde_json::from_slice(bootstrap).map_err(|e| e.to_string())?;
    let caps = &mut cfg.linked_capabilities;
    if caps.iter().any(|cap| cap.starts_with("host.macos.")) {
        return Err("delivery.json cannot declare host.macos capabilities; the Mac build records the features it links".into());
    }
    caps.insert(MAC_HOST.into());
    caps.extend(linked.into_iter().map(|name| format!("{MAC_HOST}.{name}")));
    caps.insert(format!("{MAC_PLAN}{:x}", Sha256::digest(plan)));
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    Ok(bytes)
}

pub(crate) fn check_ios(
    plan: &exact_plan::Plan,
    linked: impl FnOnce() -> Result<bool>,
) -> Option<(&'static str, String)> {
    let (key, missing) = exact_apple_stamp::classify::unlinked_delivery(plan)?;
    if exact_core_plan::any_command(plan, |name, n| {
        name == exact_core_plan::DELIVERY_CHECK && n != 0
    }) {
        return Some((key, "Call deliveryCheck() without arguments. The installed delivery.json supplies the origin.".into()));
    }
    match linked() {
        Ok(true) => None,
        Ok(false) => Some((key, missing.into())),
        Err(error) => Some((key, error.to_string())),
    }
}

pub(crate) fn configured(app_dir: &Path) -> Result<bool> {
    read(app_dir).map(|cfg| cfg.is_some())
}

pub(super) fn link_checks(prefix: &str, header: &mut String, swift: &mut String) {
    use std::fmt::Write;
    let _ = write!(
        header,
        "bool {prefix}take_delivery_check(void *);\nbool {prefix}delivery_checked(void *, uint8_t, uint64_t, bool);\n"
    );
    let _ = write!(
        swift,
        "let takeDeliveryCheck = {prefix}take_delivery_check\nlet deliveryChecked = {prefix}delivery_checked\nextension DeliveryHost.CheckStatus {{ var code: UInt8 {{ switch self {{\n"
    );
    for (code, name) in exact_core_plan::host_facts::DELIVERY_CHECK_STATES
        .iter()
        .enumerate()
    {
        let _ = writeln!(swift, "case .{name}: return {code}");
    }
    swift.push_str("} } }\n");
    swift.push_str(include_str!("../../../delivery/swift/Checks.swift"));
}

/// The delivery hooks a build's `Links.swift` carries: none without `delivery.json`, the
/// session view's, or with them an origin product's start (not its probes), whose scene is
/// the account origin's for an account product.
pub(super) fn hooks(
    json: &Option<Vec<u8>>,
    origin: &Option<origin::Origin>,
    probe: Option<origin_product::Probe<'_>>,
) -> swift_hooks::DeliveryHooks {
    match (json, origin, probe) {
        (None, _, _) => swift_hooks::DeliveryHooks::None,
        (Some(_), Some(origin), None) if origin.account.is_some() => {
            swift_hooks::DeliveryHooks::Account
        }
        (Some(_), Some(_), None) => swift_hooks::DeliveryHooks::Origin,
        (Some(_), _, _) => swift_hooks::DeliveryHooks::View,
    }
}

/// Stages `hello.plan`, optional `app.ibc`, and delivery metadata (`delivery.json` +
/// `delivery-assets.json`) into `bundle` in one place.
pub(super) fn stage_bundle_assets(
    bundle: &Path,
    canonical: Option<&[u8]>,
    origin: Option<&origin::Origin>,
    plan: &[u8],
    ibc: Option<&[u8]>,
) -> Result<()> {
    let exls = exact_loader::exls::encode_for_plan(plan);
    write_bundle(bundle, canonical, origin, plan, ibc, exls.as_deref())?;
    fs::write(bundle.join("hello.plan"), plan).map_err(|e| e.to_string())?;
    for (name, bytes) in [("launch.exls", exls.as_deref()), ("app.ibc", ibc)] {
        let path = bundle.join(name);
        if let Some(bytes) = bytes {
            fs::write(&path, bytes).map_err(|e| e.to_string())?;
        } else if let Err(error) = fs::remove_file(&path) {
            reject_if!(error.kind() != std::io::ErrorKind::NotFound =>
                "could not remove stale {name} ({error})");
        }
    }
    Ok(())
}

/// Writes `delivery.json` and the digests of the assets the app launches from
/// (`delivery-assets.json`): `hello.plan` (or an origin product's `origin.plan`), plus `app.ibc`
/// when the app bundles an `ibex3` carrier and `launch.exls` when the plan has launch rows.
pub(super) fn write_bundle(
    bundle: &Path,
    canonical: Option<&[u8]>,
    origin: Option<&origin::Origin>,
    plan: &[u8],
    ibc: Option<&[u8]>,
    exls: Option<&[u8]>,
) -> Result<()> {
    let (name, plan, exls) = match origin {
        Some(origin) => (origin_product::RESOURCE, origin.envelope.as_slice(), None),
        None => ("hello.plan", plan, exls),
    };
    record(bundle, canonical, name, plan, ibc, exls)
}

pub fn record(
    bundle: &Path,
    canonical: Option<&[u8]>,
    name: &str,
    plan: &[u8],
    ibc: Option<&[u8]>,
    exls: Option<&[u8]>,
) -> Result<()> {
    let Some(canonical) = canonical else {
        return Ok(());
    };
    fs::write(bundle.join("delivery.json"), canonical).map_err(|e| e.to_string())?;
    let blob = |bytes: &[u8]| exact_delivery::Blob {
        sha256: Sha256::digest(bytes).into(),
        bytes: bytes.len() as u64,
    };
    let mut map = BTreeMap::from([(name, blob(plan))]);
    for (name, bytes) in [("app.ibc", ibc), ("launch.exls", exls)] {
        if let Some(bytes) = bytes {
            map.insert(name, blob(bytes));
        }
    }
    let assets =
        serde_json::to_vec(&map).map_err(|e| format!("serialize delivery-assets.json: {e}"))?;
    fs::write(bundle.join("delivery-assets.json"), assets).map_err(|e| e.to_string().into())
}

/// Appends the delivery link unit beside the archive the app already selected, so delivery
/// adds only its own code and replaces nothing the app links (P9).
pub(super) fn link(args: &mut Vec<String>, delivery: bool, simulator: bool) -> Result<()> {
    if delivery {
        let archive = build_archive(catalogue::target(simulator), "delivery", None, false)?;
        args.push(archive.display().to_string());
    }
    Ok(())
}

/// Build the same delivery runtime on a non-UIKit Apple target.
pub fn target_archive(plan: &CoreArchivePlan) -> Result<PathBuf> {
    build_archive(&plan.target, "delivery", None, plan.development)
}

#[derive(Clone, Copy)]
pub(super) struct AccountArchive<'a> {
    pub catalogue: &'a str,
    pub paged: bool,
    pub images: bool,
    pub sources: bool,
    pub files: bool,
    pub clipboard: bool,
    pub gestures: bool,
}

/// Builds the opt-in link unit `exact-apple-<unit>` (`delivery`, `auth` or `account-origin`)
/// as a static archive for `target` with the device recipe, through its wrapper snapshot like
/// every device archive. An hourly row builds it in the compiler directory it owns.
pub(super) fn build_archive(
    target: &str,
    unit: &str,
    account: Option<AccountArchive<'_>>,
    development: bool,
) -> Result<PathBuf> {
    let root = root();
    let library = format!("exact_apple_{}", unit.replace('-', "_"));
    let package = format!("exact-apple-{unit}");
    let suffix = if development { "-development" } else { "" };
    // The account archive publishes the scene. Its array IDs must match Scene.swift.
    let catalogue = account.map_or("rust", |a| a.catalogue);
    let name = format!("{catalogue}-{unit}{suffix}");
    let target_dir = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
        .map(|target| PathBuf::from(target).join(&name))
        .or_else(|| {
            std::env::var_os("EXACT_HOURLY_PRODUCTS")
                .map(|products| PathBuf::from(products).with_file_name(&name))
        })
        .unwrap_or_else(|| root.join("target/skelios").join(&name));
    let directory = target_dir.to_str().ok_or("the archive path is not UTF-8")?;
    let mut args = rust_archive_in(target, directory, &package);
    let mut flags = Vec::new();
    catalogue_flags(&mut flags, catalogue, account.is_some_and(|a| a.images));
    if account.is_some_and(|a| a.clipboard) {
        args.extend(strings(&[
            "--features",
            "exact-apple-session/clipboard-writer",
        ]));
    }
    if account.is_some_and(|a| a.gestures) {
        args.extend(strings(&["--features", "exact-apple-session/gestures"]));
    }
    if account.is_some_and(|a| a.files) {
        args.extend(strings(&["--features", "account-files"]));
    } else if account.is_some_and(|a| a.sources) {
        args.extend(strings(&["--features", "app-sources"]));
    }
    if development && !target.ends_with("-darwin") {
        flags.extend(["--cfg", IOS_DEVELOPMENT]);
    } else {
        flags.extend_from_slice(macos_release_flags(target, development));
    }
    push_rustflags(&mut args, &flags);
    args.push("--message-format=json".into());
    let mut cargo = catalogue::device_cargo(&root, &target_dir, &mut args)?;
    if let Some(account) = account {
        origin_product::select_code(&mut cargo, account.paged);
    }
    let output = catalogue::run_recipe_command(&root, cargo, "cargo", &args)
        .map_err(|e| format!("{package} build failed for {target}: {e}"))?;
    core_product::artifact_archive(&output, &library)
        .ok_or_else(|| format!("Cargo did not report the {package} archive").into())
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../delivery/tests/common/mod.rs"]
mod signed;

#[cfg(test)]
#[path = "delivery_tests.rs"]
mod tests;
