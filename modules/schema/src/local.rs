//! App-owned, single-slice module interfaces (LLP 1172.008.003 D1–D3).
use super::*;
use exact_plan_analysis::device::ICLOUD_GRANTS;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "../../packages/in-app-browser/src/identity.rs"]
pub mod browser;
#[path = "../../packages/clipboard/src/identity.rs"]
pub mod clipboard;
#[path = "../../packages/contacts/src/identity.rs"]
pub mod contacts;
#[path = "../../packages/device/src/identity.rs"]
pub mod device;
#[path = "../../packages/local-auth/src/identity.rs"]
pub mod local_auth;
#[path = "../../packages/local-network/src/identity.rs"]
pub mod local_network;
#[path = "../../packages/location/src/identity.rs"]
pub mod location;
#[path = "../../packages/media/src/identity.rs"]
pub mod media;
#[path = "../../packages/passkeys/src/identity.rs"]
pub mod passkeys;
#[path = "../../packages/notifications/src/test_permission.rs"]
pub mod test_permission;

mod apple;
pub use apple::{
    apple_access, apple_provider, check_ios_background, icloud_container, ios_background_audio,
    ios_calls_requested, ios_entitlements, requests_background_audio, signs_entitlements,
    AppleAccess, AppleAccessError, AppleProvider, LAUNCH,
};
mod info_keys;
pub use info_keys::{info_keys, LOCALIZATIONS};
pub mod install;
pub mod linked;
mod linux;
pub use linux::{linux_access, LinuxAccess};
mod parse;
mod release;
pub mod rust;
#[cfg(test)]
use release::release_for;
pub use release::{
    check_ios_calls, inspect, linux_providers, protocol_routes, release, release_record, Release,
};

/// URI scheme syntax (RFC 3986 §3.1). Each host checks which schemes it can handle.
pub fn valid_scheme(scheme: &str) -> bool {
    scheme
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
}

/// A Kotlin package segment may need quoting even for a valid module slug.
pub fn kotlin_package(slug: &str) -> String {
    let ident = slug.replace('-', "_");
    format!("exact.local.{}", codegen::names::kotlin(&ident))
}
#[cfg(test)]
mod tests;

struct Interface {
    schema: ModuleSchema,
    origins: BTreeMap<String, String>,
    defaults: BTreeMap<String, BTreeMap<String, Value>>,
    push_line: Option<u32>,
}

#[path = "../../packages/dictionary/src/schema.rs"]
pub mod dictionary;
#[path = "../../packages/maps/src/schema.rs"]
pub mod maps;
#[path = "../../packages/barcode-scanner/src/schema.rs"]
pub mod scanner;
#[path = "../../packages/shader/src/schema.rs"]
pub mod shader;
#[path = "../../packages/translation/src/schema.rs"]
pub mod translation;
pub use maps::PACKAGE_ID as MAPS;
#[path = "../../packages/webview/src/schema.rs"]
pub mod webview;
pub const BROWSER_PROVIDER: &str = "local/@exact/webview";
pub const MAPS_PROVIDER: &str = "local/@exact/maps";
pub const SCANNER_PROVIDER: &str = "local/@exact/barcode-scanner";

/// A standard view whose plan row pins the package's declaration as `schema:<slice>:<digest>`.
/// The map has prefixes of its own, which also say whether its layers are linked.
pub struct StandardView {
    pub package: &'static str,
    pub provider: &'static str,
    pub slice: &'static str,
    pub name: &'static str,
}

const STANDARD_VIEWS: [StandardView; 2] = [
    StandardView {
        package: webview::PACKAGE_ID,
        provider: BROWSER_PROVIDER,
        slice: webview::BROWSER,
        name: webview::VIEW,
    },
    StandardView {
        package: scanner::PACKAGE_ID,
        provider: SCANNER_PROVIDER,
        slice: "core",
        name: "barcode-scanner",
    },
];

/// The standard view of a package, by its public or its provider name.
pub fn standard_view(id: &str) -> Option<&'static StandardView> {
    STANDARD_VIEWS
        .iter()
        .find(|v| v.package == provider_interface(id))
}

impl StandardView {
    pub fn request(&self, digest: &str) -> String {
        format!("schema:{}:{digest}", self.slice)
    }

    pub fn digest<'a>(&self, request: &'a str) -> Option<&'a str> {
        let pinned = request.strip_prefix("schema:")?;
        pinned.strip_prefix(self.slice)?.strip_prefix(':')
    }

    /// Whether the plan places the view, and it and its commands pin this declaration.
    fn placed(&self, plan: &exact_plan::Plan, declaration: &[u8]) -> bool {
        let expected = self.request(&crate::digest::sha256_hex(declaration));
        let mut views = plan
            .views
            .iter()
            .filter(|v| plan.str(v.package) == self.provider);
        let mut calls = plan
            .modules
            .iter()
            .filter(|m| plan.str(m.package) == self.provider);
        views.next().is_some_and(|v| {
            plan.str(v.extension) == expected
                && plan.str(v.tag) == view_tag(self.provider, self.name)
        }) && views.next().is_none()
            && calls.all(|m| plan.str(m.request) == expected && m.send && !m.live)
    }
}

/// A stored plan may reach staging without source admission. An unbound browser
/// operation would otherwise disappear when the host selects local providers.
pub fn native_packages(plan: &exact_plan::Plan) -> Result<BTreeMap<&str, &str>, String> {
    let packages = plan.package_extensions();
    if packages.values().any(|id| *id == browser::PACKAGE_ID) {
        return Err(format!(
            "Use openBrowser from {} in a standalone app without collections.",
            browser::PACKAGE_ID
        ));
    }
    Ok(packages)
}

/// Both app-owned packages and linked standard providers use this namespace.
pub fn provider_ids(plan: &exact_plan::Plan) -> impl Iterator<Item = &str> {
    // The view and the calls of one provider are two extensions.
    let mut seen = BTreeSet::new();
    plan.package_extensions()
        .into_values()
        .filter(move |id| id.starts_with("local/") && seen.insert(*id))
}

pub const PUSH_REQUIREMENT: &str = "requires notifications.push";
pub const PUSH_REFUSAL: &str = "Push registration events for app-owned modules are deferred to 1.0. Remove `requires notifications.push` from the module. On iOS and Android, call `subscribePush()` from `@exact/notifications` for one registration result.";

pub fn refuses_local_push(target: &str) -> bool {
    matches!(target, "ios" | "macos" | "android")
}

/// Map a local export to a host tag without collisions between hyphenated slugs.
pub fn view_tag(id: &str, declared: &str) -> String {
    if matches!(id, MAPS_PROVIDER | BROWSER_PROVIDER | SCANNER_PROVIDER) {
        return format!("exact-{}", declared.to_ascii_lowercase());
    }
    let slug = id.strip_prefix("local/").unwrap_or(id);
    format!("local-s{}-{slug}-{declared}", slug.len())
}

pub fn slug(id: &str) -> Result<&str, String> {
    id.strip_prefix("local/")
        .filter(|s| s.split('-').all(is_slug))
        .ok_or_else(|| format!("invalid local module {id:?}, expected local/<lowercase-slug>"))
}

/// Whether an app grants its provider access to the session's temporary files.
pub fn permits_temporary_files(manifest: &Value, name: &str) -> bool {
    use exact_grants::{GrantSet, Operation};
    let path = "app:/tmp".to_owned();
    let access = match name {
        "fs.read" => Operation::FsRead { path },
        "fs.write" => Operation::FsWrite { path },
        _ => return false,
    };
    grant_lines(manifest)
        .any(|line| !line.contains('\n') && GrantSet::parse(line).is_ok_and(|g| g.permits(&access)))
}

/// Whether the app grants this capability. An iCloud line can name a container, and a search for
/// services names each type.
pub fn approves(manifest: &Value, name: &str) -> bool {
    if name == local_network::GRANT {
        return service_types(manifest).next().is_some();
    }
    if name == PROCESS_RUN {
        return programs(manifest).next().is_some();
    }
    grant_lines(manifest).any(|line| {
        line == name
            || (ICLOUD_GRANTS.contains(&name) && line.split_whitespace().next() == Some(name))
    })
}

/// The service types that the app may search for, as in `net.dns-sd _example._tcp`.
pub fn service_types(manifest: &Value) -> impl Iterator<Item = &str> {
    grant_lines(manifest)
        .filter_map(|line| line.strip_prefix(local_network::GRANT)?.strip_prefix(' '))
        .filter(|ty| exact_grants::is_service_type(ty))
}

/// Lets a module start the programs that the app's grant names, as in `process.run git node`.
pub const PROCESS_RUN: &str = "process.run";
/// The module of `exact module install process`.
pub const PROCESS: &str = "local/process";
/// The argument that says which program a call starts.
pub const PROGRAM: &str = "command";

/// The names and absolute paths of the programs that the app may start.
pub fn programs(manifest: &Value) -> impl Iterator<Item = &str> {
    grant_lines(manifest)
        .filter_map(|line| line.strip_prefix(PROCESS_RUN)?.strip_prefix(' '))
        .flat_map(str::split_whitespace)
}

fn grant_lines(manifest: &Value) -> impl Iterator<Item = &str> {
    let lines = manifest["grants"].as_array().into_iter().flatten();
    lines.filter_map(Value::as_str)
}

fn approved_capability<'a>(
    manifest: &Value,
    id: &str,
    grant: &'a GrantSpec,
) -> Result<&'a String, String> {
    let GrantSpec::Capability { name } = grant else {
        return Err(format!("{id} requires an unsupported scoped grant"));
    };
    if !approves(manifest, name) {
        return Err(format!(
            "Add {name} to app.json grants before selecting {id}"
        ));
    }
    Ok(name)
}

fn listed(manifest: &Value, id: &str) -> bool {
    match &manifest["packages"] {
        Value::Array(ids) => ids.iter().any(|v| v.as_str() == Some(id)),
        Value::Object(map) => map.contains_key(id),
        _ => false,
    }
}

fn child(base: &Path, name: &str) -> Result<PathBuf, String> {
    let next = base.join(name);
    let info = next
        .symlink_metadata()
        .map_err(|e| format!("{}: {e}", next.display()))?;
    if info.is_symlink() || !(info.is_dir() || info.is_file()) {
        return Err(format!(
            "{}: expected a regular file or directory inside the app",
            next.display()
        ));
    }
    Ok(next)
}

// A versioned Mac framework exposes its current contents through a fixed set of
// relative aliases. Walk the real version directories once and pin the alias
// destinations separately, even when two versions have identical bytes.
pub fn mac_framework_alias(path: &Path) -> Result<PathBuf, String> {
    let invalid = || format!("{}: invalid versioned framework alias", path.display());
    let dir = path.parent().ok_or_else(invalid)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    let current = name == "Current" && dir.ends_with("Versions");
    let framework = if current {
        dir.parent().ok_or_else(invalid)?
    } else {
        dir
    };
    let stem = framework
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(".framework"))
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)?;
    let versions = child(framework, "Versions")?;
    let version = versions
        .join("Current")
        .read_link()
        .map_err(|_| invalid())?;
    let key = version
        .to_str()
        .filter(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(invalid)?;
    let physical = child(&versions, key)?;
    if !physical.is_dir() {
        return Err(invalid());
    }
    if current {
        return Ok(version);
    }
    if name != stem && !matches!(name, "Resources" | "Headers" | "PrivateHeaders" | "Modules") {
        return Err(invalid());
    }
    let alias = path.read_link().map_err(|_| invalid())?;
    if alias.as_os_str() != Path::new("Versions/Current").join(name).as_os_str()
        || child(&physical, name)?.is_file() != (name == stem)
    {
        return Err(invalid());
    }
    Ok(alias)
}

fn tree_inputs(
    dir: &Path,
    name: &str,
    consulted: &mut BTreeSet<PathBuf>,
    depth: u8,
    target: Target,
) -> Result<(), String> {
    let generated = match target {
        Target::Android => depth == 1 && matches!(name, "build" | ".gradle" | ".kotlin"),
        Target::Web => name == "node_modules",
        _ => matches!(name, ".build" | ".swiftpm"),
    };
    if name == ".git" || generated {
        return Ok(());
    }
    if depth >= 64 {
        return Err(format!(
            "provider input path is too deep under {}",
            dir.display()
        ));
    }
    let candidate = dir.join(name);
    if target == Target::Macos && matches!(depth, 3 | 4) && candidate.is_symlink() {
        let framework = if depth == 3 {
            dir
        } else {
            dir.parent().unwrap_or(dir)
        };
        if framework
            .parent()
            .is_some_and(|p| p.ends_with("macos/Frameworks/macosx"))
        {
            mac_framework_alias(&candidate)?;
            consulted.insert(candidate);
            return Ok(());
        }
    }
    let path = child(dir, name)?;
    if path.is_file() {
        consulted.insert(path);
        return Ok(());
    }
    for entry in path.read_dir().map_err(|e| e.to_string())? {
        let name = entry
            .map_err(|e| e.to_string())?
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF-8 provider file")?;
        tree_inputs(&path, &name, consulted, depth + 1, target)?;
    }
    Ok(())
}

fn source_files(
    root: &Path,
    target: Target,
    consulted: &mut BTreeSet<PathBuf>,
) -> Result<Vec<String>, String> {
    let mut paths = provider_files(root, target, target.as_str(), consulted)?;
    if matches!(target, Target::Ios | Target::Macos) {
        paths.extend(provider_files(root, target, "apple", consulted)?);
        let mut names = BTreeSet::new();
        for source in &paths {
            if !names.insert(Path::new(source).file_name()) {
                return Err(format!(
                    "duplicate Swift filename {source:?} in shared and platform sources"
                ));
            }
        }
        let modules = root.parent().ok_or("missing modules directory")?;
        if !paths.is_empty() && modules.join("Package.resolved").exists() {
            consulted.insert(child(modules, "Package.resolved")?);
        }
    }
    // A provider in the host's own folder comes first, so each host can have its own language.
    if paths.is_empty() && !matches!(target, Target::Tvos | Target::Web) {
        let library = rust::inputs(root)?;
        if !library.is_empty() {
            consulted.extend(library.into_iter().filter(|path| path.is_file()));
            paths.push(rust::ENTRY.into());
        }
    }
    paths.sort();
    Ok(paths)
}

fn provider_files(
    root: &Path,
    target: Target,
    folder: &str,
    consulted: &mut BTreeSet<PathBuf>,
) -> Result<Vec<String>, String> {
    if !root.join(folder).try_exists().map_err(|e| e.to_string())? {
        return Ok(vec![]);
    }
    let dir = child(root, folder)?;
    let mut paths = vec![];
    for entry in dir
        .read_dir()
        .map_err(|e| format!("{}: {e}", dir.display()))?
    {
        let file = entry.map_err(|e| e.to_string())?;
        let name = file
            .file_name()
            .into_string()
            .map_err(|_| "provider file name must be UTF-8")?;
        let pick = match target {
            Target::Web => matches!(name.as_str(), "index.js" | "index.mjs" | "index.ts"),
            Target::Android => name.ends_with(".kt"),
            Target::Linux | Target::Windows if name == "lib.rs" => true,
            Target::Linux | Target::Windows => {
                return Err(format!(
                    "{}: a provider written in Rust is one lib.rs, found {name:?}",
                    dir.display()
                ));
            }
            Target::Tvos => false,
            _ => name.ends_with(".swift"),
        };
        if (folder != "apple"
            && matches!(target, Target::Ios | Target::Macos)
            && matches!(
                name.as_str(),
                "SDK" | "Frameworks" | "Resources" | "Package.resolved"
            ))
            || target == Target::Web
            || (target == Target::Android && name == "SDK")
        {
            tree_inputs(&dir, &name, consulted, 0, target)?;
        }
        if target.is_apple() && (name.ends_with(".metal") || name.ends_with(".h")) {
            let path = child(&dir, &name)?;
            if !path.is_file() {
                return Err(format!("invalid Metal input {name:?}"));
            }
            consulted.insert(path);
        }
        if target == Target::Android
            && (name == "AndroidManifest.xml" || name.ends_with(".aar") || name.ends_with(".jar"))
        {
            let path = child(&dir, &name)?;
            if !path.is_file() {
                return Err(format!("invalid Android input {name:?}"));
            }
            consulted.insert(path);
        }
        if pick {
            if !child(&dir, &name)?.is_file() || name.contains(['\n', '\r', '\\']) {
                return Err(format!("invalid provider source {name:?}"));
            }
            paths.push(format!("{folder}/{name}"));
        }
    }
    if target == Target::Web && paths.len() > 1 {
        return Err(format!("{}: select one web entry file", dir.display()));
    }
    Ok(paths)
}

/// Why a module that requires `process.run` has no provider for `target`. Only the Linux host
/// compares a call with the programs that the app grants.
fn starts_no_program(id: &str, grants: &[GrantSpec], target: Target) -> Option<String> {
    let requires =
        |grant: &GrantSpec| matches!(grant, GrantSpec::Capability { name } if name == PROCESS_RUN);
    if target == Target::Linux || !grants.iter().any(requires) {
        return None;
    }
    let instead = match target {
        Target::Macos => {
            "On macOS, start the program from Swift in a module of your own, with `Process`."
        }
        Target::Windows => {
            "On Windows, start the program from Rust in a module of your own, with `std::process::Command`."
        }
        _ => "This host cannot start a command-line tool. Run the tool on a server and request its output.",
    };
    Some(format!(
        "`{id}` runs programs on Linux and not on {}. {instead}",
        target.as_str()
    ))
}

fn add_sources(
    root: &Path,
    targets: &[Target],
    schema: &mut ModuleSchema,
    consulted: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let provider = &mut schema.providers[0];
    let answering = schema.views.iter().find_map(|view| {
        let command = view.commands.iter().find(|command| command.answers())?;
        Some((&view.name, &command.name))
    });
    for target in Target::ALL {
        let mut refusal = None;
        // A declaration lists every host. Preserve a broken adapter's
        // diagnostic there until the corresponding target is selected.
        // The adapter of tvOS does not read them.
        let mut keyed = schema.streams.iter().filter(|_| target == Target::Tvos);
        let keyed = keyed.find(|st| !st.args.is_empty());
        let files = if let Some(st) = keyed {
            refusal = Some(format!(
                "`{}` cannot take stream arguments on tvos. Replace it with a parameterless revision stream and a keyed `read`.",
                st.name
            ));
            vec![]
        } else if let Some(reason) =
            starts_no_program(&schema.package_id, &schema.slices[0].grants, target)
        {
            refusal = Some(reason);
            vec![]
        } else if let Some((view, command)) = answering.filter(|_| target.is_apple()) {
            refusal = Some(format!(
                "`{view}.{command}` cannot answer its caller on {}. The web, Android and Linux return its value. For this host, declare the command without `->` and send the value in an event.",
                target.as_str()
            ));
            vec![]
        } else if targets.contains(&target) {
            match apple::check_background_requirements(&schema.slices[0].grants, target)
                .and_then(|_| source_files(root, target, consulted))
            {
                Ok(files)
                    if target != Target::Windows
                        && files == [rust::ENTRY]
                        && schema.package_id == "local/window-capture"
                        && schema.streams.iter().any(|s| s.name == "windowCapture") =>
                {
                    refusal = Some(format!(
                        "The installed windowCapture stream needs macOS or Windows. Add a provider in modules/window-capture/{}/ or remove the stream on this host.",
                        target.as_str()
                    ));
                    vec![]
                }
                Ok(files) => files,
                Err(reason) if targets.len() > 1 => {
                    refusal = Some(reason);
                    vec![]
                }
                Err(reason) => return Err(reason),
            }
        } else {
            vec![]
        };
        let binding = files.first().cloned();
        let supported = binding.is_some();
        provider.targets.push(TargetSupport {
            target,
            supported,
            min_os: None,
            binding,
            refusal_reason: refusal.or_else(|| {
                (!supported).then(|| {
                    let slug = &schema.package_id[6..];
                    let places = schema.operations.iter().any(|op| op.name == "setBounds");
                    if slug == "desktop-window" && places && target == Target::Linux {
                        return "Wayland does not let an app place its window.".into();
                    }
                    let file = match target {
                        Target::Tvos | Target::Web => String::new(),
                        Target::Linux | Target::Windows => {
                            format!("lib.rs or modules/{slug}/{}", rust::ENTRY)
                        }
                        _ => format!(" or modules/{slug}/{}", rust::ENTRY),
                    };
                    let mut reason = format!(
                        "{} needs a {} implementation under modules/{slug}/{}/{file}",
                        schema.package_id,
                        target.as_str(),
                        target.as_str()
                    );
                    let reads = schema.views.iter().any(|view| view.name == "reading-text");
                    if slug == "reading-text" && reads && target != Target::Web {
                        reason += ". `exact module install` has one for the web. On this host, show the sentence in a `text` without its readings.";
                    }
                    let taps = schema.operations.iter().any(|op| op.name == "readMicrophone");
                    if slug == "microphone" && taps && !matches!(target, Target::Web | Target::Android) {
                        reason += ". `exact module install` has one for Android and the web. ";
                        reason += match target {
                            Target::Ios => "On iOS, `local/midi` hears a keyboard on the clock of the sounds, and `@exact/media` records a finished clip.",
                            Target::Macos => "On macOS, `@exact/media` records a finished clip.",
                            _ => "This host has no microphone input.",
                        };
                    }
                    reason
                })
            }),
            predicates: vec![],
            receipt_class: ReceiptClass::Unattended,
        });
        if supported {
            provider.default_for_targets.push(target);
            consulted.extend(files.iter().map(|name| root.join(name)));
            schema.slices[0]
                .contributions
                .push(BundleContribution::AdapterSources {
                    target,
                    paths: files,
                });
        }
    }
    Ok(())
}

struct Workspace {
    app: PathBuf,
    manifest: Value,
    stack: Vec<String>,
    consulted: BTreeSet<PathBuf>,
    cache: BTreeMap<String, Interface>,
    bound: Option<PathBuf>,
}

/// The shapes a value of `ty` needs, with the entity of each `Id` that `shapes` declares.
fn references<'a>(ty: &'a TypeRef, shapes: &[ShapeDecl], out: &mut Vec<&'a str>) {
    match ty {
        TypeRef::Named { name } => out.push(name),
        TypeRef::Id { entity } if shapes.iter().any(|s| s.name == *entity) => out.push(entity),
        TypeRef::List { item, .. } => references(item, shapes, out),
        TypeRef::Option { inner } => references(inner, shapes, out),
        _ => (),
    }
}

fn import_shapes(dst: &mut Interface, src: &Interface, name: &str) -> Result<(), String> {
    let mut todo = vec![name];
    let mut seen = BTreeSet::new();
    while let Some(n) = todo.pop() {
        if !seen.insert(n) {
            continue;
        }
        let shape = src
            .schema
            .shapes
            .iter()
            .find(|s| s.name == n)
            .ok_or_else(|| format!("{} exports no type {n}", src.schema.package_id))?;
        let origin = src.origins.get(n).unwrap_or(&src.schema.package_id);
        if let Some(existing) = dst.schema.shapes.iter().find(|s| s.name == n) {
            if existing != shape || dst.origins.get(n) != Some(origin) {
                return Err(format!("ambiguous type {n}"));
            }
        } else {
            dst.schema.shapes.push(shape.clone());
            dst.origins.insert(n.to_owned(), origin.clone());
        }
        for f in &shape.fields {
            references(&f.ty, &src.schema.shapes, &mut todo)
        }
    }
    Ok(())
}

impl Workspace {
    fn read(app: &Path, id: &str) -> Result<(Interface, Vec<PathBuf>), String> {
        Self::read_inputs(app, id, &Target::ALL)
    }
    fn read_inputs(
        app: &Path,
        id: &str,
        targets: &[Target],
    ) -> Result<(Interface, Vec<PathBuf>), String> {
        Self::read_within(app, id, targets, None)
    }
    fn read_within(
        app: &Path,
        id: &str,
        targets: &[Target],
        bound: Option<&Path>,
    ) -> Result<(Interface, Vec<PathBuf>), String> {
        let app = dunce::canonicalize(app).map_err(|e| e.to_string())?;
        let file = child(&app, "app.json")?;
        let manifest = serde_json::from_slice(&fs::read(&file).map_err(|e| e.to_string())?)
            .map_err(|e| format!("app.json: {e}"))?;
        let mut ws = Workspace {
            app,
            manifest,
            stack: vec![],
            consulted: BTreeSet::new(),
            cache: BTreeMap::new(),
            bound: bound.map(Path::to_owned),
        };
        ws.visit(id)?;
        let mut unit = ws.cache.remove(id).unwrap();
        let slug = slug(id)?;
        let root = ws.app.join("modules").join(slug);
        if let (Some(line), [target]) = (unit.push_line, targets) {
            if refuses_local_push(target.as_str()) {
                return Err(format!(
                    "modules/{slug}/module.contract:{line}:3: {PUSH_REFUSAL}"
                ));
            }
        }
        if !targets.is_empty() {
            unit.schema.providers[0].targets.clear();
            add_sources(&root, targets, &mut unit.schema, &mut ws.consulted)?;
        }
        unit.schema.validate().map_err(|errors| {
            format!("{}: {}", root.join("module.contract").display(), errors[0])
        })?;
        Ok((unit, ws.consulted.into_iter().collect()))
    }

    fn visit(&mut self, id: &str) -> Result<(), String> {
        if self.cache.contains_key(id) {
            return Ok(());
        }
        let slug = slug(id)?;
        if !listed(&self.manifest, id) {
            return Err(format!("app.json: add {id} to packages"));
        }
        if self.stack.iter().any(|p| p == id) {
            return Err(format!(
                "module import cycle: {} -> {id}",
                self.stack.join(" -> ")
            ));
        }
        if self.stack.len() >= 64 {
            return Err("module type import depth exceeds 64".into());
        }
        self.stack.push(id.to_string());
        let root = linked::module(&self.app, slug, self.bound.as_deref())?;
        let file = child(&root, "module.contract")?;
        self.consulted.insert(file.clone());
        let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let (mut unit, uses) =
            parse::read(&text, id).map_err(|e| format!("{}: {e}", file.display()))?;
        for import in uses {
            self.visit(&import.path)?;
            let other = &self.cache[&import.path];
            for n in import.names {
                if n.alias.is_some() {
                    return Err(format!(
                        "{}: use the original type name {}",
                        file.display(),
                        n.name
                    ));
                }
                import_shapes(&mut unit, other, &n.name)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
            }
        }
        for target in Target::ALL {
            unit.schema.providers[0].targets.push(TargetSupport {
                target,
                supported: false,
                min_os: None,
                binding: None,
                refusal_reason: Some("interface only".into()),
                predicates: vec![],
                receipt_class: ReceiptClass::Unattended,
            });
        }
        unit.schema
            .validate()
            .map_err(|errors| format!("{}: {}", file.display(), errors[0]))?;
        self.stack.pop();
        self.cache.insert(id.into(), unit);
        Ok(())
    }
}

/// Read and validate types and exports independently of the installed SDKs.
pub fn interface(app: &Path, package_id: &str) -> Result<ModuleSchema, String> {
    Workspace::read_inputs(app, package_id, &[]).map(|(unit, _)| unit.schema)
}

/// Public compiler declaration. Provider source is compiled separately by its target.
pub fn declaration(app: &Path, package_id: &str) -> Result<String, String> {
    let (unit, _) = Workspace::read(app, package_id)?;
    let mut doc: Value = serde_json::from_str(&export::export_declaration_json(&unit.schema)?)
        .map_err(|e| e.to_string())?;
    doc["shapeOrigins"] = serde_json::json!(unit.origins);
    if let Some(line) = unit.push_line {
        doc["pushRequirementLine"] = line.into();
    }
    for (tag, props) in unit.defaults {
        doc["views"][tag]["defaults"] = serde_json::json!(props);
    }
    for v in &unit.schema.published_values {
        doc["publishedValues"][&v.name] = serde_json::json!(v);
    }
    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
}

/// Includes the imported interfaces even for type-only dependencies.
pub fn inputs(app: &Path, package_id: &str) -> Result<Vec<PathBuf>, String> {
    inputs_within(app, package_id, None)
}

/// The [`inputs`] for a reader that stays in the folder `bound`, which holds the app.
pub fn inputs_within(
    app: &Path,
    package_id: &str,
    bound: Option<&Path>,
) -> Result<Vec<PathBuf>, String> {
    Workspace::read_within(app, package_id, &Target::ALL, bound).map(|(_, files)| files)
}

/// Only the app root can authorize a selected Android library.
pub fn android_manifest(app: &Path) -> Result<Option<Vec<u8>>, String> {
    if !app
        .join("android/AndroidManifest.xml")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let file = child(&child(app, "android")?, "AndroidManifest.xml")?;
    fs::read(file).map(Some).map_err(|e| e.to_string())
}

/// Record only permissions explicitly approved by the app, before manifest merging.
pub fn android_permissions(
    app: &Path,
    schema: &mut ModuleSchema,
    requests: &BTreeSet<(String, String)>,
) -> Result<Vec<String>, String> {
    let names = approved_android_permissions(app, &schema.package_id, requests)?;
    let slice = schema
        .slices
        .first_mut()
        .ok_or("missing app capability slice")?;
    for name in &names {
        let contribution = BundleContribution::AndroidPermission { name: name.clone() };
        if !slice.contributions.contains(&contribution) {
            slice.contributions.push(contribution);
        }
    }
    Ok(names)
}

/// The archive entries that the app approves in `android.contributions`: each with the Maven
/// coordinate of its library, or the library's path in its module.
pub fn android_contributions(app: &Path) -> Result<BTreeSet<(String, String)>, String> {
    let file = child(app, "app.json")?;
    let manifest: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| format!("app.json: {e}"))?;
    let entries = &manifest["android"]["contributions"];
    if entries.is_null() {
        return Ok(BTreeSet::new());
    }
    let entries: BTreeMap<String, Vec<String>> =
        serde_json::from_value(entries.clone()).map_err(|e| {
            format!(
                "app.json android.contributions: {e}. List the approved entries of each library."
            )
        })?;
    Ok(entries
        .into_iter()
        .flat_map(|(owner, names)| names.into_iter().map(move |name| (owner.clone(), name)))
        .collect())
}

pub fn approved_android_permissions(
    app: &Path,
    owner: &str,
    requests: &BTreeSet<(String, String)>,
) -> Result<Vec<String>, String> {
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let file = child(app, "app.json")?;
    let manifest: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| format!("app.json: {e}"))?;
    let allowed = manifest["android"]["permissions"].as_array();
    let mut missing = Vec::new();
    let mut names = BTreeSet::new();
    for (name, source) in requests {
        if name.is_empty() || !allowed.is_some_and(|a| a.iter().any(|v| v.as_str() == Some(name))) {
            missing.push(format!(
                "{owner} -> {source}: missing approval for {name}. Approve it in app.json android.permissions or use a library without it."
            ));
        }
        names.insert(name.clone());
    }
    if !missing.is_empty() {
        return Err(missing.join("\n"));
    }
    Ok(names.into_iter().collect())
}

pub fn load(app: &Path, package_id: &str, target: Target) -> Result<ModuleSchema, String> {
    let (unit, _) = Workspace::read_inputs(app, package_id, &[target])?;
    let support = unit.schema.providers[0]
        .targets
        .iter()
        .find(|t| t.target == target)
        .unwrap();
    if let Some(reason) = support.refusal_for_slice("core") {
        return Err(reason);
    }
    Ok(unit.schema)
}

/// A stored resource must never restart a provider operation declared as a send.
pub fn check_operation_modes(plan: &exact_plan::Plan, schema: &ModuleSchema) -> Result<(), String> {
    let package = &schema.package_id;
    for row in plan
        .modules
        .iter()
        .filter(|m| plan.str(m.package) == package)
    {
        let name = plan.str(row.declared);
        let matches = if row.live {
            schema.streams.iter().any(|s| s.name == name)
        } else if row.send {
            if name.contains('.') {
                continue; // View commands have their own binding.
            }
            schema
                .operations
                .iter()
                .any(|op| op.name == name && !op.read_only)
        } else {
            // Published values and one-shot reads both use non-live source rows.
            let metadata: Value = serde_json::from_str(plan.str(row.substitute))
                .map_err(|e| format!("{package}.{name}: {e}"))?;
            if metadata["publishedValue"] == true {
                schema.published_values.iter().any(|v| v.name == name)
            } else {
                schema
                    .operations
                    .iter()
                    .any(|op| op.name == name && op.read_only)
            }
        };
        if !matches {
            return Err(format!(
                "{package}.{name} is missing or has a different call mode. Recompile the app with its current module.contract"
            ));
        }
    }
    Ok(())
}

pub const WEB_VAPID: &str = "web.vapidPublicKey";
pub const VAPID_FORMAT: &str =
    "an uncompressed 65-byte P-256 public key encoded as unpadded base64url";
pub const PUSH_EVENTS: &str = "pushEvents";

/// The uncompressed P-256 point is 65 bytes starting with 04. Check the
/// base64url prefix and unused final bits. The browser checks the point.
pub fn vapid_encoding(key: &str) -> bool {
    key.len() == 87
        && matches!(key.as_bytes(), [b'B', b'A'..=b'P', ..])
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && b"AEIMQUYcgkosw048".contains(&key.as_bytes()[86])
}

pub const NOTIFICATIONS: &str = "@exact/notifications";
/// The options of `scheduleLocal` that only some hosts take. A plan records whether a call
/// passes them.
pub const REMINDER_PATH: &str = "tapUrl";
pub const REMINDER_TIMES: [&str; 2] = ["at", "daily"];

/// The clipboard writes' options that only some hosts take. The compiler records their presence.
pub const CLIPBOARD_OPTIONS: [&str; 2] = [clipboard::SENSITIVE, clipboard::EXPIRES_IN];

/// Whether a call that built this substitute passes an option whose presence the compiler records.
pub fn passes(substitute: &str, option: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(substitute)
        .is_ok_and(|v| v["declared"][option][0] == true)
}

/// The substitute of a clipboard write whose record is the text alone. It keeps which options the
/// calls pass, for target admission.
pub fn without_clipboard_options(substitute: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(substitute) else {
        return substitute.into();
    };
    for part in ["bounds", "schemaWire"] {
        if let Some(fields) = value.get_mut(part).and_then(|v| v.as_object_mut()) {
            fields.retain(|name, _| !CLIPBOARD_OPTIONS.contains(&name.as_str()));
        }
    }
    value.to_string()
}

/// Whether a call of the plan passes this option of `scheduleLocal`.
pub fn reminds_with(plan: &exact_plan::Plan, option: &str) -> bool {
    plan.modules.iter().any(|m| {
        provider_interface(plan.str(m.package)) == NOTIFICATIONS
            && passes(plan.str(m.substitute), option)
    })
}

pub fn routed_reminders(plan: &exact_plan::Plan) -> bool {
    reminds_with(plan, REMINDER_PATH)
}

pub const SCHEDULE: &str = "scheduleLocal";
pub const CANCEL: &str = "cancelLocal";
pub const SUBSCRIBE: &str = "subscribePush";
const UNSUBSCRIBE: &str = "unsubscribePush";
const BADGE: (&str, &[&str]) = ("badge", &["setAppBadge", "clearAppBadge"]);

/// A scoped name after `local/` is reserved for a linked provider.
/// It cannot collide with an app-owned slug. Keep the declaration identity
/// for target checks and exclude the provider from app source discovery.
pub fn provider_interface(id: &str) -> &str {
    match id.strip_prefix("local/") {
        Some(
            name @ (media::PACKAGE_ID
            | NOTIFICATIONS
            | MAPS
            | webview::PACKAGE_ID
            | browser::PACKAGE_ID
            | clipboard::PACKAGE_ID
            | contacts::PACKAGE_ID
            | device::PACKAGE_ID
            | local_auth::PACKAGE_ID
            | local_network::PACKAGE_ID
            | location::PACKAGE_ID
            | dictionary::PACKAGE_ID
            | passkeys::PACKAGE_ID
            | scanner::PACKAGE_ID
            | translation::PACKAGE_ID),
        ) => name,
        _ => id,
    }
}

pub fn app_owned(id: &str) -> bool {
    provider_interface(id).starts_with("local/")
}

/// Declared operation and package ID for calls that require a standalone Apple provider.
/// Collection plans retain the public ID. Bound calls use the local provider namespace.
pub fn standalone_apple_calls(plan: &exact_plan::Plan) -> impl Iterator<Item = (&str, &str)> {
    plan.modules.iter().filter_map(|m| {
        let id = plan.str(m.package);
        let name = plan.str(m.declared);
        match provider_interface(id) {
            browser::PACKAGE_ID
            | contacts::PACKAGE_ID
            | device::PACKAGE_ID
            | local_auth::PACKAGE_ID
            | local_network::PACKAGE_ID
            | location::PACKAGE_ID
            | dictionary::PACKAGE_ID
            | passkeys::PACKAGE_ID
            | scanner::PACKAGE_ID
            | translation::PACKAGE_ID => Some((name, id)),
            media::PACKAGE_ID
                if media::VIDEO_CALLS.contains(&name) || name == media::PLAYBACK_LEVEL =>
            {
                Some((name, id))
            }
            clipboard::PACKAGE_ID
                if matches!(name, clipboard::READ_TEXT | clipboard::HAS_WEB_URL) =>
            {
                Some((name, id))
            }
            _ => None,
        }
    })
}

/// The refusal of each such call, with the remedy for other iOS products.
pub fn standalone_ios_refusals(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = (String, String)> + '_ {
    standalone_apple_calls(plan).map(|(name, id)| {
        (
            format!(
                "{name} from {} requires a standalone UIKit app",
                provider_interface(id)
            ),
            format!("Use {name} without collections, Canvas drawers or worlds."),
        )
    })
}

/// Send a standard package's call to its linked provider.
pub fn bind_provider(m: &mut contract_syntax::ModuleDecl) {
    // The host writes plain text itself. A plan keeps one package for each extension, so the
    // provider needs its own.
    if m.package == clipboard::PACKAGE_ID {
        m.extension = "clipboard-calls".into();
    }
    m.package.insert_str(0, "local/");
}

pub fn bind_native_calls(file: &mut contract_syntax::File, target: &str) {
    for m in &mut file.modules {
        let slice = request_slice(&m.request);
        // The compiler leaves a write of the text alone to the host.
        let host_write = (m.package.as_str(), m.declared.as_str(), m.options.len())
            == (clipboard::PACKAGE_ID, clipboard::WRITE_TEXT, 1);
        if !host_write
            && slice.is_some_and(|slice| links_call(&m.package, slice, &m.declared, target))
        {
            bind_provider(m);
        }
    }
}

/// The slice that a package call's `schema:<slice>:<digest>` request names.
pub fn request_slice(request: &str) -> Option<&str> {
    let (slice, _) = request.strip_prefix("schema:")?.split_once(':')?;
    Some(slice)
}

/// Whether this call reads how loud an `audio` plays.
pub fn reads_level(package: &str, declared: &str) -> bool {
    provider_interface(package) == media::PACKAGE_ID && declared == media::PLAYBACK_LEVEL
}

/// Whether the target's host links a provider for this call of a standard package.
pub fn links_call(package: &str, slice: &str, declared: &str, target: &str) -> bool {
    match (package, slice, declared) {
        (media::PACKAGE_ID, media::VIDEO, name) => {
            target == "ios" && media::VIDEO_CALLS.contains(&name)
        }
        (media::PACKAGE_ID, media::PLAYBACK, media::PLAYBACK_LEVEL) => {
            matches!(target, "ios" | "android")
        }
        (media::PACKAGE_ID, media::AUDIO, media::START | media::STOP | media::LEVEL)
        | (browser::PACKAGE_ID, browser::CORE, browser::OPEN)
        | (device::PACKAGE_ID, device::CORE, _)
        | (local_auth::PACKAGE_ID, local_auth::CORE, _)
        | (local_network::PACKAGE_ID, local_network::CORE, _)
        | (passkeys::PACKAGE_ID, _, _) => {
            matches!(target, "ios" | "macos" | "android")
        }
        (contacts::PACKAGE_ID, contacts::CORE, contacts::SELECT)
        | (location::PACKAGE_ID, location::CORE, location::POSITION | location::PERMISSION) => {
            matches!(target, "ios" | "android")
        }
        (clipboard::PACKAGE_ID, clipboard::CORE, clipboard::READ_TEXT) => {
            matches!(target, "ios" | "macos" | "android" | "linux")
        }
        (clipboard::PACKAGE_ID, clipboard::CORE, clipboard::WRITE_TEXT) => target == "android",
        (clipboard::PACKAGE_ID, clipboard::CORE, clipboard::WRITE_HTML) => {
            matches!(target, "android" | "linux")
        }
        (clipboard::PACKAGE_ID, clipboard::LINK, clipboard::WRITE_URL)
        | (clipboard::PACKAGE_ID, clipboard::KINDS, clipboard::CHANGES) => target == "linux",
        (clipboard::PACKAGE_ID, clipboard::DETECT, _) => matches!(target, "ios" | "macos"),
        (webview::PACKAGE_ID, webview::BROWSER, _) => target == "macos",
        (scanner::PACKAGE_ID, _, _) => matches!(target, "ios" | "android" | "web"),
        (dictionary::PACKAGE_ID | translation::PACKAGE_ID, _, _) => {
            matches!(target, "ios" | "macos")
        }
        (NOTIFICATIONS, "local", SCHEDULE) => {
            matches!(target, "ios" | "macos" | "android" | "linux")
        }
        (NOTIFICATIONS, "dismiss", CANCEL) => {
            matches!(target, "ios" | "macos" | "android" | "linux")
        }
        (NOTIFICATIONS, "push", SUBSCRIBE | UNSUBSCRIBE) => matches!(target, "ios" | "android"),
        (NOTIFICATIONS, slice, name) if slice == BADGE.0 && BADGE.1.contains(&name) => {
            matches!(target, "ios" | "macos")
        }
        _ => false,
    }
}

/// Completes the interface of a toolchain package that only the Apple hosts provide.
fn apple_only(schema: &mut ModuleSchema, (binding, min_os): (&str, Option<&str>), elsewhere: &str) {
    schema.kind = ModuleKind::FirstParty;
    schema.version = env!("CARGO_PKG_VERSION").into();
    let provider = &mut schema.providers[0];
    provider.default_for_targets = vec![Target::Ios, Target::Macos];
    provider.targets = Target::ALL
        .into_iter()
        .map(|target| {
            let supported = provider.default_for_targets.contains(&target);
            TargetSupport {
                target,
                supported,
                min_os: min_os.filter(|_| supported).map(str::to_owned),
                binding: supported.then(|| binding.into()),
                refusal_reason: (!supported).then(|| elsewhere.into()),
                predicates: vec![],
                receipt_class: ReceiptClass::Unattended,
            }
        })
        .collect();
}

pub fn browser_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(browser::CORE, &[browser::OPEN])],
        include_bytes!("../../registry/declarations/in-app-browser.json"),
    )
}

/// Whether the plan's `writeHtml` runs in a linked provider, which calls the native sanitizer.
pub fn writes_clipboard_html(plan: &exact_plan::Plan) -> bool {
    plan.modules.iter().any(|m| {
        let id = plan.str(m.package);
        id.starts_with("local/")
            && provider_interface(id) == clipboard::PACKAGE_ID
            && plan.str(m.declared) == clipboard::WRITE_HTML
    })
}

/// Keeps only the calls of the plan. Each carries its own grant, because the calls of one slice
/// need different ones.
pub fn clipboard_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
    target: Target,
) -> Result<ModuleSchema, String> {
    use clipboard::*;
    let calls = [
        (CORE, READ_TEXT),
        (CORE, WRITE_TEXT),
        (CORE, WRITE_HTML),
        (LINK, WRITE_URL),
        (KINDS, CHANGES),
        (DETECT, HAS_WEB_URL),
    ];
    let rows = || plan.modules.iter().filter(|m| plan.str(m.package) == id);
    let called = |slice| -> Vec<&str> {
        let linked = calls.into_iter().filter(|(of, name)| {
            *of == slice
                && links_call(PACKAGE_ID, slice, name, target.as_str())
                && rows().any(|m| plan.str(m.declared) == *name)
        });
        linked.map(|(_, name)| name).collect()
    };
    let (core, link, kinds) = (called(CORE), called(LINK), called(KINDS));
    let detect = called(DETECT);
    let mut schema = linked_slice(
        plan,
        id,
        schema,
        &[
            (CORE, &core),
            (LINK, &link),
            (KINDS, &kinds),
            (DETECT, &detect),
        ],
        include_bytes!("../../registry/declarations/clipboard.json"),
    )?;
    for slice in &mut schema.slices {
        let calls = schema.operations.iter().filter(|op| op.slice == slice.name);
        let grants: BTreeSet<_> = calls.flat_map(|op| op.grants.iter().cloned()).collect();
        slice.grants = grants.into_iter().collect();
    }
    // Each call reads or replaces the whole clipboard at once, so none waits for another. Android's
    // calls run on a pool, so its writes do.
    for op in &mut schema.operations {
        if target != Target::Android || op.name == READ_TEXT {
            op.resources.clear();
        }
    }
    Ok(schema)
}

pub fn contacts_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(contacts::CORE, &[contacts::SELECT])],
        include_bytes!("../../registry/declarations/contacts.json"),
    )
}

pub fn device_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(device::CORE, device::CALLS)],
        include_bytes!("../../registry/declarations/device.json"),
    )
}

pub fn dictionary_provider(plan: &exact_plan::Plan, id: &str) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        dictionary::schema(),
        &[(dictionary::CORE, dictionary::CALLS)],
        include_bytes!("../../registry/declarations/dictionary.json"),
    )
}

pub fn local_auth_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(local_auth::CORE, local_auth::CALLS)],
        include_bytes!("../../registry/declarations/local-auth.json"),
    )
}

pub fn local_network_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(local_network::CORE, &[local_network::NEARBY])],
        include_bytes!("../../registry/declarations/local-network.json"),
    )
}

pub fn location_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(location::CORE, &[location::POSITION, location::PERMISSION])],
        include_bytes!("../../registry/declarations/location.json"),
    )
}

pub fn passkeys_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(passkeys::CORE, passkeys::CALLS)],
        include_bytes!("../../registry/declarations/passkeys.json"),
    )
}

pub fn reminder_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[
            ("local", &[SCHEDULE]),
            ("dismiss", &[CANCEL]),
            ("push", &[SUBSCRIBE, UNSUBSCRIBE]),
        ],
        include_bytes!("../../registry/declarations/notifications.json"),
    )
}

pub fn recording_schema(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
    target: Target,
) -> Result<ModuleSchema, String> {
    let mut allowed: Vec<(&str, &[&str])> =
        vec![(media::AUDIO, &[media::START, media::STOP, media::LEVEL])];
    if target == Target::Ios {
        allowed.push((media::VIDEO, media::VIDEO_CALLS));
    }
    if matches!(target, Target::Ios | Target::Android) {
        allowed.push((media::PLAYBACK, &[media::PLAYBACK_LEVEL]));
    }
    linked_slice(
        plan,
        id,
        schema,
        &allowed,
        include_bytes!("../../registry/declarations/media.json"),
    )
}

/// Verify the declaration before generating a decoder. A stored plan can only
/// link operations from the selected slice of the installed package.
fn linked_slice(
    plan: &exact_plan::Plan,
    id: &str,
    mut schema: ModuleSchema,
    allowed: &[(&str, &[&str])],
    declaration: &[u8],
) -> Result<ModuleSchema, String> {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(declaration);
    let mut selected = BTreeSet::new();
    let mut streams = BTreeSet::new();
    for row in plan.modules.iter().filter(|m| plan.str(m.package) == id) {
        let Some(&(slice, _)) = allowed
            .iter()
            .find(|(_, names)| names.contains(&plan.str(row.declared)))
        else {
            return Err(format!(
                "{id} has no provider for {}",
                plan.str(row.declared)
            ));
        };
        let name = plan.str(row.declared);
        let live = schema
            .streams
            .iter()
            .any(|s| s.slice == slice && s.name == name);
        if live {
            streams.insert(name);
        }
        if row.send == live
            || row.live != live
            || plan.str(row.request) != format!("schema:{slice}:{digest:x}")
        {
            return Err(format!("Recompile {id} with the installed {slice} schema"));
        }
        selected.insert(slice);
    }
    schema.slices.retain(|s| selected.contains(s.name.as_str()));
    schema.operations.retain(|op| {
        selected.contains(op.slice.as_str())
            && allowed
                .iter()
                .any(|(slice, names)| *slice == op.slice && names.contains(&op.name.as_str()))
    });
    if schema.slices.is_empty() {
        return Err(format!("No linked operations in {id}"));
    }
    schema.streams.retain(|s| streams.contains(s.name.as_str()));
    schema.views.clear();
    Ok(schema)
}
