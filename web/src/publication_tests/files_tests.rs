#[test]
fn computed_image_paths_must_reach_published_files() {
    use std::fs;
    let source = r#"component App:
  state name = "red"
  action swap:
    name = name == "red" ? "blue" : "red"
  view:
    column:
      image(`assets/${name}.png`, alt="Computed")
      image("assets/green.png", alt="Literal")
      button "Swap" press=swap
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let entry = request.app.join("app.contract");
    let assets = request.app.join("assets");
    fs::create_dir(&assets).unwrap();
    for color in ["blue", "green"] {
        fs::write(assets.join(format!("{color}.png")), color).unwrap();
    }
    let missing = crate::build_unmeasured(&request);
    assert_eq!(missing.exit_code, 1, "{:?}", missing.findings);
    assert!(!request.out.exists());
    for findings in [missing.findings, crate::check_source(&entry, source)] {
        assert_eq!(findings.len(), 1, "{findings:?}");
        let d = &findings[0];
        assert_eq!(d.id, "web.input-invalid");
        assert!(d.message.contains("/assets/red.png"), "{d:?}");
        let at = d.range.as_ref().unwrap();
        assert!(at.file.ends_with("app.contract"));
        assert_eq!((at.line, at.column), (7, 7));
        assert!(d.fixes[0].title.contains("literal"), "{d:?}");
    }

    fs::write(assets.join("red.png"), "red").unwrap();
    let fixed = source.replace(
        "`assets/${name}.png`",
        r#"name == "red" ? "assets/red.png" : "assets/blue.png""#,
    );
    fs::write(&entry, fixed).unwrap();
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let paths = fs::read_dir(request.out.join("assets"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    let file = |stem: &str| paths.iter().find(|f| f.starts_with(stem)).unwrap();
    let html = fs::read_to_string(request.out.join("index.html")).unwrap();
    for color in ["red.", "blue."] {
        assert!(html.contains(file(color)));
    }

    fs::rename(assets.join("red.png"), assets.join("unused.png")).unwrap();
    let routed = format!(
        r#"routes nav:
  home "/" render=build
  page "/:area/assets/red.png" render=build pages=["proxy"]
  photo "/:dir/{}" render=request
  redirect "/proxy/:dir/%72ed.png" -> photo
  redirect "/old/../:dir/%72ed.png" -> photo
  redirect "/old/../assets/red.png" -> home
  notfound render=build
component App:
  state name = "r%65d"
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      image(`/assets/${{name}}.png?v=1#top`, alt="Computed")
      image("assets/green.png", alt="Literal")
"#,
        file("green.")
    );
    fs::write(&entry, &routed).unwrap();
    request.out.set_file_name("routed");
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    fs::write(
        request.out.with_extension("json"),
        serde_json::to_vec(&built).unwrap(),
    )
    .unwrap();
    crate::tests::run_js(&format!(
        r#"import {{staticPublication}} from './serve/static-publication.mjs';
const serve = staticPublication({});
if ((await serve('/assets/red.png?v=1')).redirect !== '/?v=1')
    throw Error('Literal redirect lost priority');
const {{redirect}} = await serve('/assets/r%65d.png?v=1');
if (redirect !== '/assets/{}?v=1' || (await serve(redirect)).found.body.toString() !== 'green')
    throw Error('Image did not reach the published asset');
const path = '/proxy/assets/r%65d.png';
if ((await serve(path)).found.route !== '/proxy/assets/red.png/index.html' ||
    (await serve(path + '?v=1')).redirect !== redirect)
    throw Error('Only the concrete page URL should shadow the redirect');"#,
        serde_json::json!(request.out),
        file("green.")
    ));
    // A computed path may name the published file directly.
    let direct = routed.replace("r%65d", file("green.").strip_suffix(".png").unwrap());
    assert!(crate::check_source(&entry, &direct).is_empty());
    let proxy = routed.replace("r%65d", "../proxy/assets/r%65d");
    assert!(crate::check_source(&entry, &proxy).is_empty());
    let encoded = proxy.replace("?v=1", "?q=%5C");
    assert!(crate::check_source(&entry, &encoded).is_empty());
    fs::write(assets.join("green.html"), "green").unwrap();
    for broken in [
        proxy.replace("?v=1", ""),
        proxy.replace("?v=1", "?q=%00"),
        proxy.replace("?v=1", r"?q=\\"),
        direct
            .replace(".png?v", ".html?v")
            .replace("green.png", "green.html"),
        routed.replace("%72ed", "blue"),
        routed.replace(file("green."), "missing.png"),
        routed.replace("r%65d", "red"),
        routed.replace("r%65d", "r%2Fd"),
    ] {
        let errors = crate::check_source(&entry, &broken);
        assert!(
            errors.iter().any(|d| d.id == "web.input-invalid"
                && d.message.contains("/assets/")
                && d.range.as_ref().is_some_and(|at| at.line == 15)),
            "{errors:?}"
        );
    }

    let aliases = r#"routes nav:
  home "/" render=build
  photo "/:dir/:file" render=request
  redirect "/:prefix/alias/:dir/:file" -> photo
  notfound render=build
component App:
  state name = "red"
  state document = "1.html"
  state table = "routes"
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      image(`assets/../${name}.png`, alt="Outside")
      image(`assets/alias/routes/${document}`, alt="Document")
      image(`assets/../${table}.json`, alt="Table")
"#;
    let findings = crate::check_source(&entry, aliases);
    for path in ["/red.png", "/assets/alias/routes/1.html", "/routes.json"] {
        assert!(
            findings
                .iter()
                .any(|d| d.id == "web.input-invalid" && d.message.contains(path)),
            "{path}: {findings:?}"
        );
    }
}

#[test]
fn computed_poster_publishes_the_initial_file_or_points_to_the_video() {
    use std::fs;
    let source = r#"component App:
  state k = "red"
  action swap:
    k = "blue"
  view:
    column:
      video src="/movie.mp4" poster=`/assets/${k}.png`
      button "Swap" press=swap
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let missing = crate::build_unmeasured(&request);
    assert_eq!(missing.exit_code, 1, "{:?}", missing.findings);
    let d = &missing.findings[0];
    assert!(d.message.contains("/assets/red.png"), "{d:?}");
    assert_eq!(d.range.as_ref().unwrap().line, 7);
    assert!(!request.out.exists());

    fs::create_dir(request.app.join("assets")).unwrap();
    fs::write(request.app.join("assets/red.png"), "red").unwrap();
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let html = fs::read_to_string(request.out.join("index.html")).unwrap();
    let poster = html
        .split_once("poster=\"/")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    assert!(poster.starts_with("assets/red."));
    assert_eq!(fs::read(request.out.join(poster)).unwrap(), b"red");
}

#[test]
fn computed_image_spellings_share_the_published_file() {
    use sha2::Digest;
    let source = r#"component App:
  state k = "red"
  action swap:
    k = "blue"
  view:
    column:
      image `./assets/${k}.png?v=1#top` alt="Relative"
      image `assets/${k}.png?v=1#top` alt="Plain"
      image (k=="red" ? "assets/red.png?v=1#top" : "/assets/red.png?v=1#top") alt="Alias"
      button "Swap" press=swap
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    std::fs::create_dir(request.app.join("assets")).unwrap();
    std::fs::write(request.app.join("assets/red.png"), "red").unwrap();
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    let file = crate::assets::hashed_path(
        "assets/red.png",
        &format!("{:x}", sha2::Sha256::digest(b"red")),
    );
    assert_eq!(
        html.matches(&format!(r#"src="/{file}?v=1#top""#)).count(),
        3
    );
    assert_eq!(std::fs::read(request.out.join(&file)).unwrap(), b"red");

    // Compare with the published URL, including its query and fragment.
    let js = crate::component_factories::component_dom::extract_scripts(&html);
    crate::tests::run_js(&format!(
        r#"function update(complete, naturalWidth, currentSrc, retry) {{
  const writes = [], nodes = [];
  const root = {{querySelector() {{
    const node = {{complete, naturalWidth, currentSrc, getAttribute: () => '/{file}?v=1#top',
      setAttribute: (_, url) => writes.push(url), removeAttribute: () => writes.push('')}};
    nodes.push(node);
    return node;
  }}}};
  const document = {{currentScript:{{parentElement:root, parentNode:root, remove(){{}}}}}};
{js}
  const button = nodes.find(node => node.onclick);
  button.onclick({{stopPropagation(){{}}}});
  if (writes.filter(url => url.endsWith('blue.png?v=1#top')).length !== 2 ||
      writes.includes(url) !== retry || writes.length !== (retry ? 4 : 2))
    throw Error(JSON.stringify({{complete, naturalWidth, currentSrc, writes}}));
  writes.length = 0;
  button.onclick({{stopPropagation(){{}}}});
  if (writes.includes(url)) throw Error('Retried an unchanged spelling');
}}
const url = '/{file}?v=1#top';
update(true, 20, url, false);
update(false, 0, url, false);
update(true, 0, '', false);
update(true, 0, url, true);"#
    ));
}

#[test]
fn changing_a_symbol_beside_a_fixed_image_needs_no_retry_writer() {
    use std::fs;
    let source = r#"component App:
  state on = false
  action swap:
    on = !on
  view:
    column:
      button "Swap" press=swap
      image (on ? "symbol:more" : "symbol:add") alt="Action"
      image "assets/red.png" alt="Red"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    fs::create_dir(request.app.join("assets")).unwrap();
    fs::write(request.app.join("assets/red.png"), "red").unwrap();
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let html = fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(!html.contains("naturalWidth"));
}

#[test]
fn dot_relative_fonts_share_the_published_file() {
    let app = "component App:\n  view:\n    text \"Hello\"\n";
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(contract::compile(app).unwrap());
    builder.font_family(
        "Book",
        &[exact_plan::builder::Face {
            source: "assets/Book.ttf",
            weight: [400, 400],
            stretch: [1000, 1000],
            italic: false,
            optical: [0, 0],
        }],
    );
    let relative = builder.str("./assets/Book.ttf");
    let mut compiled = builder.finish().unwrap();
    compiled.faces[0].source = relative;
    let plan = crate::plan::Plan::new(&compiled);
    let app = tempfile::tempdir().unwrap();
    std::fs::create_dir(app.path().join("assets")).unwrap();
    let font = include_bytes!("../../../layout/corpus/data/flow-square.ttf");
    std::fs::write(app.path().join("assets/Book.ttf"), font).unwrap();
    let site = crate::assets::collect(
        &plan,
        &app.path().canonicalize().unwrap(),
        None,
        &serde_json::Value::Null,
        None,
        true,
        &mut crate::assets::Faces::new(false, Default::default()),
        &mut std::path::Path::canonicalize,
    )
    .unwrap();
    let published: Vec<_> = site.files.keys().collect();
    let css = crate::projection::styles::font_faces(&plan, &site.fingerprints).unwrap();
    assert_eq!(published.len(), 1);
    assert!(css.contains(published[0]), "{css}");
}

#[test]
fn image_diagnostics_name_the_script_or_font_type() {
    let source = r#"component App:
  state k = "foo"
  view:
    column:
      image "/app.js" alt="Script"
      image "assets/face.woff2" alt="Font"
      image `icons/${k}.js?v=1` alt="Relative"
"#;
    let (_dir, request) = crate::regressions_tests::fixture(source);
    std::fs::create_dir(request.app.join("assets")).unwrap();
    std::fs::write(request.app.join("assets/face.woff2"), "font").unwrap();
    let findings = crate::check_source(&request.app.join("app.contract"), source);
    for (line, path, kind) in [
        (5, "/app.js", "text/javascript"),
        (6, "/assets/face.", "font/woff2"),
        (7, "icons/foo.js", "text/javascript"),
    ] {
        assert!(
            findings
                .iter()
                .any(|d| d.range.as_ref().is_some_and(|at| at.line == line)
                    && d.message.contains(&format!("requests {path}"))
                    && d.message.contains(kind)),
            "{findings:?}"
        );
    }
}
