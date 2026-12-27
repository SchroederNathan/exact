//! The map of `@exact/maps`. MapLibre draws it (LLP 1172.008.000 §3.6).

use super::{libraries::Libraries, protocol, Result};
use exact_module_schema::{local, ModuleSchema};
use sha2::{Digest, Sha256};
use std::{borrow::Cow, collections::BTreeMap, path::Path};

pub(super) const ID: &str = local::MAPS;
pub(super) const KOTLIN_PACKAGE: &str = "exact.modules.exact_maps";
/// The file that only a map with markers, lines or areas links.
const LAYERS: &str = "MapLayers.kt";

macro_rules! files {
    ($dir:literal: $($name:literal),*) => {
        [$(($name, include_str!(concat!(
            "../../../../modules/packages/maps/android/", $dir, $name
        )))),*]
    };
}
const SOURCES: [(&str, &str); 2] = files!["": "MapProvider.kt", "MapLayers.kt"];
const PROJECT: [(&str, &str); 4] = files![
    "maplibre/": "build.gradle", "settings.gradle", "gradle.lockfile", "gradle/verification-metadata.xml"
];
/// What the library may add to an app's manifest.
const REVIEWED: [(&str, &str); 1] = files!["maplibre/": "AndroidManifest.xml"];
/// The renderer, by Maven coordinate and entry.
const NATIVE: (&str, &str) = (
    "org.maplibre.gl:android-sdk-opengl:13.6.1",
    "jni/arm64-v8a/libmaplibre.so",
);

pub(super) fn used(plan: &exact_plan::Plan) -> bool {
    let mut views = plan.views.iter();
    views.any(|view| plan.str(view.package) == local::MAPS_PROVIDER)
}

/// The Kotlin files of the map that the plan places, for the style that `app.json` names.
pub(super) fn sources(
    plan: &exact_plan::Plan,
    config: &serde_json::Value,
    app: &Path,
) -> Result<Vec<(&'static str, Cow<'static, str>)>> {
    let layers = local::maps::has_layers(plan);
    let mut style = format!(
        "package {KOTLIN_PACKAGE}\n\ninternal const val STYLE = {}\n",
        protocol::literal(&style(config, app)?)?
    );
    if !layers {
        style.push_str("internal typealias MapSurface = MapCamera\n");
    }
    let mut files = vec![("MapStyle.kt", style.into())];
    let linked = SOURCES
        .into_iter()
        .filter(|(name, _)| layers || *name != LAYERS);
    files.extend(linked.map(|(name, text)| (name, text.into())));
    Ok(files)
}

/// The address that MapLibre reads. An installed app has no page that a relative one starts from.
pub(super) fn style(config: &serde_json::Value, app: &Path) -> Result<String> {
    let url = config["config"][ID]["styleUrl"].as_str().unwrap_or("");
    if url
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty())
    {
        return Ok(url.into());
    }
    let plain = url.split('/').all(|part| !matches!(part, "" | "." | ".."));
    let bundled = plain && url.starts_with("assets/") && app.join(url).is_file();
    reject_if!(!bundled => "`styleUrl` of {ID} is {url:?}. On Android, write the whole https:// address of the style, or a file under assets/ without `..` in its path.");
    let mut listed = config["assets"].as_array().into_iter().flatten();
    let packed = listed.any(|name| {
        name.as_str()
            .is_some_and(|name| Path::new(url).starts_with(Path::new(name.trim_end_matches('/'))))
    });
    reject_if!(!packed => "Add {url:?} to `assets` in app.json. The app takes the style of its map with it only then.");
    // The host names the app's `assets` folder `app_assets`.
    Ok(format!("asset://app_{url}"))
}

/// The package's row in the release record, with the digest of its sources, library and style address.
pub(super) fn record(
    plan: &exact_plan::Plan,
    style: &str,
) -> (ModuleSchema, BTreeMap<String, String>) {
    let layers = local::maps::has_layers(plan);
    let mut hash = Sha256::new();
    let sources = SOURCES.iter().filter(|(name, _)| layers || *name != LAYERS);
    for (_, text) in sources.chain(&PROJECT).chain(&REVIEWED) {
        hash.update(Sha256::digest(text));
    }
    hash.update(Sha256::digest(style));
    let digest = format!("{:x}", hash.finalize());
    (local::maps::projected(layers), [(ID.into(), digest)].into())
}

pub(super) fn link(libraries: &mut Libraries, dir: &Path, min_sdk: u32) -> Result<()> {
    libraries
        .link_package(ID, &PROJECT, REVIEWED[0].1, Some(NATIVE), dir, min_sdk)
        .map_err(|e| format!("The map links MapLibre with Gradle on Android. {e}"))
}
