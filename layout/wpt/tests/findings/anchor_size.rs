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

#[test]
fn an_appended_harness_log_must_stay_outside_the_anchor_scope() {
    let ready = "<script>document.fonts.ready.then(()=>checkLayout('#t'))</script>";
    let target = r#"<div id="t" style="position:absolute;width:anchor-size(--a,13px)"
        data-expected-width="13"></div>"#;
    for parent in ["html", "body"] {
        let style = format!(
            "<style>{parent}{{position:relative}} #log{{anchor-name:--a;width:73px}}</style>"
        );
        let exposed = format!("{style}{target}");
        admit(&exposed, CHECK);
        refuse(&exposed, ready, "anchor harness scope");
        let local = format!(r#"{style}<div style="position:relative">{target}</div>"#);
        admit(&local, ready);
    }
}

#[test]
fn the_harness_log_cannot_contribute_to_the_anchor_width() {
    let content = r#"<div style="position:relative;height:40px">
        <div style="anchor-name:--a"><div style="width:24px;height:12px"></div></div>
        <div id="t" style="position:absolute;width:anchor-size(--a)"
            data-expected-width="24"></div>
    </div>"#;
    for host in [
        "body{width:min-content}",
        "html{width:fit-content}",
        "body{float:left}",
        "html{position:relative}body{position:absolute}",
        "body{justify-self:center}",
        "html{justify-items:center}",
        "html{max-width:max-content}",
    ] {
        let page = format!("<style>{host} #log{{width:96px}}</style>");
        admit(&format!("{page}{content}"), CHECK);
        let load = format!(r#"{page}<body onload="checkLayout('#t')">{content}"#);
        refuse(&load, "", "anchor harness geometry");
    }
}

#[test]
fn a_deferred_anchor_check_cannot_measure_the_log_parent() {
    let page = r#"<style>#log { height:32px }</style><body data-expected-height="40">
        <div id="t" style="position:relative;height:40px">
            <div style="anchor-name:--a;width:30px"></div>
            <div style="position:absolute;width:anchor-size(--a)" data-expected-width="30"></div>
        </div>"#;
    admit(page, CHECK);
    let load = page.replace("<body", r#"<body onload="checkLayout('#t')""#);
    refuse(&load, "", "anchor harness geometry");
}

#[test]
fn an_absolute_wrapper_can_pass_the_document_height_to_a_local_anchor() {
    let page = r#"<style>body { margin:0; position:relative } #log { height:32px }</style>
        <body><div style="height:40px"></div>
        <div style="position:absolute;top:0;bottom:0;width:200px">
            <div style="position:relative;height:100%">
                <div style="anchor-name:--a;height:100%"></div>
                <div id="t" style="position:absolute;height:anchor-size(--a)"
                    data-expected-height="40"></div>
            </div>
        </div>"#;
    admit(page, CHECK);
    let load = page.replace("<body>", r#"<body onload="checkLayout('#t')">"#);
    refuse(&load, "", "anchor harness scope");
    let viewport = page.replacen("position:relative", "position:static", 1);
    refuse(&viewport, CHECK, "anchor containing block");
}

#[test]
fn a_boxless_anchor_query_still_has_a_computed_margin() {
    for (parent, child) in [("display:none", ""), ("", "display:none")] {
        let page = format!(
            r#"<div style="position:relative;{parent}">
                <div id="t" style="position:absolute;{child};margin-left:anchor-size(--a,25px)"
                    data-expected-margin-left="0"></div>
            </div>"#
        );
        refuse(&page, CHECK, "anchor size");
    }
}

#[test]
fn a_zoomed_anchor_can_change_a_zero_width_across_boxes() {
    let page = r#"<div style="position:relative;width:60px">
        <div style="width:50px">
            <div style="anchor-name:--a;width:40px"></div>
        </div>
        <div id="t" style="position:absolute;left:20px;right:anchor-size(--a)"
            data-expected-width="0"></div>
    </div>"#;
    admit(page, CHECK);
    for width in ["width:40px", "width:50px"] {
        let zoomed = page.replace(width, &format!("{width};zoom:0.5"));
        refuse(&zoomed, CHECK, "zoom geometry");
    }
}

#[test]
fn appending_the_harness_log_can_change_which_margins_get_trimmed() {
    let content = r#"<div class="t" style="position:relative;height:12px">
        <div style="anchor-name:--a;width:41px;height:1px"></div>
        <div style="position:absolute;width:anchor-size(--a)" data-expected-width="41"></div>
    </div><div class="t" style="margin-top:30px" data-offset-y="12"></div>"#;
    for host in ["html", "body"] {
        for trim in ["block-end", "block"] {
            let page = format!("<style>body{{margin:0}}{host}{{margin-trim:{trim}}}</style>");
            admit(
                &format!("{page}<body>{content}"),
                "<script>checkLayout('.t')</script>",
            );
            let load = format!(r#"{page}<body onload="checkLayout('.t')">{content}"#);
            refuse(&load, "", "anchor harness geometry");
        }
        let start = format!(
            r#"<style>body{{margin:0}}{host}{{margin-trim:block-start}}</style><body onload="checkLayout('.t')">{content}"#
        );
        admit(
            &start.replace(r#"data-offset-y="12""#, r#"data-offset-y="42""#),
            "",
        );
    }
}

#[test]
fn the_implicit_anchor_axis_follows_the_mapped_longhand() {
    let page = r#"<div id="t" style="position:relative">
        <div style="anchor-name:--a;width:41px;height:23px"></div>
        <div style="position:absolute;writing-mode:vertical-rl;inline-size:anchor-size(--a)"
            data-expected-height="23"></div>
        <div style="position:absolute;writing-mode:vertical-rl;inline-size:anchor-size(--a inline)"
            data-expected-height="41"></div>
    </div>"#;
    admit(page, CHECK);
}
