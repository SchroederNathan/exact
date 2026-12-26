//! Shader canvases (LLP 1181), mounted as a bundled game's are. The bundle is the
//! same for every shader; what a canvas draws is in its options.
use super::bundle::Delivery;
use crate::diagnostic::{refusal, STATIC};
use crate::plan::Plan;
use exact_filesystem::Directory;
use exact_gpu_bake::canvas::{fragment, Fragment, ARGUMENTS, BUILT_INS};
use exact_plan::{Code, Value};
use exact_plan_analysis::surface_record::{shader_number, surface_name, SHADER, SOURCE};
use serde_json::{json, Map};
use std::{collections::BTreeMap, path::Path};

type Files = BTreeMap<String, Vec<u8>>;

/// The canvas behind a shader's children. It takes no input, so touches scroll the page.
pub(super) const STYLE: &str =
    "position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;z-index:-1;";

const RUNTIME: [(&str, &str); 2] = [
    (
        "embed.mjs",
        include_str!("../../modules/packages/shader/web/shader-canvas.mjs"),
    ),
    (
        "timeline.mjs",
        include_str!("../../modules/packages/shader/web/shader-timeline.mjs"),
    ),
];

/// The WebGPU executor.
pub(super) const RING: [(&str, &str); 5] = [
    ("ring.mjs", include_str!("../../gpu/ring/ring.mjs")),
    (
        "command-reader.mjs",
        include_str!("../../gpu/ring/command-reader.mjs"),
    ),
    (
        "frame-schema.mjs",
        include_str!("../../gpu/ring/frame-schema.mjs"),
    ),
    (
        "reply-schema.mjs",
        include_str!("../../gpu/ring/reply-schema.mjs"),
    ),
    (
        "shared/replies.mjs",
        include_str!("../../gpu/web/shared/replies.mjs"),
    ),
];

pub(super) fn is(name: &str) -> bool {
    name.starts_with(SHADER)
}

/// Read, check and publish the shader of each canvas that draws one.
pub(super) fn init(
    plan: &mut Plan,
    map: &contract::SourceMap,
    app: &Path,
    inputs: &mut Files,
    assets: &mut Files,
    static_only: bool,
) -> Result<(), Box<exact_diag::Diagnostic>> {
    let mut worlds = std::mem::take(&mut plan.facts.worlds);
    for (site, node) in plan.nodes.iter().enumerate() {
        let Some(id) = node.surface else { continue };
        let name = plan.str(plan.surface(id).name);
        if !is(name) {
            continue;
        }
        let read = if static_only {
            Err("a shader canvas needs a live standalone document".into())
        } else if read_from_two_places(plan, site, name) {
            Err(super::bundle::ONE_PLACE.into())
        } else {
            options(plan, id, app, inputs, assets)
        };
        let (options, live) = read.map_err(|why| {
            let mut error = refusal(
                STATIC,
                format!("shader: {why}"),
                "Give the shader one @fragment entry, and pass each member of its uniform struct by name",
            );
            error.id = "analyze-surface-shader".into();
            error.range = crate::provenance::range(map, site, app).ok();
            error
        })?;
        worlds.options.insert(site, options);
        if !live.is_empty() {
            worlds.live.insert(id.0, live);
        }
        worlds.names.insert(name.to_owned());
        let delivery = worlds.bundles.entry(name.to_owned());
        delivery.or_insert_with(|| Delivery {
            url: {
                let runtime = RUNTIME.iter().chain(&RING);
                let runtime =
                    runtime.map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec()));
                publish("embed.mjs", runtime.collect(), assets)
            },
            messages: BTreeMap::new(),
        });
    }
    plan.facts.worlds = worlds;
    Ok(())
}

/// Whether a resource reads the state of more than one mounted canvas under `name`.
pub(super) fn read_from_two_places(plan: &Plan, site: usize, name: &str) -> bool {
    let named = |node: &exact_plan::NodesRow| {
        (node.surface).is_some_and(|id| plan.str(plan.surface(id).name) == name)
    };
    plan.resources
        .iter()
        .any(|row| plan.str(row.source) == SOURCE && surface_name(plan, row) == Some(name))
        && (crate::projection::props::idref::repeated_site(plan, site)
            || plan.nodes.iter().filter(|node| named(node)).count() > 1)
}

/// The address of the file `first`, in a directory named by the contents of them all.
pub(super) fn publish(first: &str, files: Files, assets: &mut Files) -> String {
    let digest = crate::witness::canonical_artifact_digest(&files);
    for (name, bytes) in files {
        assets.insert(format!("worlds/{digest}/{name}"), bytes);
    }
    format!("/worlds/{digest}/{first}")
}

/// One canvas's options, and its computed arguments.
fn options(
    plan: &Plan,
    surface: exact_plan::SurfacesId,
    app: &Path,
    inputs: &mut Files,
    assets: &mut Files,
) -> Result<(String, Vec<(String, Code)>), String> {
    let mut values = Map::new();
    let mut live = Vec::new();
    for id in plan.surface(surface).args.iter() {
        let arg = plan.surface_arg(id);
        let name = plan.str(arg.name).to_owned();
        match crate::bindings::constant_value(plan, arg.expr) {
            Some(known) => {
                values.insert(name, value(&known));
            }
            None => live.push((name, arg.expr)),
        }
    }
    let src = values.remove("src");
    let src = src
        .as_ref()
        .and_then(|src| src.as_str())
        .unwrap_or_default();
    let wgsl = read(app, src).map_err(|why| format!("{src}: {why}"))?;
    let text = std::str::from_utf8(&wgsl).map_err(|_| format!("{src} is not UTF-8 text"))?;
    let shader =
        fragment(text).map_err(|e| format!("{src}:{}:{}: {}", e.line, e.column, e.message))?;
    check(&shader, src, &values, &live)?;
    let alpha = values
        .remove("alphaMode")
        .unwrap_or_else(|| "opaque".into());
    let members: Vec<_> = shader
        .members
        .iter()
        .map(|m| json!([m.name, [m.kind, m.offset]]))
        .collect();
    let options = json!({
        "wgsl": publish("shader.wgsl", [("shader.wgsl".into(), wgsl.clone())].into(), assets), "entry": shader.entry,
        "size": shader.size, "members": members, "values": values, "alphaMode": alpha,
        "live": live.iter().map(|(name, _)| name).collect::<Vec<_>>(),
    });
    inputs.insert(src.to_owned(), wgsl);
    Ok((options.to_string(), live))
}

fn read(app: &Path, src: &str) -> Result<Vec<u8>, String> {
    let root = Directory::root(app.to_str().ok_or("the app's path is not UTF-8")?, false);
    root.and_then(|root| root.parent(src, false))
        .and_then(|(parent, leaf)| parent.read(&leaf))
        .map_err(|e| e.to_string())
}

/// A value no argument takes is null, which `check` refuses.
fn value(value: &Value) -> serde_json::Value {
    match value {
        Value::Number(n) => json!(n),
        Value::List(items) => items.iter().map(self::value).collect(),
        value => value.as_str().into(),
    }
}

/// Hold the arguments to the canvas's own ranges and the members the shader declares.
fn check(
    shader: &Fragment,
    src: &str,
    values: &Map<String, serde_json::Value>,
    live: &[(String, Code)],
) -> Result<(), String> {
    for (name, value) in values {
        shader_number(name, value.as_f64())?;
    }
    let given = || values.keys().chain(live.iter().map(|(name, _)| name));
    for name in given().filter(|name| !ARGUMENTS.contains(&name.as_str())) {
        let Some(member) = shader.members.iter().find(|m| m.name == *name) else {
            let members: Vec<_> = shader.members.iter().map(|m| m.name.as_str()).collect();
            return Err(format!(
                "{src} has no uniform `{name}`; its uniforms are: {}",
                members.join(", ")
            ));
        };
        if BUILT_INS.iter().any(|(built_in, _)| built_in == name) {
            return Err(format!("`{name}` is filled in by the canvas: remove it"));
        }
        if let Some(value) = values.get(name) {
            holds(member.kind, value)
                .map_err(|why| format!("`{name}: {}` takes {why}", member.kind))?;
        }
    }
    let missing = shader.members.iter().find(|m| {
        !BUILT_INS.iter().any(|(name, _)| *name == m.name) && !given().any(|name| *name == m.name)
    });
    match missing {
        Some(m) => Err(format!(
            "{src} declares the uniform `{0}`: write `{0}=…` beside `src`",
            m.name
        )),
        None => Ok(()),
    }
}

fn holds(kind: &str, value: &serde_json::Value) -> Result<(), String> {
    let float = |v: &serde_json::Value| v.as_f64().is_some_and(|n| (n as f32).is_finite());
    let whole = |min: f64, max: f64| {
        value
            .as_f64()
            .is_some_and(|n| n.fract() == 0. && (min..=max).contains(&n))
    };
    let (holds, expected) = match kind {
        "f32" => (float(value), "a number"),
        "i32" => (
            whole(i32::MIN.into(), i32::MAX.into()),
            "a whole number from -2147483648 to 2147483647",
        ),
        "u32" => (
            whole(0., u32::MAX.into()),
            "a whole number from 0 to 4294967295",
        ),
        vector => {
            let count = usize::from(vector.as_bytes()[3] - b'0');
            let list = value.as_array().filter(|list| list.len() == count);
            return list
                .is_some_and(|list| list.iter().all(float))
                .then_some(())
                .ok_or_else(|| format!("a list of {count} numbers"));
        }
    };
    holds.then_some(()).ok_or_else(|| expected.into())
}

#[cfg(test)]
#[path = "world_shader_tests.rs"]
mod tests;
