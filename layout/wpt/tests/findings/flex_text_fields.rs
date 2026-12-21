use super::*;
use crate::seeds::HARNESS;

#[test]
fn native_text_fields_use_their_column_count_before_flexing() {
    let row = r#"<div id="t" style="display:flex;align-items:flex-start;width:500px">
        <input size="9" data-expected-width="76" data-expected-height="21">
        <textarea cols="40" data-expected-width="344" data-expected-height="36"></textarea>
        </div>"#;
    admit(row, CHECK);
    let defaults = row
        .replace(r#"size="9""#, r#"size="0""#)
        .replace(r#"cols="40""#, "")
        .replace(r#"width="76""#, r#"width="153""#)
        .replace(r#"width="344""#, r#"width="183""#);
    admit(&defaults, CHECK);
    let shorter = row.replace(r#"cols="40""#, r#"cols="39""#);
    assert!(matches!(fixture(&shorter, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "335"));
}

#[test]
fn the_field_maximum_clamps_the_flexed_size_after_shrinking() {
    for (field, end, uncapped, narrow) in [
        ("input size", "", "179", "57"),
        ("textarea cols", "</textarea>", "189", "69"),
    ] {
        let row = format!(
            r#"<div id="t" style="display:flex;align-items:flex-start;width:300px">
            <{field}="60" style="min-width:0;max-width:100px;box-sizing:border-box"
                data-expected-width="100">{end}
            <div style="min-width:0" data-expected-width="200"><div style="width:300px;height:10px"></div></div>
            </div>"#
        );
        admit(&row, CHECK);
        for (edit, width) in [
            (row.replace("max-width:100px;", ""), uncapped),
            (row.replace(r#"="60""#, r#"="8""#), narrow),
        ] {
            assert!(matches!(fixture(&edit, CHECK, HARNESS).outcome,
                Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == width));
        }
    }
}

#[test]
fn a_flex_field_requires_native_text_metrics_and_local_box_sizes() {
    let row = r#"<div id="t" style="display:flex;width:300px">
        <textarea cols="6" data-expected-width="71"></textarea></div>"#;
    admit(row, CHECK);
    for edit in [
        row.replace("cols=", "rows="),
        row.replace('6', "65536"),
        row.replace('6', "+6"),
        row.replace("></textarea>", ">text</textarea>"),
        row.replace("cols=", r#"style="font-size:10px" cols="#),
        row.replace("cols=", r#"style="border-spacing:2em" cols="#),
        row.replace("display:flex", "display:block"),
        row.replace("display:flex", "display:flex;flex-direction:column"),
        row.replace("display:flex", "display:flex;align-items:baseline"),
        row.replace("data-expected-width", "data-expected-client-width"),
        row.replace("data-expected-width", "data-offset-x"),
    ] {
        assert!(
            matches!(
                fixture(&edit, CHECK, HARNESS).outcome,
                Outcome::Unsupported(_)
            ),
            "{edit}"
        );
    }
}
