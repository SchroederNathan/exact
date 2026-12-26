//! Canvases that an app's own Rust type draws (LLP 1009 D17), mounted as a bundled game's are.
//! One module holds every surface of the app, and a canvas's options say which one it is.
use super::{bundle::Delivery, shader};
use crate::diagnostic::{input_error, refusal, INPUT, STATIC};
use crate::{plan::Plan, ResolveInput};
use exact_kernel_style::StyleId;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

type Files = BTreeMap<String, Vec<u8>>;

/// The compiled surfaces.
pub struct Module {
    /// `surface.wasm` and the glue that it imports, or why the surfaces did not compile.
    pub files: Result<Files, String>,
    /// The files that it was built from, or that can repair it.
    pub sources: Vec<PathBuf>,
}

/// Compiles the types that draw an app's surfaces, by the names of their canvases. The CLI
/// supplies it, because the publisher runs no compiler of its own.
pub type Compile = fn(
    app: &Path,
    rows: &BTreeMap<String, String>,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
) -> Module;

/// How a build compiles the surfaces, and what it made of them.
#[derive(Clone, Default)]
pub(crate) struct Compiler {
    pub(crate) compile: Option<Compile>,
    /// A build that emits its pages twice compiles once.
    module: Option<Rc<Module>>,
}

const RUNTIME: [(&str, &str); 3] = [
    ("embed.mjs", include_str!("../../gpu/surface/web/embed.mjs")),
    (
        "worker.mjs",
        include_str!("../../gpu/surface/web/worker.mjs"),
    ),
    (
        "glyphs.mjs",
        include_str!("../../gpu/surface/web/glyphs.mjs"),
    ),
];

impl super::Worlds {
    /// Compiles and publishes the surfaces that the plan's canvases name.
    pub(crate) fn init_surfaces(
        manifest: &Value,
        plan: &mut Plan,
        map: &contract::SourceMap,
        census: &mut crate::census::Census,
        app: &Path,
        (inputs, assets): (&mut Files, &mut Files),
        static_only: bool,
        resolve: &mut ResolveInput,
    ) -> Result<(), Box<exact_diag::Diagnostic>> {
        if manifest.get("surfaces").is_none() {
            return Ok(());
        }
        let input = |why: String| input_error("Correct \"surfaces\" in app.json")(why);
        let games = manifest["worlds"].as_object().into_iter().flatten();
        let mut rows = games
            .filter_map(|(name, row)| Some((name.clone(), row.as_str()?.to_owned())))
            .collect();
        contract::surfaces::declare(manifest, &mut rows).map_err(input)?;
        rows.retain(|_, row| contract::surfaces::drawer(row).is_some());
        if rows.is_empty() {
            return Ok(());
        }
        let mut worlds = std::mem::take(&mut plan.facts.worlds);
        if let Some(name) = rows.keys().find(|name| worlds.contains(name)) {
            return Err(input(format!(
                "{name:?} is in \"surfaces\" and in \"worlds\". Keep one."
            )));
        }
        let mut sites = Vec::new();
        for (site, node) in plan.nodes.iter().enumerate() {
            let Some(id) = node.surface else { continue };
            let name = plan.str(plan.surface(id).name);
            if let Some(row) = rows.keys().position(|row| row == name) {
                sites.push((site, id, name.to_owned(), row));
                if crate::mode::style(plan, &node, StyleId::TouchAction).is_some() {
                    worlds.touch.insert(site);
                }
            } else if !worlds.contains(name) && manifest["web_drawers"].get(name).is_none() {
                return Err(input(contract::surfaces::undrawn(name)));
            }
        }
        for (site, _, name, _) in &sites {
            let why = if static_only || census.embed.is_some() {
                "a surface needs a live standalone document"
            } else if shader::read_from_two_places(plan, *site, name) {
                super::bundle::ONE_PLACE
            } else {
                continue;
            };
            let fix = "Mount one canvas of the surface, on a page that runs scripts";
            let mut error = refusal(STATIC, format!("surface {name:?}: {why}"), fix);
            error.range = crate::provenance::range(map, *site, app).ok();
            return Err(error.into());
        }
        if sites.is_empty() {
            plan.facts.worlds = worlds;
            return Ok(());
        }
        let mut files = Files::new();
        if !census.check_only {
            let module = census.surfaces.module(app, &rows, plan, map);
            for source in &module.sources {
                // The watcher of `exact dev` learns of the file from the lookup.
                let own = resolve(source).ok();
                let own = own.as_ref().and_then(|file| file.strip_prefix(app).ok());
                if let Some((name, bytes)) =
                    own.and_then(|file| Some((file.to_str()?, std::fs::read(source).ok()?)))
                {
                    inputs.insert(name.to_owned(), bytes);
                }
            }
            let fix = "Correct the surface's crate or its canvas, then run exact build web";
            files = (module.files.clone()).map_err(|why| refusal(INPUT, why, fix))?;
        }
        let runtime = RUNTIME.iter().chain(&shader::RING);
        files.extend(runtime.map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec())));
        let url = shader::publish("embed.mjs", files, assets);
        let fonts = fonts(plan);
        for (site, id, name, row) in sites {
            let types = map.surface_signature(id).unwrap_or_default();
            let mut args = Vec::new();
            let mut live = Vec::new();
            for (index, arg) in plan.surface(id).args.iter().enumerate() {
                let arg = plan.surface_arg(arg);
                let name = plan.str(arg.name).to_owned();
                args.push(json!([name, types.get(index).map_or("", |ty| ty.word())]));
                live.push((name, arg.expr));
            }
            let options = json!({ "row": row, "args": args, "fonts": fonts });
            worlds.options.insert(site, options.to_string());
            if !live.is_empty() {
                worlds.live.insert(id.0, live);
            }
            worlds
                .bundles
                .entry(name.clone())
                .or_insert_with(|| Delivery {
                    url: url.clone(),
                    messages: BTreeMap::new(),
                });
            worlds.names.insert(name);
        }
        worlds.surfaces = true;
        plan.facts.worlds = worlds;
        census.worlds = plan.facts.worlds.clone();
        Ok(())
    }
}

impl Compiler {
    pub(crate) fn new(compile: Option<Compile>) -> Self {
        Self {
            compile,
            module: None,
        }
    }
    fn module(
        &mut self,
        app: &Path,
        rows: &BTreeMap<String, String>,
        plan: &Plan,
        map: &contract::SourceMap,
    ) -> Rc<Module> {
        let compile = || match self.compile {
            Some(compile) => compile(app, rows, plan, map),
            None => Module {
                files: Err("This build has no Rust compiler for \"surfaces\"".into()),
                sources: Vec::new(),
            },
        };
        self.module
            .get_or_insert_with(|| Rc::new(compile()))
            .clone()
    }
}

/// The faces that the Contract declares, for the worker, which does not see the page's.
fn fonts(plan: &Plan) -> Vec<Value> {
    let faces = plan.families.iter().flat_map(|family| {
        let faces = family.faces.iter().map(|id| plan.face(id));
        faces.map(move |face| (plan.str(family.name), face))
    });
    faces
        .map(|(family, face)| {
            json!({
                "family": family,
                "url": crate::assets::url_for(plan, plan.str(face.source)),
                "weight": [face.weight, face.weight_max],
                "italic": face.italic,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "world_surface_tests.rs"]
mod tests;
