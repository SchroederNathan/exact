//! Project only the app approvals used by a selected Apple provider.
use super::*;
use exact_plan_analysis::device::{
    icloud_container as container_named, Device, CLOUDKIT, DEVICES, ICLOUD_CONTAINERS,
    ICLOUD_DOCUMENTS, ICLOUD_ENVIRONMENT, ICLOUD_GRANTS, UBIQUITY_CONTAINERS,
};

const HEALTH_BACKGROUND: &str = "device.health-background";

#[derive(Default, serde::Serialize)]
pub struct AppleAccess {
    pub names: Vec<String>,
    pub purposes: BTreeMap<String, String>,
    /// Texts that a grant writes only if the app gives one. No release pins them, so an
    /// app released before the build wrote them keeps its updates.
    #[serde(skip)]
    pub optional_purposes: BTreeMap<String, String>,
    pub schemes: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub background_modes: BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live_activities: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passkey_domain: Option<String>,
    /// The Bonjour services that the app can search for.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub service_types: BTreeSet<String>,
    /// The CloudKit container that the grant names. Without one it follows the iOS bundle ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icloud_container: Option<String>,
    /// The same for the iCloud Documents grant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icloud_documents: Option<String>,
    /// iOS `Info.plist` keys set to true. A release pins them through `names`.
    #[serde(skip)]
    pub flags: BTreeSet<&'static str>,
    /// macOS signing entitlements. A release pins them through `names`.
    #[serde(skip)]
    pub entitlements: BTreeSet<&'static str>,
}

fn purpose<'a>(permissions: &'a Value, key: &str) -> Option<&'a str> {
    let text = permissions[key].as_str()?.trim();
    (!text.is_empty()).then_some(text)
}

impl AppleAccess {
    /// The iCloud container that the app's line for this grant names.
    pub fn container(&self, grant: &str) -> Option<&str> {
        match grant {
            CLOUDKIT => self.icloud_container.as_deref(),
            ICLOUD_DOCUMENTS => self.icloud_documents.as_deref(),
            _ => None,
        }
    }

    /// Take the texts that the app gives for these keys. Return whether it gives any.
    fn offer(&mut self, keys: &[&str], permissions: &Value) -> bool {
        let mut any = false;
        for key in keys {
            if let Some(text) = purpose(permissions, key) {
                self.optional_purposes.insert((*key).into(), text.into());
                any = true;
            }
        }
        any
    }
}

#[derive(Debug)]
pub struct AppleAccessError {
    pub message: String,
    pub missing_purpose: Option<&'static str>,
}

impl From<String> for AppleAccessError {
    fn from(message: String) -> Self {
        Self {
            message,
            missing_purpose: None,
        }
    }
}

pub(super) const CALLS: &str = "device.calls";
pub(super) const PUSH: &str = "device.calls-push";
const LIVE_ACTIVITIES: &str = "device.live-activities";
pub(super) const NO_PUSH: &str =
    "Remove device.calls-push. Exact cannot wake the app for a VoIP push. \
    On iOS, use device.calls only for calls while the app is running.";
const RECORDING: &str = "geolocation.background-updates";
/// The provider runs at each start of the process, before a window opens.
pub const LAUNCH: &str = "app.launch";
const PURPOSE: &str = "NSLocationWhenInUseUsageDescription";

pub(super) fn check_background_requirements(
    grants: &[GrantSpec],
    target: Target,
) -> Result<(), String> {
    let requires = |key| {
        grants
            .iter()
            .any(|grant| matches!(grant, GrantSpec::Capability { name } if name == key))
    };
    for (capability, base) in [
        (RECORDING, Some("geolocation")),
        (CALLS, Some("media.microphone")),
        (LAUNCH, None),
    ] {
        if !requires(capability) {
            continue;
        }
        if target != Target::Ios {
            return Err(format!(
                "{capability} is iOS only. Select a provider without {capability} on {}.",
                target.as_str()
            ));
        }
        if let Some(base) = base.filter(|base| !requires(base)) {
            return Err(format!(
                "Declare requires {base} alongside requires {capability} in module.contract."
            ));
        }
    }
    for (grant, instead) in [
        (
            CLOUDKIT,
            "reach the container through CloudKit Web Services",
        ),
        (ICLOUD_DOCUMENTS, "read a file that the person picks"),
        (HEALTH_BACKGROUND, "read new samples when the app opens"),
    ] {
        if requires(grant) && target != Target::Ios {
            return Err(format!(
                "{grant} is iOS only. On {}, select a module without it. That module can {instead}.",
                target.as_str()
            ));
        }
    }
    let rows: Vec<_> = capabilities(grants)
        .filter_map(|name| Some((name, row(name)?)))
        .collect();
    for (name, needs) in rows.iter().filter_map(|(name, r)| Some((name, r.needs?))) {
        // The call transport names its microphone above. Push is not wired to a row.
        if !matches!(*name, CALLS | "device.push") && !rows.iter().any(|(_, r)| r.name == needs) {
            return Err(format!(
                "Declare requires device.{needs} alongside requires {name} in module.contract."
            ));
        }
    }
    Ok(())
}

fn capabilities(grants: &[GrantSpec]) -> impl Iterator<Item = &str> {
    grants.iter().filter_map(|grant| match grant {
        GrantSpec::Capability { name } => Some(name.as_str()),
        _ => None,
    })
}

/// The table's row for a capability of a module. Location has rules of its own,
/// and a device name without a row belongs to the app.
fn row(name: &str) -> Option<&'static Device> {
    let name = match name {
        "media.camera" => "camera",
        "media.microphone" => "microphone",
        "contacts.read" => "contacts",
        "photos.library" => "photos",
        "speech.recognize" => "speech-recognition",
        "local-auth" => name,
        _ => name
            .strip_prefix("device.")
            .filter(|name| !name.starts_with("geolocation"))?,
    };
    DEVICES.iter().find(|row| row.name == name)
}

/// The row of a device whose iOS entitlements the build signs. Both signers check these.
fn signed_row(name: &str) -> Option<&'static Device> {
    row(name).filter(|row| {
        matches!(
            row.name,
            "health-read" | "health-write" | "health-background" | "cloudkit" | "icloud-documents"
        )
    })
}

/// Whether this grant line of `app.json` can add an iOS signing entitlement.
pub fn signs_entitlements(line: &str) -> bool {
    line.split_whitespace()
        .next()
        .and_then(signed_row)
        .is_some()
}

/// What a device's capability signs on iOS.
pub fn ios_entitlements(
    name: &str,
    app_id: &str,
    container: Option<&str>,
    development: bool,
) -> BTreeMap<String, Value> {
    let Some(row) = signed_row(name) else {
        return BTreeMap::new();
    };
    let value = |key: &str| match key {
        ICLOUD_CONTAINERS | UBIQUITY_CONTAINERS => {
            vec![container.map_or_else(|| format!("iCloud.{app_id}"), str::to_owned)].into()
        }
        ICLOUD_ENVIRONMENT if development => "Development".into(),
        ICLOUD_ENVIRONMENT => "Production".into(),
        _ => (row.ios_entitlement_values.iter())
            .find(|(name, _)| *name == key)
            .map_or(Value::Bool(true), |(_, values)| (*values).into()),
    };
    (row.ios_entitlements.iter())
        .map(|key| ((*key).into(), value(key)))
        .collect()
}

/// The container that this iCloud grant names in `app.json`. Other grants name none.
pub fn icloud_container(manifest: &Value, grant: &str) -> Result<Option<String>, String> {
    if !ICLOUD_GRANTS.contains(&grant) {
        return Ok(None);
    }
    let container = container_named(grant, grant_lines(manifest))
        .map_err(|errors| format!("app.json grants: {}", errors.join("; ")))?;
    Ok(container.map(str::to_owned))
}

/// `NSUbiquitousContainers` describes containers of the app, so the app must have each one.
pub(super) fn ubiquitous_containers(manifest: &Value, value: &Value) -> Result<(), String> {
    let field = "host.ios.infoPlist.NSUbiquitousContainers";
    let Some(containers) = value.as_object() else {
        return Err(format!(
            "{field}: use an object whose keys are iCloud container names"
        ));
    };
    let granted = if approves(manifest, ICLOUD_DOCUMENTS) {
        let id = [
            &manifest["host"]["ios"]["bundleId"],
            &manifest["app"]["id"],
            &manifest["id"],
        ];
        let own = id.iter().find_map(|id| id.as_str()).unwrap_or_default();
        icloud_container(manifest, ICLOUD_DOCUMENTS)?.or_else(|| Some(format!("iCloud.{own}")))
    } else {
        None
    };
    match containers
        .keys()
        .find(|name| Some(*name) != granted.as_ref())
    {
        Some(name) => Err(format!(
            "{field} names {name}, which the app does not have. \
             Add \"{ICLOUD_DOCUMENTS} {name}\" to app.json grants, or remove {name}. \
             An app has one iCloud Documents container."
        )),
        None => Ok(()),
    }
}

fn mac_location(name: &str) -> Option<&'static Device> {
    let name = name.strip_prefix("device.").unwrap_or(name);
    DEVICES
        .iter()
        .find(|row| row.name == name && name.starts_with("geolocation"))
}

/// The grant of a module that writes this usage text on this host.
pub(super) fn usage_grant(key: &str, target: Target) -> Option<String> {
    if key == "NSRemindersFullAccessUsageDescription" {
        return Some("reminders.write".into());
    }
    let ios = target == Target::Ios;
    let writes = |required: bool| {
        DEVICES.iter().find(|row| {
            match (ios, required) {
                (true, true) => row.ios,
                (true, false) => row.ios_optional,
                (false, true) => row.macos,
                (false, false) => row.macos_optional,
            }
            .contains(&key)
        })
    };
    let name = writes(true).or_else(|| writes(false))?.name;
    Some(match name {
        "geolocation" | "local-auth" => name.into(),
        _ => format!("device.{name}"),
    })
}

fn location_keys(manifest: &Value) -> Result<(), String> {
    fn refuse(field: &str) -> String {
        format!(
            "Remove {field}. iOS local modules use When In Use authorization. \
             For foreground use, remove allowsBackgroundLocationUpdates = true from Swift too, \
             or iOS terminates the app. To keep recording after lock, declare requires geolocation \
             and requires {RECORDING} in module.contract, approve both in app.json grants and \
             explain locked-screen recording in apple.permissions.{PURPOSE}. \
             Leave location out of host.ios.backgroundModes. The builder adds it automatically."
        )
    }
    for key in [
        "NSLocationAlwaysAndWhenInUseUsageDescription",
        "NSLocationAlwaysUsageDescription",
    ] {
        if manifest["apple"]["permissions"].get(key).is_some() {
            return Err(refuse(&format!("apple.permissions.{key}")));
        }
    }
    if background_modes(manifest)
        .iter()
        .any(|mode| mode == "location")
    {
        return Err(refuse("location from host.ios.backgroundModes"));
    }
    Ok(())
}

/// Modes that the builder derives from grants.
fn granted_modes(manifest: &Value) -> Result<(), String> {
    for (mode, grants) in [
        ("voip", "media.microphone and device.calls"),
        (
            "bluetooth-central",
            "device.bluetooth and device.bluetooth-background",
        ),
    ] {
        if background_modes(manifest).iter().any(|m| m == mode) {
            return Err(format!("Remove {mode} from host.ios.backgroundModes. Require {grants} in the iOS provider and approve both in app.json grants."));
        }
    }
    Ok(())
}

fn background_modes(manifest: &Value) -> &[Value] {
    manifest["host"]["ios"]["backgroundModes"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

pub fn requests_background_audio(manifest: &Value) -> bool {
    background_modes(manifest)
        .iter()
        .any(|mode| mode == "audio")
}

/// Standard Swift providers also use the local/ prefix. A recording control
/// needs background audio even if the app has no playback element.
pub fn ios_background_audio<'a>(
    manifest: &Value,
    providers: impl IntoIterator<Item = &'a str>,
    elements: bool,
) -> Result<bool, String> {
    if !requests_background_audio(manifest) {
        return Ok(false);
    }
    if let Some(other) = background_modes(manifest)
        .iter()
        .find(|mode| *mode != "audio")
    {
        location_keys(manifest)?;
        granted_modes(manifest)?;
        return Err(format!("Remove {other} from host.ios.backgroundModes. Only audio can be set here. Declare scheduled work in background_tasks."));
    }
    if !elements
        && !providers.into_iter().any(|id| {
            app_owned(id)
                || (manifest.get("controls").is_some()
                    && provider_interface(id) == media::PACKAGE_ID)
        })
    {
        return Err("Remove audio from host.ios.backgroundModes, link a local/ package that plays audio, or use audio or a video with audiovisualBackgroundPlaybackPolicy.".into());
    }
    Ok(true)
}

pub fn ios_calls_requested(manifest: &Value) -> Result<bool, String> {
    let mut requested = false;
    for line in manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let Some(name) = line.split_whitespace().next() else {
            continue;
        };
        if name == PUSH {
            return Err(NO_PUSH.into());
        }
        if name == CALLS && line != CALLS {
            return Err(format!(
                "Use {CALLS} without a purpose key. Explain microphone use in \
                 apple.permissions.NSMicrophoneUsageDescription."
            ));
        }
        requested |= name == CALLS;
    }
    if requested && requests_background_audio(manifest) {
        return Err("Remove audio from host.ios.backgroundModes. The device.calls provider already supplies audio and voip.".into());
    }
    Ok(requested)
}

/// App approvals cover the union of selected providers, including an empty selection.
pub fn check_ios_background(
    manifest: &Value,
    selected: &BTreeSet<GrantSpec>,
) -> Result<(), String> {
    location_keys(manifest)?;
    granted_modes(manifest)?;
    let granted = |name| {
        let grants = manifest["grants"].as_array();
        grants.is_some_and(|grants| grants.iter().any(|grant| grant == name))
    };
    for (name, requested) in [
        (RECORDING, granted(RECORDING)),
        (LAUNCH, granted(LAUNCH)),
        (CALLS, ios_calls_requested(manifest)?),
    ] {
        if requested && !selected.contains(&GrantSpec::Capability { name: name.into() }) {
            return Err(format!(
                "Remove {name} from app.json grants or select a provider that requires it."
            ));
        }
    }
    Ok(())
}

fn picked_file_grant(target: Target, name: &str) -> bool {
    matches!(
        (target, name),
        (Target::Ios, "fs.read" | "fs.write") | (Target::Macos, "fs.read")
    )
}

pub fn apple_access(
    app: &Path,
    id: &str,
    target: Target,
    required: &[GrantSpec],
) -> Result<AppleAccess, AppleAccessError> {
    let mut result = AppleAccess::default();
    if required.is_empty() {
        return Ok(result);
    }
    check_background_requirements(required, target)?;
    let manifest = release::read_manifest(app)?;
    let permissions = &manifest["apple"]["permissions"];
    for grant in required {
        if let GrantSpec::Capability { name } = grant {
            if picked_file_grant(target, name) {
                if !permits_temporary_files(&manifest, name) {
                    return Err(format!("{id} requires {name} app:/tmp in app.json grants").into());
                }
                result.names.push(name.clone());
                continue;
            }
        }
        let name = approved_capability(&manifest, id, grant)?;
        result.names.push(name.clone());
        let keys: &[&'static str] = match name.as_str() {
            "auth.redirect" => {
                let settings = &manifest["host"][target.as_str()];
                let field = format!("host.{}.urlSchemes", target.as_str());
                if target == Target::Macos && settings.get("urlSchemes").is_none() {
                    // Older Mac apps register callback schemes as protocol handlers.
                    result.schemes.extend(protocol_routes(app)?.into_keys());
                } else if let Some(items) = settings["urlSchemes"].as_array() {
                    for value in items {
                        let scheme = value.as_str().unwrap_or_default().to_ascii_lowercase();
                        if !valid_scheme(&scheme) || matches!(scheme.as_str(), "http" | "https") {
                            return Err(format!("{id} needs a custom callback scheme in app.json {field} for {name}").into());
                        }
                        result.schemes.insert(scheme);
                    }
                }
                if result.schemes.is_empty() {
                    return Err(format!(
                        "{id} needs an app callback scheme in app.json {field} for {name}"
                    )
                    .into());
                }
                continue;
            }
            "reminders.write" => {
                // Reminders have no entitlement of their own.
                let calendar = row("device.calendar").filter(|_| target == Target::Macos);
                result
                    .entitlements
                    .extend(calendar.and_then(|row| row.hardened));
                &["NSRemindersFullAccessUsageDescription"]
            }
            "geolocation" if target == Target::Ios => {
                location_keys(&manifest)?;
                &[PURPOSE]
            }
            local_network::GRANT => {
                result
                    .service_types
                    .extend(service_types(&manifest).map(str::to_owned));
                &["NSLocalNetworkUsageDescription"]
            }
            passkeys::GRANT => {
                result.passkey_domain = Some(passkeys::rp_id(&manifest)?.into());
                continue;
            }
            CLOUDKIT => {
                result.icloud_container = icloud_container(&manifest, name)?;
                continue;
            }
            ICLOUD_DOCUMENTS => {
                result.icloud_documents = icloud_container(&manifest, name)?;
                continue;
            }
            LIVE_ACTIVITIES => {
                result.live_activities = target == Target::Ios;
                continue;
            }
            RECORDING => {
                result.background_modes.insert("location".into());
                continue;
            }
            "geolocation-background"
            | "geolocation-always"
            | "geolocation.background"
            | "geolocation.always"
                if target == Target::Ios =>
            {
                return Err(format!("{id} cannot request {name} on iOS. Use geolocation for When In Use location only.").into());
            }
            _ => match row(&name) {
                Some(row) if target == Target::Ios => {
                    result.offer(row.ios_optional, permissions);
                    if name.starts_with("device.") {
                        result.flags.extend(row.ios_flags);
                    }
                    // `background_tasks` declares scheduled work and its modes.
                    if row.ios_tasks.is_empty() {
                        let modes = row.ios_modes.iter().copied().map(String::from);
                        result.background_modes.extend(modes);
                    }
                    row.ios
                }
                other => {
                    let Some(row) = other.or_else(|| match target {
                        Target::Macos => mac_location(&name),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let offered = result.offer(row.macos_optional, permissions);
                    if offered || row.macos_optional.is_empty() {
                        result.entitlements.extend(row.hardened);
                    }
                    row.macos
                }
            },
        };
        for key in keys.iter().copied() {
            let purpose = purpose(permissions, key).ok_or_else(|| AppleAccessError {
                message: format!(
                    "{id} requires a purpose for {name} in app.json apple.permissions.{key}"
                ),
                missing_purpose: Some(key),
            })?;
            result.purposes.insert(key.into(), purpose.into());
        }
    }
    Ok(result)
}

pub struct AppleProvider {
    pub schema: ModuleSchema,
    pub access: AppleAccess,
    pub temporary_files: bool,
    pub picked_files: bool,
    pub directory: PathBuf,
    pub sources: Vec<PathBuf>,
    /// What a provider written in Rust builds from. It has no Swift sources.
    pub library: BTreeSet<PathBuf>,
    pub implementations: BTreeMap<String, String>,
}

/// Select sources and grants from the same slice. The tool supplies the
/// schemas because provider packages themselves depend on this crate.
pub fn apple_provider(
    app: &Path,
    target: Target,
    plan: &exact_plan::Plan,
    id: &str,
    root: &Path,
    (
        media_schema,
        notification_schema,
        browser_schema,
        clipboard_schema,
        contacts_schema,
        device_schema,
        local_auth_schema,
        local_network_schema,
        location_schema,
        passkeys_schema,
    ): (
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
    ),
) -> Result<AppleProvider, AppleAccessError> {
    let mut recording = matches!(target, Target::Ios | Target::Macos)
        && provider_interface(id) == media::PACKAGE_ID;
    let (schema, folder, mut sources) = if recording {
        let schema = recording_schema(plan, id, media_schema(), target)?;
        let folder = root.join("modules/packages/media/swift");
        let playback = schema.slice(media::PLAYBACK).is_some();
        recording = !playback || schema.slices.len() > 1;
        let control =
            target == Target::Ios && release::read_manifest(app)?.get("controls").is_some();
        let mut sources = if recording {
            vec![
                folder.join("ExactMedia.swift"),
                folder.join(if control {
                    "ControlProvider.swift"
                } else {
                    "RecordingProvider.swift"
                }),
            ]
        } else {
            vec![folder.join("PlaybackProvider.swift")]
        };
        let audio = schema.slice(media::AUDIO).is_some();
        if audio {
            sources.push(folder.join("Voice.swift"));
            sources.push(folder.join("VoiceProvider.swift"));
        }
        if schema.slice(media::VIDEO).is_some() {
            sources.push(folder.join("Movie.swift"));
            sources.push(folder.join("VideoProvider.swift"));
            if !audio {
                sources.push(folder.join("MovieProvider.swift"));
            }
        } else if recording && !control {
            sources.push(folder.join("AudioProvider.swift"));
        }
        if schema.streams.iter().any(|s| s.name == media::LEVEL) {
            sources.push(folder.join("RecordingLevel.swift"));
        }
        if playback {
            sources.push(folder.join("PlaybackLevel.swift"));
        }
        (schema, folder, sources)
    } else if provider_interface(id) == browser::PACKAGE_ID {
        let schema = browser_provider(plan, id, browser_schema())?;
        let folder = root.join("modules/packages/in-app-browser");
        if fs::read(folder.join("swift/Browser.swift")).as_deref().ok()
            != Some(
                include_bytes!("../../../packages/in-app-browser/swift/Browser.swift").as_slice(),
            )
        {
            return Err(format!("openBrowser needs the matching Browser.swift. Reinstall the Apple toolchain with {}.", browser::PACKAGE_ID).into());
        }
        let paths = schema.slices[0]
            .adapter_sources(target)
            .ok_or_else(|| format!("No browser provider for {}", target.as_str()))?;
        let sources = paths.iter().map(|path| folder.join(path)).collect();
        (schema, folder, sources)
    } else if let package @ (clipboard::PACKAGE_ID
    | contacts::PACKAGE_ID
    | device::PACKAGE_ID
    | dictionary::PACKAGE_ID
    | local_auth::PACKAGE_ID
    | local_network::PACKAGE_ID
    | location::PACKAGE_ID
    | passkeys::PACKAGE_ID) = provider_interface(id)
    {
        let schema = match package {
            clipboard::PACKAGE_ID => clipboard_provider(plan, id, clipboard_schema(), target),
            contacts::PACKAGE_ID => contacts_provider(plan, id, contacts_schema()),
            device::PACKAGE_ID => device_provider(plan, id, device_schema()),
            dictionary::PACKAGE_ID => dictionary_provider(plan, id),
            local_auth::PACKAGE_ID => local_auth_provider(plan, id, local_auth_schema()),
            local_network::PACKAGE_ID => local_network_provider(plan, id, local_network_schema()),
            location::PACKAGE_ID => location_provider(plan, id, location_schema()),
            _ => passkeys_provider(plan, id, passkeys_schema()),
        }?;
        let name = &package["@exact/".len()..];
        let folder = root.join("modules/packages").join(name);
        let mut sources = BTreeSet::new();
        for slice in &schema.slices {
            let paths = slice
                .adapter_sources(target)
                .ok_or_else(|| format!("No {name} provider for {}", target.as_str()))?;
            sources.extend(paths.iter().map(|path| folder.join(path)));
        }
        (schema, folder, sources.into_iter().collect())
    } else if target == Target::Ios && id == SCANNER_PROVIDER {
        let schema = scanner::linked(plan)?;
        let folder = root.join("modules/packages/barcode-scanner");
        let sources = scanner::sources(&schema);
        let sources = sources.into_iter().map(|name| folder.join(name)).collect();
        (schema, folder, sources)
    } else if matches!(target, Target::Ios | Target::Macos)
        && provider_interface(id) == translation::PACKAGE_ID
    {
        let schema = linked_slice(
            plan,
            id,
            translation::schema(),
            translation::CALLS,
            include_bytes!("../../../registry/declarations/translation.json"),
        )?;
        let folder = root.join("modules/packages/translation");
        let sources = schema
            .slices
            .iter()
            .flat_map(|s| s.adapter_sources(target).unwrap())
            .map(|name| folder.join(name))
            .collect::<BTreeSet<_>>();
        (schema, folder, sources.into_iter().collect())
    } else if matches!(target, Target::Ios | Target::Macos)
        && provider_interface(id) == NOTIFICATIONS
    {
        let mut allowed: Vec<(&str, &[&str])> =
            vec![("local", &[SCHEDULE]), ("dismiss", &[CANCEL]), BADGE];
        if target == Target::Ios {
            allowed.push(("push", &[SUBSCRIBE, UNSUBSCRIBE]));
        }
        let schema = linked_slice(
            plan,
            id,
            notification_schema(),
            &allowed,
            include_bytes!("../../../registry/declarations/notifications.json"),
        )?;
        let folder = root.join("modules/packages/notifications/swift");
        let calls = |name| schema.operations.iter().any(|op| op.name == name);
        let mut sources = if calls(SCHEDULE) {
            vec![
                folder.join("ExactNotifications.swift"),
                folder.join("NotificationProvider.swift"),
            ]
        } else {
            vec![folder.join("PushOnly.swift")]
        };
        if calls(CANCEL) {
            sources.push(folder.join("CancelProvider.swift"));
        }
        if calls(SUBSCRIBE) {
            sources.push(folder.join("PushProvider.swift"));
        }
        if schema.slices.iter().any(|slice| slice.name == BADGE.0) {
            sources.push(folder.join(match target {
                Target::Macos => "DockBadge.swift",
                _ => "BadgeProvider.swift",
            }));
        }
        (schema, folder, sources)
    } else {
        let (schema, folder) = if id == BROWSER_PROVIDER {
            (
                webview::provider(plan, target)?,
                root.join("modules/packages/webview"),
            )
        } else if id == MAPS_PROVIDER {
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest(include_bytes!("../../../registry/declarations/maps.json"));
            let layers = maps::has_layers(plan);
            let prefix = if layers { maps::OVERLAYS } else { maps::CAMERA };
            let expected = format!("{prefix}{digest:x}");
            let mut views = plan.views.iter().filter(|v| plan.str(v.package) == id);
            if views
                .next()
                .is_none_or(|v| plan.str(v.extension) != expected)
                || views.next().is_some()
            {
                return Err(format!("Recompile {MAPS} with the installed camera schema").into());
            }
            let folder = root.join("modules/packages/maps");
            let source = fs::read(folder.join("swift/MapProvider.swift"));
            if source.as_deref().ok() != Some(maps::SWIFT) {
                return Err(format!(
                    "{MAPS} needs the matching MapProvider.swift. Reinstall the Apple toolchain with the MapKit provider."
                ).into());
            }
            if layers
                && fs::read(folder.join("swift/MapLayers.swift"))
                    .as_deref()
                    .ok()
                    != Some(maps::LAYERS)
            {
                return Err(format!("Reinstall {MAPS} with the matching MapLayers.swift.").into());
            }
            (maps::projected(maps::Level::of(plan)), folder)
        } else {
            (load(app, id, target)?, app.join("modules").join(slug(id)?))
        };
        let sources = schema.slices[0]
            .adapter_sources(target)
            .ok_or_else(|| format!("{id} needs Swift sources for {}", target.as_str()))?
            .iter()
            .map(|path| folder.join(path))
            .collect();
        (schema, folder, sources)
    };
    let grants: Vec<_> = schema
        .slices
        .iter()
        .flat_map(|s| s.grants.iter().cloned())
        .collect();
    let access = apple_access(app, &schema.package_id, target, &grants)?;
    let mut implementations = BTreeMap::new();
    if !app_owned(id) && id != MAPS_PROVIDER {
        let package = &schema.package_id;
        // An update can change none of these: the binary holds the purposes, the domain and the types.
        let fixed = match &access.passkey_domain {
            Some(domain) => serde_json::to_vec(domain),
            None if !access.service_types.is_empty() => {
                serde_json::to_vec(&(&access.purposes, &access.service_types))
            }
            None => serde_json::to_vec(&access.purposes),
        }
        .map_err(|e| e.to_string())?;
        implementations.insert(package.clone(), crate::digest::sha256_hex(&fixed));
        // Pin files separately so an update can drop a slice and its sources.
        for file in &sources {
            let name = file
                .strip_prefix(&folder)
                .map_err(|e| e.to_string())?
                .display();
            let bytes = fs::read(file).map_err(|e| {
                format!("{package} needs {name} ({e}). Reinstall the Apple toolchain.")
            })?;
            implementations.insert(
                format!("{package}/{name}"),
                crate::digest::sha256_hex(&bytes),
            );
        }
    }
    let mut library = BTreeSet::new();
    if rust::selected(&schema, target) {
        library = rust::inputs(&folder)?;
        sources.clear();
    }
    let picked_files = access.names.iter().any(|g| picked_file_grant(target, g));
    Ok(AppleProvider {
        implementations,
        schema,
        access,
        temporary_files: recording || picked_files,
        picked_files,
        directory: folder.join(target.as_str()),
        sources,
        library,
    })
}
