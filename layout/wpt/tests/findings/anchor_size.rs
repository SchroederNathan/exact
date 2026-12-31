use super::*;

#[test]
fn anchor_size_uses_the_last_available_border_box_in_the_containing_block() {
    let page = r#"<div style="position:relative" id="t">
        <div style="anchor-name:--A;width:8px"></div>
        <div style="position:absolute;width:anchor-size(--A width)" data-expected-width="41"></div>
        <div style="anchor-name:--A, --b;width:31px;padding:3px;border:2px solid"></div>
        <div style="anchor-name:--a;width:61px"></div>
        <div style="position:absolute;width:anchor-size(--b width, 17px)" data-expected-width="41"></div>
        <div style="position:absolute;anchor-name:--A;width:53px"></div>
        <div style="position:absolute;width:anchor-size(--A width)" data-expected-width="53"></div>
        <div style="position:relative">
            <div style="position:absolute;width:anchor-size(--A width, 17px)" data-expected-width="17"></div>
        </div>
    </div>"#;
    admit(page, CHECK);
    let wrong = page.replace("width:31px", "width:35px");
    assert!(matches!(
        fixture(&wrong, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "45"
    ));
}

#[test]
fn anchor_size_respects_the_cascade_and_uses_the_fallback_only_when_missing() {
    let source = r#"<style>.box { width: 77px } #outer .box { width: anchor-size(--old) }</style>
        <div id="outer" style="position:relative">
            <div style="width:33px;anchor-name:--A">
                <div id="t" class="box" style="position:absolute;width:anchor-size(--A, 56px)"
                    data-expected-width="43"></div>
            </div>
            <div style="width:43px;anchor-name:--A!important;anchor-name:--old"></div>
            <div style="width:55px;display:none;anchor-name:--A"></div>
        </div>"#;
    admit(source, CHECK);
    let missing = source.replace("anchor-size(--A, 56px)", "anchor-size(--a, 56px)");
    admit(&missing.replace("width=\"43\"", "width=\"56\""), CHECK);
    let invalid = missing.replace("anchor-size(--a, 56px)", "anchor-size(--a)");
    admit(&invalid.replace("width=\"43\"", "width=\"0\""), CHECK);
    let zero = source.replace("width:43px", "width:0");
    admit(&zero.replace("width=\"43\"", "width=\"0\""), CHECK);
}

#[test]
fn anchor_queries_resolve_each_physical_longhand_in_one_layout() {
    let page = r#"<div id="t" style="position:relative;width:120px;height:100px">
        <div style="width:37px;height:29px;anchor-name:--a"></div>
        <div style="position:absolute;writing-mode:vertical-rl;inline-size:anchor-size(--a block);height:anchor-size(--a self-block)!important;width:anchor-size(--a self-inline)"
            data-expected-width="29" data-expected-height="37"></div>
        <div style="position:absolute;width:89px;height:5px;max-width:anchor-size(--a block);min-height:anchor-size(--a inline)"
            data-expected-width="29" data-expected-height="37"></div>
        <div style="position:absolute;left:anchor-size(--a);top:anchor-size(--a);margin-top:anchor-size(--a width);margin-left:anchor-size(--a height)"
            data-offset-x="66" data-offset-y="66" data-expected-margin-top="37" data-expected-margin-left="29"></div>
        <div style="position:absolute;top:anchor-size(--a width" data-offset-y="37"></div>
    </div>"#;
    let result = fixture(page, CHECK, HARNESS);
    assert!(
        matches!(result.outcome, Outcome::Matched),
        "{:?}",
        result.outcome
    );
    assert_eq!(result.reading.expectations, 9);
    let html = result.html.unwrap();
    assert!(html.contains("anchor-name:--a;"));
    assert!(html.contains("top:anchor-size(--a width);"));
    assert!(html.contains("width:anchor-size(--a self-inline);"));
}

#[test]
fn anchor_size_refuses_dependent_and_unmodelled_containing_blocks() {
    let page = r#"<div style="position:relative">
        <div style="anchor-name:--a;width:42px"></div>
        <div id="t" style="position:absolute;width:anchor-size(--a width)" data-expected-width="42"></div>
    </div>"#;
    admit(page, CHECK);
    for (before, after, reason) in [
        (
            "position:relative",
            "position:static",
            "anchor containing block",
        ),
        (
            "position:relative",
            "position:relative;display:flex",
            "anchor block flow",
        ),
        (
            "position:absolute",
            "position:relative",
            "anchor containing block",
        ),
        (
            "position:absolute",
            "position:absolute;anchor-name:--other",
            "anchor dependency",
        ),
        (
            "width=\"42\"></div>",
            "width=\"42\"><div style=\"anchor-name:--child\"></div></div>",
            "anchor dependency",
        ),
        ("anchor-name:--a", "anchor-name:--a,invalid", "anchor name"),
        (
            "anchor-size(--a width)",
            "anchor-size(--a block width)",
            "anchor size",
        ),
        (
            "anchor-size(--a width)",
            "anchor-size(--a width,10%)",
            "anchor size",
        ),
        (
            "anchor-size(--a width)",
            "anchor-size(--a width,4px,5px)",
            "anchor size",
        ),
        (
            "anchor-size(--a width)",
            "anchor-size(--a width))",
            "anchor size",
        ),
        (
            "anchor-size(--a width)",
            "anchor-size(width)",
            "anchor size",
        ),
        (
            "anchor-size(--a width)",
            "anchor-size(--a height) junk",
            "anchor size",
        ),
        (
            "width:anchor-size",
            "padding-left:anchor-size",
            "anchor size",
        ),
    ] {
        assert!(page.contains(before));
        refuse(&page.replace(before, after), CHECK, reason);
    }
    refuse(
        page,
        "<script>checkLayout('#t',false);checkLayout('#t')</script>",
        "anchor context",
    );
    refuse(
        &page.replace("position:relative", "position:relative\" id=\"log"),
        CHECK,
        "anchor context",
    );
}

#[test]
fn a_repeated_anchor_name_cannot_multiply_into_unbounded_lookups() {
    let anchors = r#"<div style="anchor-name:--a;width:42px"></div>"#.repeat(256);
    let target = r#"<div style="position:absolute;width:anchor-size(--a)"></div>"#;
    let page = format!(
        r#"<div id="t" style="position:relative;width:120px" data-expected-width="120">{anchors}{}</div>"#,
        target.repeat(257)
    );
    refuse(&page, CHECK, "anchor lookups");
}

#[test]
fn an_unverified_script_cannot_forward_anchor_checks() {
    let mut files = crate::seeds::fixture_files();
    files.insert(
        "helper.js".into(),
        b"window.checkLayoutForAnchorPos=()=>{};".to_vec(),
    );
    let source = format!(
        r#"<!doctype html>{HARNESS}<script src="helper.js"></script><body onload="checkLayoutForAnchorPos('#t')"><div id="t" data-expected-height="0"></div>"#
    );
    let run = crate::evaluate(
        &source,
        "fixture.html",
        &files,
        &crate::Font::read(None).unwrap(),
        |_| true,
    );
    assert!(matches!(run.outcome, Outcome::Unsupported(reason) if reason=="external script"));
}
