use crate::{
    seeds::{fixture_files, HARNESS},
    Font, Outcome, Run,
};

pub(crate) const PERCENTAGE: &str = r#"<p>Picture</p>
    <body onload="checkLayout('img')">
    <div><img id="photo" style="width:120px;height:100%" data-expected-height="60"></div>
    <script>photo.src = "/images/wide.png?" + Math.random(); photo.offsetTop;</script>"#;

fn run(page: &str) -> Run {
    let mut files = fixture_files();
    // Only IHDR supplies dimensions. The browser replay uses complete PNGs.
    let header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0";
    for (name, w, h) in [("wide", 60, 30), ("tall", 30, 60)] {
        let mut bytes = header.to_vec();
        bytes.extend([w, 0, 0, 0, h]);
        files.insert(format!("images/{name}.png"), bytes);
    }
    crate::evaluate(
        &format!("<!doctype html>{HARNESS}{page}"),
        "seed.html",
        &files,
        &Font::read(None).unwrap(),
        |_| true,
    )
}

fn check(page: &str, counts: (usize, usize)) {
    let run = run(page);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.elements, run.reading.expectations), counts);
    assert_eq!((run.reading.harness_tests, run.reading.calls), (1, 1));
    let html = run.html.unwrap();
    let image = html
        .split_once("<img ")
        .unwrap()
        .1
        .split('>')
        .next()
        .unwrap();
    assert!(!image.contains("src="));
    assert!(html.contains(page.split_once("<script>").unwrap().1));
}

#[test]
fn an_indefinite_percentage_height_uses_the_loaded_ratio() {
    check(PERCENTAGE, (1, 1));
    let taller = PERCENTAGE.replace("wide.png", "tall.png");
    assert!(matches!(
        run(&taller).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "240"
    ));
    check(&taller.replace("height=\"60\"", "height=\"240\""), (1, 1));
}

fn unsupported(page: &str) {
    let result = run(page).outcome;
    assert!(
        matches!(result, Outcome::Unsupported(_)),
        "{result:?} for {page}"
    );
}

#[test]
fn the_source_write_and_flush_must_reach_one_unloaded_image() {
    let page = PERCENTAGE;
    for invalid in [
        page.replace("photo", "location"),
        page.replace("photo", "print"),
        page.replace("photo", "log"),
        page.replace("photo.src", "other.src"),
        page.replace("photo.offsetTop", "other.offsetTop"),
        page.replace("photo.offsetTop;", ""),
        page.replace(
            "photo.offsetTop;",
            "photo.offsetTop; photo.src='other.png';",
        ),
        page.replace("Math.random()", "choose()"),
        page.replace("wide.png?", "wide.png"),
        page.replace("wide.png", "missing.png"),
        page.replace("/images/", "//images/"),
        page.replace("/images/", "../images/"),
        page.replace("<div>", "<div id='photo'>"),
        page.replace("<img", "<img src=''"),
        page.replace("<img", "<img alt='Loading'"),
        page.replace("<img", "<img width='120'"),
        page.replace("<img", "<img height='30'"),
        page.replace("checkLayout('img')", "checkLayout('img',false)"),
        page.replace(
            "checkLayout('img')",
            "checkLayout('img');checkLayout('img')",
        ),
        page.replace("'img'", "'[src]'"),
        page.replace("'img'", "'p'"),
        format!("<style>img[src] {{ height:20px }}</style>{page}"),
        format!("<style>div:last-child {{ height:20px }}</style>{page}"),
        format!("{page}<div></div>"),
    ] {
        unsupported(&invalid);
    }
}

#[test]
fn image_size_checks_exclude_the_position_and_metrics_of_sibling_text() {
    let explicit = PERCENTAGE.replace("<p>Picture</p>", "");
    check(&explicit, (1, 1));
    check(&explicit.replace("?\" + Math.random()", "\""), (1, 1));
    check(
        &explicit.replace("<div>", "<div style='height:60px'>"),
        (1, 1),
    );
    for page in [
        PERCENTAGE.replace("data-expected-height", "data-offset-y"),
        PERCENTAGE.replace("<p>", "<p data-expected-height='18'>"),
        PERCENTAGE.replace("<div>", "<div>Line"),
        PERCENTAGE.replace("<div>", "<div style='float:left'>"),
        PERCENTAGE.replace("<div>", "<div style='display:none'>"),
        PERCENTAGE.replace("<div>", "<div style='writing-mode:vertical-rl'>"),
        PERCENTAGE.replace("<div>", "<div style='height:max-content'>"),
        PERCENTAGE.replace("height:100%", "height:100%;aspect-ratio:2"),
        PERCENTAGE.replace("<div>", "<div></div></div><div>"),
        format!("<style>div::before {{content:'';display:block}}</style>{PERCENTAGE}"),
    ] {
        unsupported(&page);
    }
}
