//! The map of `@exact/maps`. MapLibre draws it (LLP 1172.008.000 §3.6).

use super::{libraries::Libraries, protocol, Result};
use exact_core_plan::BindingKey;
use exact_module_schema::local::maps::Level;
use exact_module_schema::{local, ModuleSchema};
use exact_schema::PropId;
use sha2::{Digest, Sha256};
use std::{borrow::Cow, collections::BTreeMap, path::Path};

pub(super) const ID: &str = local::MAPS;
pub(super) const KOTLIN_PACKAGE: &str = "exact.modules.exact_maps";

macro_rules! files {
    ($dir:literal: $($name:literal),*) => {
        [$(($name, include_str!(concat!(
            "../../../../modules/packages/maps/android/", $dir, $name
        )))),*]
    };
}
/// A file for each level of the map.
const SOURCES: [(&str, &str); 3] = files!["": "MapProvider.kt", "MapLayers.kt", "MapPoints.kt"];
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

fn linked(level: Level) -> &'static [(&'static str, &'static str)] {
    &SOURCES[..=level as usize]
}

/// The Kotlin files of the map that the plan places, for the style that `app.json` names.
pub(super) fn sources(
    plan: &exact_plan::Plan,
    config: &serde_json::Value,
    app: &Path,
) -> Result<Vec<(&'static str, Cow<'static, str>)>> {
    let level = Level::of(plan);
    points(plan, config)?;
    let mut style = format!(
        "package {KOTLIN_PACKAGE}\n\ninternal const val STYLE = {}\n",
        protocol::literal(&style(config, app)?)?
    );
    if level == Level::Camera {
        style.push_str("internal typealias MapSurface = MapCamera\n");
    }
    let mut files = vec![("MapStyle.kt", style.into())];
    for &(name, text) in linked(level) {
        // The view with points extends the one with markers, which is final in an app without points.
        let extended = level == Level::Points && name == "MapLayers.kt";
        files.push((
            name,
            if extended {
                text.replacen(CLOSED, OPEN, 1).into()
            } else {
                text.into()
            },
        ));
    }
    Ok(files)
}

const CLOSED: &str = "internal class MapSurface(";
const OPEN: &str = "internal open class MapMarkers(";

/// The files of points that the map names. The app takes them with it only if `app.json` lists them.
pub(super) fn points(plan: &exact_plan::Plan, config: &serde_json::Value) -> Result<()> {
    if Level::of(plan) != Level::Points {
        return Ok(());
    }
    let mut views = plan.views.iter();
    let map = views.find(|view| plan.str(view.package) == local::MAPS_PROVIDER);
    let tag = map.map(|view| plan.str(view.tag));
    let strings = |node: exact_plan::NodesRow, prop| {
        let bindings = node.bindings.iter().map(|id| plan.binding(id));
        let code = bindings
            .filter(move |b| b.is_prop(prop))
            .flat_map(|b| exact_plan::bytecode::instructions(plan.code(b.expr)).flatten());
        code.filter(|code| code.op == exact_plan::Opcode::Str)
            .map(|code| plan.str(exact_plan::StrId(code.args[0] as u32)))
    };
    let maps = plan
        .nodes
        .iter()
        .filter(|&node| strings(node, PropId::NativeViewModuleName).any(|name| Some(name) == tag));
    for name in maps.flat_map(|node| strings(node, PropId::NativeViewProps)) {
        let file = Path::new(name).extension().and_then(|ext| ext.to_str());
        if name.starts_with("assets/") && matches!(file, Some("geojson" | "json")) {
            packed(config, name)?;
        }
    }
    Ok(())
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
    packed(config, url)?;
    // The host names the app's `assets` folder `app_assets`.
    Ok(format!("asset://app_{url}"))
}

fn packed(config: &serde_json::Value, file: &str) -> Result<()> {
    let mut listed = config["assets"].as_array().into_iter().flatten();
    let packed = listed.any(|name| {
        name.as_str()
            .is_some_and(|name| Path::new(file).starts_with(Path::new(name.trim_end_matches('/'))))
    });
    reject_if!(!packed => "Add {file:?} to `assets` in app.json. The app takes the files of its map with it only then.");
    Ok(())
}

/// The package's row in the release record, with the digest of its sources, library and style address.
pub(super) fn record(
    plan: &exact_plan::Plan,
    style: &str,
) -> (ModuleSchema, BTreeMap<String, String>) {
    let level = Level::of(plan);
    let mut hash = Sha256::new();
    for (_, text) in linked(level).iter().chain(&PROJECT).chain(&REVIEWED) {
        hash.update(Sha256::digest(text));
    }
    hash.update(Sha256::digest(style));
    let digest = format!("{:x}", hash.finalize());
    (local::maps::projected(level), [(ID.into(), digest)].into())
}

pub(super) fn link(libraries: &mut Libraries, dir: &Path, min_sdk: u32) -> Result<()> {
    libraries
        .link_package(ID, &PROJECT, REVIEWED[0].1, Some(NATIVE), dir, min_sdk)
        .map_err(|e| format!("The map links MapLibre with Gradle on Android. {e}"))
}
