use super::{admit, fixture, refuse, Outcome, AHEM, CHECK, READY};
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

pub(crate) const LINES: &str = r#"<div id="t" style="display:grid;position:relative;
    grid-template-columns:80px;font:20px/1 Ahem;max-height:52px" data-expected-height="52">
    <div data-expected-height="60">X<br>Y<br>Z<div style="position:absolute;
        width:8px;height:9px;bottom:0" data-offset-y="43"></div></div>
</div>"#;

#[test]
fn the_grid_clamps_its_height_after_measuring_lines_before_an_absolute_box() {
    let page = format!("{AHEM}{LINES}");
    admit(&page, READY);
    let shorter = page.replace("Y<br>", "");
    assert!(matches!(fixture(&shorter, READY, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "40"));
    let inset = page.replace("bottom:0", "bottom:7px");
    assert!(matches!(fixture(&inset, READY, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-offset-y" && d.got == "36"));
    refuse(&page, CHECK, "font");
    refuse(
        &page.replace("bottom:0", "bottom:auto"),
        READY,
        "br context",
    );
    refuse(&page.replace("Z<div", "<div"), READY, "br context");
    refuse(&page.replace("Z<div", "Z<br><div"), READY, "br context");
    for changed in ["<br><br>", "<br style='clear:both'>", "<div></div>"] {
        refuse(&page.replacen("<br>", changed, 1), READY, "br context");
    }
}

#[test]
fn a_paragraph_can_move_the_grid_and_its_absolute_descendant_together() {
    let page = format!(r#"{AHEM}<div id="log"></div><p>Label above the grid</p>{LINES}"#);
    admit(&page, READY);
    let padded = page
        .replace(
            "max-height:52px",
            "box-sizing:border-box;padding:10px;max-height:72px",
        )
        .replace("\"52\"", "\"72\"")
        .replace("\"43\"", "\"63\"");
    admit(&padded, READY);
    let taller = page
        .replace("max-height:52px", "min-height:86px;grid-template-rows:60px")
        .replace("\"52\"", "\"86\"")
        .replace("\"43\"", "\"77\"");
    admit(&taller, READY);
    refuse(&page.replace("position:relative;", ""), READY, "font");
    refuse(
        &page.replace("position:absolute", "position:fixed"),
        READY,
        "font",
    );
    refuse(
        &page.replace("id=\"t\"", "id=\"t\" data-offset-y=\"0\""),
        READY,
        "font",
    );
    refuse(
        &page.replace("id=\"log\"", "id=\"log\" style=\"float:left\""),
        READY,
        "font",
    );
    refuse(
        &page.replace("id=\"log\"", "id=\"log\" data-expected-height=\"0\""),
        READY,
        "font",
    );
}
