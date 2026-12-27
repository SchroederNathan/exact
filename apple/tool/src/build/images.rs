use super::*;
pub use contract::uses_image_data;
use contract_types::url::RASTER_DATA_IMAGE_PREFIXES;
use exact_core_plan::BindingKey;
use exact_schema::{PropId, StyleId};

/// Generate both Apple loaders from the same headers as Contract admission.
pub fn image_loader_swift(data: bool, cache_only: bool) -> String {
    // Erase the AppKit flight discriminator and UIKit waiter rank in ordinary image builds.
    let (test, field) = if cache_only {
        (
            "kind == 3",
            "let value: T?\n  init(_ value: T?) { self.value = value }",
        )
    } else {
        ("false", "var value: T? { nil }\n  init(_ value: T?) {}")
    };
    format!(
        "@inline(__always) func cacheOnlyImage(_ kind: UInt32) -> Bool {{ {test} }}\n\
         struct CacheOnlyField<T: Hashable>: Hashable {{\n  {field}\n}}\n{}",
        image_data_swift(data)
    )
}

fn image_data_swift(enabled: bool) -> String {
    if !enabled {
        return "import Foundation\nimport ImageIO\n@inline(__always) func imageDataURL(_: String, limit: Int, capture: (Data) -> Void = { _ in }) throws -> CGImageSource? { nil }\n".into();
    }
    format!(
        "extension ImagePixels {{\n  static let dataHeaders = {RASTER_DATA_IMAGE_PREFIXES:?}\n  static let headerLimit = {}\n}}\n{}",
        RASTER_DATA_IMAGE_PREFIXES.iter().map(|h| h.len()).max().unwrap(),
        include_str!("../../../image-pipeline/ImageData.swift")
    )
}

/// An atom's icon can be a picture that only a running app names.
pub fn uses_images(plan: &exact_plan::Plan) -> bool {
    selection::native(plan, "Image") || exact_core_plan::atom_faces(plan)
}

pub(super) const IMAGE_EDGES: &str = include_str!("../../../image-pipeline/ImageEdges.swift");

pub(super) fn uses_symbol_paint(plan: &exact_plan::Plan) -> bool {
    use StyleId::*;
    plan.bindings
        .iter()
        .any(|b| matches!(b.style_id(), Some(SymbolRendering | TextColor | TintColor)))
}

pub(super) fn uses_edges(plan: &exact_plan::Plan) -> bool {
    selection::native_property(plan, &[PropId::SafeAreaExtend])
}

pub(super) fn attach_sources(sources: &mut Vec<PathBuf>, image_load: bool) {
    sources.group("swift", &["ImageLoader", "ImageView", "ImageHost"]);
    sources.group(
        "image-pipeline",
        &["ImageDecodeScheduler", "ImageDiskCache", "ImagePixels"],
    );
    sources.swift(image_load, "swift/ImageLoad");
}

impl swift_hooks::SwiftHooks {
    pub(super) fn select_image_readers(&mut self, plan: &exact_plan::Plan, reloadable: bool) {
        self.image_data = self.images && (reloadable || uses_image_data(plan));
        self.image_cache_only =
            self.images && (reloadable || contract::cache_only_image(plan).is_some());
        self.image_edges = self.images && (reloadable || uses_edges(plan));
        self.symbol_paint = self.images && (reloadable || uses_symbol_paint(plan));
    }
}

impl core_product::Selected {
    pub(super) fn image_readers(
        &self,
        plan: &exact_plan::Plan,
        resident: bool,
        canvas: Option<canvas::Configuration>,
    ) -> (bool, bool, ImageEvents) {
        let shared = resident || self.is_dynamic_core();
        let images = canvas.map_or_else(|| shared || uses_images(plan), |c| c.images);
        let control_hit = images && (shared || selection::image_control_hit(plan));
        let events = ImageEvents::select(plan, images, shared && canvas.is_none());
        (images, control_hit, events)
    }
}

/// Select the callbacks separately. An app that handles only failures
/// should not queue a native event for every decoded image.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImageEvents {
    pub load: bool,
    pub error: bool,
}

impl ImageEvents {
    pub fn select(plan: &exact_plan::Plan, images: bool, all: bool) -> Self {
        if !images || all {
            return Self {
                load: images,
                error: images,
            };
        }
        let mut hooks = Self::default();
        for node in plan
            .nodes
            .iter()
            .filter(|n| n.node_type == exact_schema::NodeType::Image as u8)
        {
            for id in node.handlers.iter() {
                let event = plan.handler(id).event;
                hooks.load |= event == EventKind::Load;
                hooks.error |= event == EventKind::Error;
            }
        }
        hooks
    }

    pub fn any(self) -> bool {
        self.load || self.error
    }

    pub(super) fn emit(self, out: &mut String) {
        crate::swift_sources! {out;
            self.any() => [IMAGE_LOAD_HOOKS];
            self.load => [IMAGE_LOADED];
            self.error => [IMAGE_FAILED];
        }
    }
}

/// Whether a plan needs the image result coordinator.
pub fn plan_uses_image_load(plan: &exact_plan::Plan) -> bool {
    ImageEvents::select(plan, true, false).any()
}

const IMAGE_LOAD_HOOKS: &str = "\
@MainActor @inline(__always) func syncImageLoadSourceHook(_ view: SessionView, _ id: UInt32, _ generation: UInt32, _ kind: UInt32, _ source: String) { ImageLoadHost.syncSource(view, id: id, generation: generation, kind: kind, source: source) }
@MainActor @inline(__always) func resetImageLoadHook(_ view: SessionView, _ id: UInt32) { ImageLoadHost.reset(view, id: id) }
@MainActor @inline(__always) func resumeImageLoadHost(_ view: SessionView) { ImageLoadHost.resume(view) }
@MainActor @inline(__always) func closeImageLoadHost(_ view: SessionView) { ImageLoadHost.detach(from: view) }
";
const IMAGE_LOADED: &str = "\
@MainActor @inline(__always) func notifyImageLoadedHook(_ view: SessionView, _ id: UInt32, _ generation: UInt32, _ kind: UInt32, _ source: String, _ imageView: UIView?) { ImageLoadHost.notify(view, id: id, generation: generation, kind: kind, source: source, view: imageView, event: .load) }
";
const IMAGE_FAILED: &str = "\
@MainActor @inline(__always) func notifyImageFailedHook(_ view: SessionView, _ id: UInt32, _ generation: UInt32, _ kind: UInt32, _ source: String, _ imageView: UIView?) { ImageLoadHost.notify(view, id: id, generation: generation, kind: kind, source: source, view: imageView, event: .imageerror) }
";

pub(super) fn refresh_assets(
    bundle: &Path,
    app_dir: &Path,
    map: &contract::SourceMap,
    copy: bool,
) -> Result<()> {
    let assets = bundle.join("assets");
    for dir in [&assets, &bundle.join("ExactImages")] {
        if dir.is_dir() {
            fs::remove_dir_all(dir)?;
        }
    }
    if copy && app_dir.join("assets").is_dir() {
        copy_assets(&app_dir.join("assets"), &assets)?;
        exact_apple_stamp::stamp::bake_svg_images(bundle, map)
            .map_err(|e| Failure::check(e.to_string()))?;
    }
    Ok(())
}

const SESSION_HEADER: &str = include_str!("../../../include/Session.h");

/// The image consumer has the same C surface, selected by its generated host registry.
pub(super) fn image_api(admission: bool) -> Result<(String, String)> {
    image_api_from(SESSION_HEADER, admission)
}
fn image_api_from(source: &str, admission: bool) -> Result<(String, String)> {
    for implementation in [
        include_str!("../../../src/snapshot.rs"),
        include_str!("../../../src/revision.rs"),
        include_str!("../../../src/observation.rs"),
    ] {
        for line in implementation.lines() {
            if let Some(declaration) = line.strip_prefix("pub unsafe extern \"C\" fn ") {
                let name = declaration.split('(').next().unwrap();
                let count = source.matches(&format!("{name}(")).count();
                reject_if!(count != 1 =>
                    "image export {name} has {count} declarations; restore exactly one in Session.h");
            }
        }
    }
    let (mut header, mut swift) = (String::new(), String::new());
    // The flat admission block in Session.h also guards the callback types.
    let mut omit = false;
    for line in source.lines() {
        match line {
            "#ifdef SCENE_ADMISSION" => omit = !admission,
            "#endif" => omit = false,
            _ => {}
        }
        if omit || !line.ends_with(';') {
            continue;
        }
        let Some(start) = line.find("exact_") else {
            continue;
        };
        let end = line[start..]
            .find('(')
            .ok_or("C image export has no parameters; restore its declaration")?
            + start;
        let name = &line[start..end];
        if !name.starts_with("exact_snapshot_") && !name.starts_with("exact_revision_") {
            continue;
        }
        reject_if!(source.matches(&format!("{name}(")).count() != 1 =>
            "image export {name} must have one declaration; restore Session.h");
        let image = name.replacen("exact_", "exact_images_", 1);
        let declaration = line.replace(name, &image);
        header += &if name.ends_with("_header") {
            declaration.replace(&format!("*{image}"), &format!("* _Nonnull {image}"))
        } else {
            declaration
        };
        header.push('\n');
        if name.starts_with("exact_snapshot_visit_") {
            // Swift infers a closure for an untyped alias, but visitors cross back into C.
            header += &format!("typedef __typeof__(&{image}) {name}_fn;\n");
            swift += &format!("let {name}: {name}_fn = {image}\n");
        } else {
            swift += &format!("let {name} = {image}\n");
        }
    }
    Ok((header, swift))
}

/// Whether app.json names assets, or widgets that can draw them.
pub(super) fn declared(manifest: &contract::Manifest) -> bool {
    manifest.json.get("assets").is_some() || manifest.json.pointer("/widgets/0").is_some()
}

pub(super) fn copy_assets(from: &Path, to: &Path) -> Result<()> {
    resident::copy_dir(from, to, false)
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
