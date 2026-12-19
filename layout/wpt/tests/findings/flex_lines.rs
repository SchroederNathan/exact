use super::*;
use crate::seeds::HARNESS;

#[test]
fn a_percentage_minimum_lets_a_column_item_shrink_past_its_line() {
    let page = r#"<div id="log"></div>
        <div id="t" style="display:flex;flex-direction:column;max-height:0;
            overflow:hidden;line-height:13px" data-expected-height="0">
          <div style="min-height:100%" data-expected-height="0">Growing item.</div>
          <div style="flex:none" data-expected-height="13">Fixed</div>
        </div>"#;
    let run = fixture(page, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.elements, run.reading.expectations), (3, 3));
    let reading = run.html.unwrap();
    assert!(reading.contains(">Growing item.</div>") && reading.contains(">Fixed</div>"));
    let auto = page.replace("min-height:100%", "min-height:auto");
    assert!(matches!(fixture(&auto, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "13"));
}

#[test]
fn a_column_distributes_only_the_space_left_after_sizing_its_lines() {
    let page = r#"<div id="t" style="display:flex;flex-direction:column;
            min-height:90px;justify-content:space-between" data-expected-height="90">
          <div data-expected-height="18">First</div>
          <div style="line-height:25px" data-expected-height="25">Last item</div>
        </div>"#;
    admit(page, CHECK);
    let natural = page.replace("90px", "10px");
    assert!(matches!(fixture(&natural, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "43"));
}

#[test]
fn a_stretched_line_must_fit_inside_the_item_borders() {
    let page = r#"<div id="t" style="display:flex;flex-direction:column;width:86px">
        <div style="border:3px solid" data-expected-height="24">WW WW</div></div>"#;
    admit(page, CHECK);
    for dependent in [
        page.replace("86px", "85px"),
        page.replace("3px", "4px"),
        page.replace("column", "row"),
        page.replace("column", "column;flex-wrap:wrap"),
        page.replace("column", "column;align-items:start"),
        page.replace("86px", "max-content"),
        page.replace("86px", "86px;max-width:70px"),
        page.replace("border:", "max-width:40px;border:"),
        page.replace("border:", "margin-left:auto;border:"),
        page.replace("border:", "aspect-ratio:1;border:"),
        page.replace("border:", "font-weight:bold;border:"),
        page.replace("border:", "white-space:pre;border:"),
        page.replace("WW WW", "WW\nWW"),
        page.replace("WW WW", "WW <span>WW</span>"),
        page.replace("data-expected-height", "data-offset-y"),
        page.replace("data-expected-height", "data-expected-scroll-width"),
        format!(r#"<div id="log">Progress</div>{page}"#),
        format!("<style>#t:last-child {{width:10px}}</style>{page}"),
    ] {
        refuse(&dependent, CHECK, "font");
    }
    let edit = "<script>t.style.width = '80px'; checkLayout('#t')</script>";
    refuse(page, edit, "font");
}

#[test]
fn an_indefinite_stretch_minimum_does_not_raise_a_zero_flex_basis() {
    let page = r#"<p>A <code>stretch</code> minimum.</p>
        <div id="t" style="display:flex;flex-direction:column;border:solid;
            min-height:100px;width:200px" data-expected-height="106">
          <div style="min-height:stretch;flex-basis:0;border:solid"
               data-expected-client-height="0">Visible line</div>
        </div>"#;
    let run = fixture(page, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.elements, run.reading.expectations), (2, 2));
    let html = run.html.unwrap();
    assert!(html.contains(">stretch</code> minimum.") && html.contains(">Visible line</div>"));
    let auto = page.replace("min-height:stretch", "min-height:auto");
    assert!(matches!(fixture(&auto, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-client-height" && d.got == "18"));
    for dependent in [
        page.replace("<p>", "<p data-expected-height='18'>"),
        page.replace("<code>", "<code data-expected-client-height='0'>"),
        page.replace("<code>", "<code style='float:left'>"),
        page.replace("<code>", "<code><span>Text</span>"),
        page.replace("client-height", "client-width"),
        page.replace("client-height", "scroll-height"),
        page.replace("200px", "190px"),
    ] {
        refuse(&dependent, CHECK, "font");
    }
}
