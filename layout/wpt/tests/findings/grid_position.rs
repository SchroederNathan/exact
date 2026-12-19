use super::{admit, fixture, refuse, Outcome, CHECK};
use crate::seeds::HARNESS;

pub(crate) const AREA: &str = r#"<div style="display:inline-grid;position:relative;
        grid-template:26px 42px / 60px 32px;column-gap:8px">
    <div style="grid-area:2/2/3/3">
        <div id="t" style="position:absolute;top:0;left:0;grid-area:1/1/1/1;padding:50%"
            data-expected-padding-left="30" data-expected-padding-top="30"
            data-offset-x="0" data-offset-y="0"></div>
    </div>
</div>"#;

#[test]
fn a_positioned_descendants_padding_uses_its_own_grid_area() {
    admit(AREA, CHECK);
    let moved = AREA
        .replace("1/1/1/1", "1/2/2/3")
        .replace("\"30\"", "\"16\"")
        .replace("offset-x=\"0\"", "offset-x=\"68\"");
    admit(&moved, CHECK);
    let named = moved
        .replace(
            "grid-template:26px 42px / 60px 32px",
            "grid-template-rows:26px 42px;grid-template-columns:60px [middle] 32px [end]",
        )
        .replace("1/2/2/3", "1/middle/2/end");
    admit(&named, CHECK);
    let wider = AREA.replace("60px", "68px");
    assert!(matches!(fixture(&wider, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-padding-top" && d.got == "34"));
}

#[test]
fn a_percentage_padding_check_needs_a_positioned_grid_and_whole_pixels() {
    for page in [
        AREA.replace("position:relative;", ""),
        AREA.replace("grid-area:2", "position:relative;grid-area:2"),
        AREA.replace("position:absolute", "position:fixed"),
        AREA.replace("60px", "61px"),
        AREA.replace("position:absolute", "display:none;position:absolute"),
    ] {
        refuse(&page, CHECK, "padding serialization");
    }
    let margin = AREA.replace("padding", "margin");
    refuse(&margin, CHECK, "margin serialization");
}

#[test]
fn a_redundant_final_div_end_tag_must_preserve_the_document() {
    let page = r#"<body onload="checkLayout('#t')"><div id="t" data-expected-height="0"></div>"#;
    admit(&format!("{page}\n</div>\n"), "");
    for suffix in ["</div></div>", "</div><p>text</p>", "</span>"] {
        refuse(&format!("{page}{suffix}"), "", "HTML parse error");
    }
}
