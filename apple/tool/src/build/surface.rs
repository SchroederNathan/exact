//! The canvases that an app's own Rust types draw (LLP 1009). The world table has a row for each.
use super::core_archive::artifacts;
use super::world::{dependency, package_name};
use super::*;
pub(super) use contract::surfaces::{crate_name, drawer};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::process::{Command, Stdio};

mod linux;
mod web;
pub use linux::library as linux_library;
pub use web::{crates, module as web_module, Module as WebModule};

type Rows = BTreeMap<String, String>;

/// Whether an app's own type draws one of the rows.
pub fn has_drawer(rows: &Rows) -> bool {
    rows.values().any(|row| drawer(row).is_some())
}

/// A Swift function that tells an app's own surface from a game's, by its name.
pub fn drawn_selector(rows: &Rows) -> String {
    let drawn = rows.iter().filter(|(_, row)| drawer(row).is_some());
    let names: Vec<_> = drawn.map(|(name, _)| name).collect();
    if names.is_empty() {
        return String::new();
    }
    format!("func drawsSurface(_ name: String?) -> Bool {{ {names:?}.contains(name) }}\n")
}

const CANVAS: u8 = exact_schema::NodeType::Canvas as u8;

/// Whether a canvas has an action for what a surface sends.
pub fn hears_surfaces(plan: &exact_plan::Plan) -> bool {
    use exact_plan::EventKind::{Error, Message};
    [Error, Message].into_iter().any(|event| {
        exact_core_plan::native_tables::listeners(plan, event)
            .any(|(_, node)| node.node_type == CANVAS)
    })
}

/// Refuses each canvas that no row draws, and `error=` on one that no surface draws.
pub fn canvas_refusals(plan: &exact_plan::Plan, rows: &Rows) -> Vec<String> {
    let mut refusals = BTreeSet::new();
    let fails: BTreeSet<_> =
        exact_core_plan::native_tables::listeners(plan, exact_plan::EventKind::Error)
            .map(|(id, _)| id)
            .collect();
    let any = has_drawer(rows);
    let nodes = (0u32..).map(exact_plan::NodesId).zip(plan.nodes.iter());
    for (node, id) in nodes
        .filter(|(_, n)| n.node_type == CANVAS)
        .filter_map(|(node, n)| Some((node, n.surface?)))
    {
        let name = plan.str(plan.surface(id).name);
        match rows.get(name).map(|row| drawer(row)) {
            None if any => refusals.insert(contract::surfaces::undrawn(name)),
            None | Some(None) if fails.contains(&node) => refusals.insert(format!(
                "surface {name:?} raises no error. Remove error= from its canvas."
            )),
            _ => false,
        };
    }
    refusals.into_iter().collect()
}

/// The name and the type of each argument, for every canvas that names a surface. A type that
/// the compiler does not know is empty.
type Calls = BTreeMap<String, BTreeSet<Vec<(String, String)>>>;

/// What a plan passes to the surfaces: the arguments of each canvas, and the app's fonts.
#[derive(Default)]
pub struct Given {
    calls: Calls,
    /// Values of `exact_apple_world::surface::Face` in Rust.
    fonts: String,
}

pub fn given(plan: &exact_plan::Plan, map: &contract::SourceMap) -> Given {
    Given {
        calls: calls(plan, map),
        fonts: fonts(plan),
    }
}

fn fonts(plan: &exact_plan::Plan) -> String {
    let mut out = String::new();
    for family in &plan.families {
        for face in family.faces.iter().map(|id| plan.face(id)) {
            let (family, source) = (plan.str(family.name), plan.str(face.source).trim());
            let (weights, italic) = ([face.weight, face.weight_max], face.italic);
            writeln!(out, "    exact_apple_world::surface::Face {{ family: {family:?}, source: {source:?}, weights: {weights:?}, italic: {italic} }},").unwrap();
        }
    }
    out
}

fn calls(plan: &exact_plan::Plan, map: &contract::SourceMap) -> Calls {
    let mut calls = Calls::new();
    let canvases = plan.nodes.iter().filter(|n| n.node_type == CANVAS);
    for id in canvases.filter_map(|n| n.surface) {
        let surface = plan.surface(id);
        let types = map.surface_signature(id).unwrap_or_default();
        let args = surface.args.iter().enumerate().map(|(index, arg)| {
            let kind = types.get(index).map_or("", |ty| ty.word());
            (plan.str(plan.surface_arg(arg).name).into(), kind.into())
        });
        let call = args.collect();
        let name = plan.str(surface.name).to_owned();
        calls.entry(name).or_default().insert(call);
    }
    calls
}

/// The package of the app's `Cargo.toml` that a type's path calls `krate`.
pub(super) fn package(app: &toml::Value, krate: &str) -> String {
    let listed = app.get("dependencies").and_then(toml::Value::as_table);
    package_name(app)
        .into_iter()
        .chain(
            listed
                .into_iter()
                .flat_map(|t| t.keys().map(String::as_str)),
        )
        .find(|package| crate_name(package).as_deref() == Some(krate))
        .unwrap_or(krate)
        .into()
}

/// The checkout by the path that the crate in `dir` gives it, for Cargo takes two paths to
/// one crate as two crates.
pub(super) fn engine(root: &Path, dir: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let path = dependency(&toml::from_str(&text).ok()?, dir, "exact-gpu-surface")?;
    let own = root.join("gpu/surface").canonicalize().ok()?;
    let same = path.ends_with("gpu/surface") && path.canonicalize().ok()? == own;
    same.then(|| path.ancestors().nth(2).unwrap().into())
}

pub(super) fn header() -> &'static str {
    include_str!("../../../world/include/exact_world_surface.h")
}

/// Members of `SessionView` that `SurfaceView.swift` needs. `ready` says when the session takes
/// an event, and `post` sends one.
pub fn swift_hooks(base: &str, events: bool, ready: &str, post: &str) -> String {
    let post = if events {
        format!("\n    let kind: SceneNativeEvent = failed ? .imageerror : .message{post}")
    } else {
        String::new()
    };
    format!(
        "  typealias SurfaceBase = {base}
  var takesSurfaceEvents: Bool {{ {ready} }}
  func postSurfaceEvent(_ id: UInt32, _ value: String, failed: Bool = false) {{{post}}}
"
    )
}

/// The file in the world table's crate that lists the app's fonts.
pub(super) const FONTS: &str = "surface-fonts.rs";

pub(super) fn shader_file(index: usize) -> String {
    format!("surface-{index}.shaders")
}

/// Compiles the pipelines that each surface declares, and answers their bundles. The program
/// that does it links the surface's crate, so the crate must build here. `target` is the
/// name that a world's `bake_shaders` takes, [`linux::TARGET`] or [`web::TARGET`], for which the
/// program checks the shaders alone. `crate_dir` holds the world table, which on Apple platforms also
/// includes the app's fonts.
pub(super) fn bake(
    root: &Path,
    (rows, given): (&Rows, &Given),
    dirs: &BTreeMap<String, PathBuf>,
    lock: Option<&Path>,
    target: &str,
    crate_dir: &Path,
) -> Result<Vec<Vec<u8>>> {
    let metal = |platform| format!("exact_gpu_manifest::MetalTarget::{platform}");
    let platform = match target {
        "ios" => metal("Ios"),
        "ios-sim" => metal("IosSimulator"),
        linux::TARGET => linux::shaders(),
        web::TARGET => String::new(),
        _ => metal("MacOs"),
    };
    let mut crates = BTreeMap::<&str, Vec<(usize, &str, &str)>>::new();
    for (index, (name, row)) in rows.iter().enumerate() {
        if let Some((krate, path)) = drawer(row) {
            crates.entry(krate).or_default().push((index, name, path));
        }
    }
    if !crates.is_empty() && target != web::TARGET {
        let fonts = format!("&[\n{}]\n", given.fonts);
        fs::write(crate_dir.join(FONTS), fonts)?;
    }
    let table = fs::read_to_string(crate_dir.join("Cargo.toml"))?;
    let table: toml::Value = toml::from_str(&table).map_err(|e| e.to_string())?;
    let mut bundles = Vec::new();
    for (krate, surfaces) in crates {
        let dir = &dirs[surfaces[0].1];
        let engine = engine(root, dir).unwrap_or_else(|| root.into());
        let mut dependencies = toml::map::Map::new();
        for (name, path) in [
            ("exact-gpu-bake", engine.join("gpu/bake")),
            ("exact-gpu-manifest", engine.join("gpu/manifest")),
        ] {
            dependencies.insert(name.into(), path_dependency(&path));
        }
        if target == linux::TARGET {
            let bake = dependencies["exact-gpu-bake"].as_table_mut();
            let features = vec!["vulkan"].into();
            bake.expect("a table").insert("features".into(), features);
        }
        let mut package = path_dependency(dir);
        let fields = package.as_table_mut().expect("a table");
        let own = fs::read_to_string(dir.join("Cargo.toml"))?;
        let own: toml::Value = toml::from_str(&own).map_err(|e| e.to_string())?;
        fields.insert("package".into(), package_name(&own).unwrap_or(krate).into());
        dependencies.insert(krate.into(), package);
        let mut manifest = toml::toml! {
            [workspace]

            [package]
            name = "exact-surface-bake"
            version = "0.1.0"
            edition = "2021"
            publish = false

            [[bin]]
            name = "exact-surface-bake"
            path = "main.rs"
        };
        manifest.insert("dependencies".into(), dependencies.into());
        if let Some(patches) = table.get("patch") {
            manifest.insert("patch".into(), patches.clone());
        }
        let mut source = String::from(
            "fn main() -> std::process::ExitCode {\n    exact_gpu_bake::write_surfaces([\n",
        );
        let files: Vec<_> = surfaces
            .iter()
            .map(|(index, ..)| crate_dir.join(shader_file(*index)))
            .collect();
        for ((_, name, path), file) in surfaces.iter().zip(&files) {
            let calls: String = given
                .calls
                .get(*name)
                .into_iter()
                .flatten()
                .map(|call| format!("&{call:?}, "))
                .collect();
            if target == web::TARGET {
                writeln!(source, "        ({file:?}, exact_gpu_bake::check_surface::<{path}>({name:?}, {krate:?}, &[{calls}]).map(|()| Vec::new())),").unwrap();
                continue;
            }
            writeln!(source, "        ({file:?}, exact_gpu_bake::bake_surface::<{path}>({name:?}, {krate:?}, {platform}, &[{calls}])),").unwrap();
        }
        source.push_str("    ])\n}\n");
        let program = crate_dir.join(format!("bake-{krate}"));
        fs::create_dir_all(&program)?;
        let written = toml::to_string(&manifest).map_err(|e| e.to_string())?;
        fs::write(program.join("Cargo.toml"), written)?;
        fs::write(program.join("main.rs"), source)?;
        if let Some(lock) = lock.filter(|_| !program.join("Cargo.lock").exists()) {
            fs::copy(lock, program.join("Cargo.lock"))?;
        }
        let output = cargo(root)?
            .args(["run", "--quiet", "--manifest-path"])
            .arg(program.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", crate_dir.join("bake-target"))
            // The caller's flags are for the device's build, which holds no WGSL.
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_BUILD_TARGET")
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| format!("cannot run cargo to bake {krate}: {e}"))?;
        // `exact_gpu_bake::REFUSED`: the program printed what the author can fix.
        reject_if!(output.status.code() == Some(3) =>
            "{}", String::from_utf8_lossy(&output.stdout).trim());
        reject_if!(!output.status.success() =>
            "{krate} must also build on this machine, which bakes its shaders. Move device-only dependencies under [target.…dependencies].");
        for file in files {
            bundles.push(fs::read(&file)?);
        }
    }
    Ok(bundles)
}

/// Cargo with the Rust version of Exact, whose crates a surface links. The app can be in a folder
/// where another version is the default.
fn cargo(root: &Path) -> Result<Command> {
    let mut cargo = Command::new("cargo");
    if std::env::var_os("RUSTUP_TOOLCHAIN").is_none() {
        let pin = fs::read_to_string(root.join("rust-toolchain.toml"))?;
        let pin: toml::Value = toml::from_str(&pin).map_err(|e| e.to_string())?;
        if let Some(channel) = pin["toolchain"]["channel"].as_str() {
            cargo.env("RUSTUP_TOOLCHAIN", channel);
        }
    }
    Ok(cargo)
}

/// The file of `package` that ends in `extension`, where Cargo's messages say it wrote it.
fn built(messages: &[u8], package: &str, extension: &str) -> Option<PathBuf> {
    let messages = String::from_utf8_lossy(messages);
    artifacts(&messages, &package.replace('-', "_"))
        .filter_map(|row| {
            let mut files = row["filenames"]
                .as_array()?
                .iter()
                .filter_map(|f| f.as_str());
            files.find(|f| f.ends_with(extension)).map(PathBuf::from)
        })
        .last()
}

/// The files that Cargo's record of a build lists, where a space in a name has a backslash.
fn sources(record: &str) -> impl Iterator<Item = PathBuf> + '_ {
    let files = record.split_once(": ").map_or("", |(_, files)| files);
    let files = files.trim_end().replace("\\ ", "\0");
    let files: Vec<_> = files.split(' ').map(|f| f.replace('\0', " ")).collect();
    files
        .into_iter()
        .filter(|f| !f.is_empty())
        .map(PathBuf::from)
}

fn path_dependency(path: &Path) -> toml::Value {
    let mut table = toml::map::Map::new();
    table.insert("path".into(), path.display().to_string().into());
    toml::Value::Table(table)
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod tests;
