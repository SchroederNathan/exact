use super::*;
use crate::{build_record::Recording, Build, Measure};
use std::fs;

const APP: &str = "component App:
  state level = 1
  view:
    column:
      canvas surface=meter(level=level, name=\"a\") height=80
";
const MANIFEST: &str =
    r#"{"app":{"id":"dev.exact.meter","name":"Meter"},"surfaces":{"a":"x::Y","meter":"m::Meter"}}"#;

fn compile(
    app: &Path,
    rows: &BTreeMap<String, String>,
    _plan: &exact_plan::Plan,
    _map: &contract::SourceMap,
) -> Module {
    assert_eq!(rows["meter"], "m::Meter");
    // A second call in one build fails.
    let first = fs::create_dir(app.join("compiled")).map_err(|e| e.to_string());
    Module {
        files: first.map(|()| [("surface.wasm".into(), b"compiled".to_vec())].into()),
        sources: vec![app.join("lib.rs")],
    }
}
fn refused(
    _: &Path,
    _: &BTreeMap<String, String>,
    _: &exact_plan::Plan,
    _: &contract::SourceMap,
) -> Module {
    Module {
        files: Err("m PIPELINES[0], bar.wgsl:3: no such type".into()),
        sources: Vec::new(),
    }
}

/// The page and the published files, or the first finding's message.
fn build(manifest: &str, contract: &str, compile: Compile) -> Result<(String, Files), String> {
    build_with(manifest, contract, compile, |options, recording| {
        crate::build_recorded_with_measure(options, Some(recording), Measure::RawOnly)
    })
}
fn build_with(
    manifest: &str,
    contract: &str,
    compile: Compile,
    publish: impl FnOnce(&Build, &Recording<'_>) -> exact_op::Envelope,
) -> Result<(String, Files), String> {
    let temp = tempfile::tempdir().unwrap();
    let (app, out) = (temp.path().join("app"), temp.path().join("out"));
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join("app.json"), manifest).unwrap();
    fs::write(app.join("app.contract"), contract).unwrap();
    fs::write(app.join("lib.rs"), "").unwrap();
    let options = Build {
        app,
        out: out.clone(),
        development: false,
        fragment: None,
    };
    let recording = Recording {
        toolchain: "test",
        previous: None,
        app_source_maps: false,
        surfaces: Some(compile),
    };
    let built = publish(&options, &recording);
    if let Some(finding) = built.findings.into_iter().next() {
        return Err(finding.message);
    }
    let mut files = Files::new();
    for row in built.result["files"].as_array().unwrap() {
        let name = row["file"].as_str().unwrap();
        files.insert(name.into(), fs::read(out.join(name)).unwrap());
    }
    let page = String::from_utf8(files["index.html"].clone()).unwrap();
    Ok((page, files))
}

#[test]
fn a_canvas_says_which_surface_it_is_and_what_it_sends() {
    let (page, files) = build(MANIFEST, APP, compile).unwrap();
    let options =
        r#"{\"args\":[[\"level\",\"number\"],[\"name\",\"string\"]],\"fonts\":[],\"row\":1}"#;
    assert!(page.contains(options), "{page}");
    assert!(page.contains("worldValues:JSON.stringify("), "{page}");
    let module = files.keys().find(|name| name.ends_with("/surface.wasm"));
    let folder = module.unwrap().strip_suffix("surface.wasm").unwrap();
    for file in [
        "embed.mjs",
        "worker.mjs",
        "glyphs.mjs",
        "ring.mjs",
        "shared/replies.mjs",
    ] {
        assert!(files.contains_key(&format!("{folder}{file}")), "{file}");
    }
    assert!(page.contains(&format!("/{folder}embed.mjs")), "{page}");
}

#[test]
fn a_canvas_keeps_every_gesture_unless_its_node_leaves_some_to_the_page() {
    let (page, _) = build(MANIFEST, APP, compile).unwrap();
    assert!(page.contains("touch-action:none") && !page.contains("touch-action:inherit"));
    let leaves = APP.replace("height=80", "height=80 touch-action=\"pan-y\"");
    let (page, _) = build(MANIFEST, &leaves, compile).unwrap();
    assert!(page.contains("touch-action:inherit") && !page.contains("touch-action:none"));
}

#[test]
fn an_app_that_mounts_no_surface_compiles_none_and_keeps_its_page() {
    let plain = "component App:\n  view:\n    text \"Hello\"\n";
    let without = r#"{"app":{"id":"dev.exact.meter","name":"Meter"}}"#;
    let (with, without) = (
        build(MANIFEST, plain, refused).unwrap(),
        build(without, plain, refused).unwrap(),
    );
    assert_eq!(with, without);
}

#[test]
fn a_build_names_what_the_author_can_correct() {
    let read = "component App:\n  resource seen = exactSurface(\"meter\") as shape Seen\n  view:\n    column:\n      canvas surface=meter() height=8\n      canvas surface=meter() height=8\n      text `${seen.n}`\ntype Seen = {\n  n: number,\n}\n";
    for (contract, compile, expected) in [
        (
            APP,
            refused as Compile,
            "m PIPELINES[0], bar.wgsl:3: no such type",
        ),
        (
            &APP.replace("meter(", "metre("),
            compile,
            "surface \"metre\" has no drawer. Name its Rust type under \"surfaces\" in app.json.",
        ),
        (read, compile, "one canvas outside a repeated region"),
    ] {
        let why = build(MANIFEST, contract, compile).unwrap_err();
        assert!(why.contains(expected), "{why}");
    }
}

#[test]
fn a_name_in_surfaces_and_in_worlds_is_refused_where_no_canvas_uses_it() {
    let both = MANIFEST.replace("\"surfaces\"", "\"worlds\":{\"a\":\"game\"},\"surfaces\"");
    let why = build(&both, APP, compile).unwrap_err();
    assert_eq!(why, "\"a\" is in \"surfaces\" and in \"worlds\". Keep one.");
}

#[test]
fn a_module_for_another_page_holds_no_surface() {
    let embed = |options: &Build, recording: &Recording<'_>| {
        crate::build_recorded_embed(options, &Default::default(), Some(recording))
    };
    let why = build_with(MANIFEST, APP, compile, embed).unwrap_err();
    let expected = "surface \"meter\": a surface needs a live standalone document";
    assert!(why.contains(expected), "{why}");
}
