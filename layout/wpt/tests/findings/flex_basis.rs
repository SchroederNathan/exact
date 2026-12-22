use super::*;
use crate::seeds::HARNESS;

pub(crate) const CASES: &str = r#"<style>
    .sample { display:inline-flex; vertical-align:top; width:32px; height:32px }
    .tall { flex-direction:column }
    .unit { min-width:0; min-height:0 }
    .wide .fill { height:stretch }
    .tall .fill { width:stretch }
    .wide canvas { display:block; height:100% }
    .tall canvas { display:block; width:100% }
</style><div id="cases"></div><div id="log"></div>"#;

pub(crate) const CLONES: &str = r#"let image = document.createElement("canvas");
image.width = image.height = "8";
let tile = document.createElement("div");
tile.appendChild(image);
tile.dataset.expectedWidth = tile.dataset.expectedHeight = "32";
let box = document.createElement("div");
box.appendChild(tile);
let root = document.getElementById("cases");
for (let axis of ["wide", "tall"]) {
    box.className = "sample " + axis;
    for (let fill of [false, true]) {
        tile.className = "unit" + (fill ? " fill" : "");
        for (let size of ["auto", "content", "min-content", "fit-content", "max-content"]) {
            tile.style.flexBasis = size;
            root.appendChild(box.cloneNode(true));
        }
    }
}
checkLayout(".sample");"#;

fn script(code: &str) -> String {
    format!("<script>{code}</script>")
}

#[test]
fn each_deep_clone_keeps_the_basis_and_classes_it_had_when_appended() {
    let run = fixture(CASES, &script(CLONES), HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.harness_tests, run.reading.calls), (20, 1));
    assert_eq!((run.reading.elements, run.reading.expectations), (20, 40));
    let html = run.html.unwrap();
    assert!(html.contains(CLONES));
    assert!(html.contains(r#"<div id="log""#));
    assert!(!html.contains("<canvas"));
    assert_eq!(html.matches("flex-basis:content!important;").count(), 4);
    assert_eq!(html.matches("flex-direction:column!important;").count(), 10);
    for edge in ["width", "height"] {
        assert_eq!(
            html.matches(&format!("{edge}:stretch!important;")).count(),
            5
        );
    }
    let wrong = CLONES.replace("\"32\"", "\"31\"");
    assert!(matches!(fixture(CASES, &script(&wrong), HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "32"));
}

#[test]
fn the_final_check_requires_an_isolated_wrapper_and_a_complete_deep_clone() {
    for change in [
        CLONES.replace("image.height", "image.width"),
        CLONES.replace("\"8\"", "\"8px\""),
        CLONES.replace("\"8\"", "\"0\""),
        CLONES.replace("tile.dataset.expectedWidth", "box.dataset.expectedWidth"),
        CLONES.replace("tile.appendChild(image)", "image.appendChild(tile)"),
        CLONES.replace("let box", "let image"),
        CLONES.replace("let root", "let document"),
        CLONES.replace("root", "Reflect"),
        CLONES.replace("let fill", "let axis"),
        CLONES.replace("false, true", "false, 'true'"),
        CLONES.replace(" fill\"", " bad class\""),
        CLONES.replace("flexBasis = size", "flexBasis = axis"),
        CLONES.replace("flexBasis", "height"),
        CLONES.replace("\"content\"", "\"inherit\""),
        CLONES.replace("\"content\"", "\"content;display:none\""),
        CLONES.replace("box.cloneNode(true)", "box.cloneNode()"),
        CLONES.replace("box.cloneNode(true)", "tile.cloneNode(true)"),
        CLONES.replace("root.appendChild", "tile.offsetWidth; root.appendChild"),
        CLONES.replace(".sample", ".unit"),
        format!("{CLONES} checkLayout('.sample');"),
    ] {
        refuse(CASES, &script(&change), "script");
    }
    for page in [
        CASES.replace("id=\"cases\"", "id=\"other\""),
        CASES.replace(r#"id="cases"></div>"#, r#"id="cases">text</div>"#),
        CASES.replace("<div id=\"log\"", "<div id=\"cases\""),
        CASES.replace("<div id=\"log\"", "<div class=\"sample\""),
        CASES.replace(".unit {", "#log {"),
        CASES.replace(".unit {", ".unit[style] {"),
        CASES.replace(".unit {", ".unit::before {"),
    ] {
        refuse(&page, &script(CLONES), "script");
    }
    refuse(CASES, &format!("{}<div></div>", script(CLONES)), "script");
}

#[test]
fn bound_the_number_of_clones_before_appending_the_first_one() {
    let copies = |n| {
        script(
            &CLONES
                .replace("\"wide\", \"tall\"", &vec!["'wide'"; n].join(","))
                .replace(
                    "\"auto\", \"content\", \"min-content\", \"fit-content\", \"max-content\"",
                    "'content'",
                ),
        )
    };
    let run = fixture(CASES, &copies(128), HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!(
        (run.reading.harness_tests, run.reading.expectations),
        (256, 512)
    );
    refuse(CASES, &copies(129), "script");
}
