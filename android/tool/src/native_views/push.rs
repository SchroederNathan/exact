//! Firebase Cloud Messaging for an app that calls `subscribePush` or `unsubscribePush`.

use super::{libraries::Libraries, library, maps, scanner, webkit, write, Result};
use exact_module_schema::{local, Target};
use exact_pkg_notifications as notifications;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;

const SETTINGS: &str = "google-services.json";

/// The package that serves the push calls of an app.
fn provider(plan: &exact_plan::Plan) -> Option<&str> {
    let mut calls = plan.modules.iter().filter_map(|row| {
        let push = plan.str(row.request).starts_with("schema:push:");
        push.then(|| plan.str(row.package))
    });
    calls.find(|id| local::provider_interface(id) == notifications::PACKAGE_ID)
}

pub(crate) fn used(plan: &exact_plan::Plan) -> bool {
    provider(plan).is_some()
}

/// The packages in the release record: those with libraries that the build links.
pub(crate) fn recorded(plan: &exact_plan::Plan) -> BTreeSet<&str> {
    let mut ids = library::app_modules(plan);
    ids.extend(provider(plan).map(local::provider_interface));
    ids.extend(webkit::used(plan).then_some(webkit::ID));
    ids.extend(scanner::used(plan).then_some(scanner::ID));
    ids.extend(maps::used(plan).then_some(maps::ID));
    ids
}

/// The release record. It ties the APK to the libraries of this package too.
pub(crate) fn record(app: &Path, plan: &exact_plan::Plan) -> Result<Option<Vec<u8>>> {
    let mut linked = Vec::new();
    if let Some(id) = provider(plan) {
        let schema = local::reminder_provider(plan, id, notifications::schema())?;
        let settings =
            std::fs::read_to_string(app.join(SETTINGS)).map_err(|e| format!("{SETTINGS}: {e}"))?;
        let files = notifications::ANDROID_PUSH_PROJECT.map(|(_, text)| text);
        let mut hash = Sha256::new();
        for text in [
            notifications::ANDROID_PUSH_SOURCE,
            notifications::ANDROID_PUSH_MANIFEST,
            &settings,
        ]
        .into_iter()
        .chain(files)
        {
            hash.update(Sha256::digest(text));
        }
        let digest = format!("{:x}", hash.finalize());
        linked.push((schema, [(notifications::PACKAGE_ID.into(), digest)].into()));
    }
    if webkit::used(plan) {
        linked.push(webkit::record());
    }
    if scanner::used(plan) {
        linked.push(scanner::record(plan)?);
    }
    if maps::used(plan) {
        let style = maps::style(&crate::hybrid_verify::app_config(app)?, app)?;
        linked.push(maps::record(plan, &style));
    }
    let record = local::release_record(app, plan, Target::Android, linked)?;
    let bytes = record.map(|record| serde_json::to_vec_pretty(&record));
    bytes.transpose().map_err(|e| e.to_string())
}

/// The app's client in `google-services.json`, as the
/// [string resources](https://firebase.google.com/docs/projects/multiprojects) that Firebase reads.
pub(super) fn settings(root: &Path, package: &str) -> Result<String> {
    let add = format!("Add the Android app {package} to your Firebase project and save its {SETTINGS} beside app.json.");
    let text = std::fs::read(root.join(SETTINGS))
        .map_err(|e| format!("Push on Android needs {SETTINGS}: {e}. {add}"))?;
    let file: serde_json::Value =
        serde_json::from_slice(&text).map_err(|e| format!("{SETTINGS}: {e}. {add}"))?;
    let mut clients = file["client"].as_array().into_iter().flatten();
    let client = clients
        .find(|c| c["client_info"]["android_client_info"]["package_name"] == package)
        .ok_or_else(|| format!("{SETTINGS} has no client for {package}. {add}"))?;
    let project = &file["project_info"];
    let mut xml = String::from("<resources>");
    for (name, value) in [
        ("google_app_id", &client["client_info"]["mobilesdk_app_id"]),
        ("google_api_key", &client["api_key"][0]["current_key"]),
        ("gcm_defaultSenderId", &project["project_number"]),
        ("project_id", &project["project_id"]),
    ] {
        let plain = |s: &&str| {
            let known = |b: u8| b.is_ascii_alphanumeric() || b"-._:".contains(&b);
            !s.is_empty() && s.bytes().all(known)
        };
        let value = value.as_str().filter(plain).ok_or_else(|| {
            format!("{SETTINGS} has no valid {name} for {package}. Download the file again.")
        })?;
        xml.push_str(&format!(
            "<string name=\"{name}\" translatable=\"false\">{value}</string>"
        ));
    }
    Ok(xml + "</resources>")
}

/// Write the provider, and the channels for the service that Android starts without the app's activity.
pub(super) fn sources(dir: &Path, channels: &str) -> Result<()> {
    let list = Some(channels).filter(|c| !c.is_empty());
    let package = notifications::KOTLIN_PACKAGE;
    write(dir, "PushProvider.kt", notifications::ANDROID_PUSH_SOURCE)?;
    write(
        dir,
        "PushChannels.kt",
        format!(
            "package {package}\n\ninternal val pushChannels: List<ReminderChannel> = {}\n",
            list.unwrap_or("emptyList()")
        ),
    )
}

/// Resolve Firebase from the package's locked project and link it.
pub(super) fn link(libraries: &mut Libraries, dir: &Path, min_sdk: u32) -> Result<()> {
    libraries
        .link_package(
            notifications::PACKAGE_ID,
            &notifications::ANDROID_PUSH_PROJECT,
            notifications::ANDROID_PUSH_MANIFEST,
            Some(notifications::ANDROID_PUSH_NATIVE),
            dir,
            min_sdk,
        )
        .map_err(|e| format!("Push on Android links Firebase with Gradle. {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_take_the_client_of_the_package() {
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/packages/notifications/tests/alarm");
        let strings = super::settings(&app, "dev.exact.alarm").unwrap();
        for (name, value) in [
            ("google_app_id", "1:100000000001:android:00000000000000bb"),
            ("google_api_key", "alarm-key-for-tests"),
            ("gcm_defaultSenderId", "100000000001"),
            ("project_id", "exact-alarm-test"),
        ] {
            let row = format!("<string name=\"{name}\" translatable=\"false\">{value}</string>");
            assert!(strings.contains(&row), "{strings}");
        }
    }
}
