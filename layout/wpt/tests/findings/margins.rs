use super::*;
use crate::seeds::HARNESS;

#[test]
fn automatic_block_margins_use_the_parent_content_edges() {
    let page = r#"<div id="t" style="width:91px;direction:rtl;padding:5px;border:2px solid">
        <div style="width:40px;margin:auto" data-expected-margin-left="25.5"
            data-expected-margin-right="25.5" data-expected-margin-top="0"
            data-expected-margin-bottom="0"></div>
        <div style="width:101px;margin:auto" data-expected-margin-left="-10"
            data-expected-margin-right="0"></div>
        <div style="width:40.015625px;margin:auto" data-expected-margin-left="25.5"
            data-expected-margin-right="25.4844"></div></div>"#;
    admit(page, CHECK);
    let resize =
        "<script>document.body.offsetTop; t.style.width = '91px'; checkLayout('#t')</script>";
    admit(&page.replace("width:91px", "width:80px"), resize);
    let wrong = page.replacen("25.5", "25.50", 1);
    assert!(matches!(fixture(&wrong, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-margin-left" && d.got == "25.5"));
}

#[test]
fn an_automatic_margin_includes_the_space_taken_by_a_float() {
    let page = r#"<meta name="viewport" content="initial-scale=1, width=device-width">
        <div id="t" style="display:flow-root;width:91px;padding:5px">
          <div style="float:left;width:20px;height:40px"></div>
          <div style="display:flow-root;width:40px;height:10px;margin:auto"
              data-expected-margin-left="35.5" data-expected-margin-right="15.5"></div>
          <div style="display:flow-root;width:40px;height:10px;margin-right:auto"
              data-expected-margin-left="0" data-expected-margin-right="31"></div>
        </div>"#;
    let run = fixture(page, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!(run.reading.expectations, 4);
    assert!(run
        .html
        .unwrap()
        .contains("initial-scale=1, width=device-width"));
    let moved = page.replace("float:left", "float:right");
    assert!(matches!(fixture(&moved, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-margin-left" && d.got == "15.5"));
    for content in [
        "width=320,initial-scale=1",
        "width=device-width,initial-scale=2",
        "width=device-width,initial-scale=1,maximum-scale=1",
        "width=device-width,width=device-width",
    ] {
        refuse(
            &page.replace("initial-scale=1, width=device-width", content),
            CHECK,
            "attribute meta.name",
        );
    }
}

#[test]
fn automatic_margins_require_the_measured_block_context() {
    let page = r#"<div style="width:90px"><div id="t" style="width:40px;margin:auto"
        data-expected-margin-left="25"></div></div>"#;
    admit(page, CHECK);
    for unsupported in [
        page.replace("width:90px", "width:90px;display:flex"),
        page.replace("width:40px", "width:40px;position:relative;left:2px"),
        page.replace("width:40px", "width:40px;float:left"),
        page.replace("width:40px", "width:40px;display:none"),
        page.replace("margin:auto", "margin:5%"),
        page.replace("margin:auto", "margin:0.25px"),
    ] {
        refuse(&unsupported, CHECK, "margin serialization");
    }
}

#[test]
fn a_margin_that_rounds_to_exponential_notation_is_refused() {
    let page = r#"<div style="position:relative;width:100px">
        <div id="t" style="position:absolute;left:-999999.875px;right:0;width:100px;margin-left:auto"
            data-expected-margin-left="1e+06"></div></div>"#;
    refuse(page, CHECK, "margin serialization");
}

#[test]
fn crossed_insets_keep_the_containing_blocks_start_edge() {
    let page = r#"<div style="position:relative;width:100px;height:100px;direction:rtl">
        <div id="t" style="position:absolute;inset:60px;margin:auto;writing-mode:vertical-rl;
            width:40.015625px;height:40.015625px"
            data-expected-margin-top="-20.0156" data-expected-margin-bottom="-20"
            data-expected-margin-left="-40.0156" data-expected-margin-right="0"></div></div>"#;
    admit(page, CHECK);
    let one_inset = page
        .replace("inset:60px", "inset:auto auto 60px 60px")
        .replace("-20.0156", "0")
        .replace("-20", "0")
        .replace("-40.0156", "0");
    admit(&one_inset, CHECK);
}
