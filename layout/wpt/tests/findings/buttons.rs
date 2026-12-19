use super::*;
use crate::seeds::HARNESS;

#[test]
fn flex_button_gaps_separate_items_and_exclude_the_edges() {
    let column = r#"<button id="t" style="display:flex;flex-direction:column;width:131px;
            row-gap:11px;border:2px solid;padding:4px 7px"
            data-expected-width="131" data-expected-height="63">
        <span style="height:13px" data-expected-width="113"></span>
        <div style="height:27px"></div></button>"#;
    admit(column, CHECK);
    let larger = column.replace("row-gap:11px", "row-gap:18px");
    assert!(matches!(fixture(&larger, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "70"));

    let row = r#"<button id="t" style="display:flex;column-gap:9px;border:3px solid;padding:2px 4px"
        data-expected-width="73" data-expected-height="22">
        <span style="width:16px;height:9px"></span><div style="width:34px;height:12px"></div></button>"#;
    admit(row, CHECK);
    let wider = row.replace("width:34px", "width:40px");
    assert!(matches!(fixture(&wider, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "79"));
}

#[test]
fn an_empty_button_fits_its_padding_and_border() {
    for display in ["flex", "grid"] {
        let button = format!(
            r#"<button id="t" style="display:{display};gap:91px;width:max-width"
                data-expected-width="16" data-expected-height="6"></button>"#
        );
        admit(&button, CHECK);
        let padded = button.replace("gap:91px", "gap:91px;padding:0 13px 0 40px;border:0");
        assert!(matches!(fixture(&padded, CHECK, HARNESS).outcome,
            Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "53"));
    }
    admit(
        r#"<button id="t" style="display:flex;border-right:5px solid;padding-top:4px"
            data-expected-width="19" data-expected-height="9"></button>"#,
        CHECK,
    );
}

#[test]
fn button_geometry_requires_known_edges_and_stable_contents() {
    let grid = r#"<button id="t" style="display:grid;grid-template-columns:18px 51px;column-gap:4px"
        data-expected-width="89" data-expected-height="6"></button>"#;
    admit(grid, CHECK);
    for page in [
        grid.replace("18px 51px", "3em"),
        grid.replace("4px", "1em"),
        grid.replace("display:grid", "display:grid;padding:1em"),
        grid.replace("display:grid", "display:grid;font-size:14px"),
        grid.replace("></button>", ">anonymous</button>"),
        grid.replace("></button>", "><span><div></div></span></button>"),
        grid.replace("data-expected-width", "data-offset-x"),
        grid.replace("button", "textarea"),
        format!("<div>{grid}</div>"),
        format!("<div id=log></div>{grid}"),
        format!("<style>button::before{{display:block;content:''}}</style>{grid}"),
    ] {
        refuse(&page, CHECK, "form control");
    }
    refuse(
        grid,
        "<script>t.style.width = '80px'; checkLayout('#t')</script>",
        "form control",
    );
}
