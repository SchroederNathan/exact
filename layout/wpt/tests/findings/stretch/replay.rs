use super::*;

#[test]
fn box_sizing_rechecks_leave_the_browser_observer_and_harness_callbacks_intact() {
    let page = r#"<script>function measure(){
        checkLayout('[data-expected-width]');
        for(let e of document.querySelectorAll('.x')){e.style.boxSizing='border-box';}
        checkLayout('[data-expected-width]');
    }</script><body onload="measure()">
        <div id="t" class="x" style="width:20px" data-expected-width="20"></div>"#;
    admit(page, "");
    for name in [
        "add_start_callback",
        "add_test_state_callback",
        "add_result_callback",
        "add_completion_callback",
        "start_callback",
        "test_state_callback",
        "result_callback",
        "completion_callback",
        "parent",
        "Reflect",
        "Element",
        "Boolean",
        "innerWidth",
        "innerHeight",
        "wptResult",
    ] {
        refuse(&page.replace("measure", name), "", "script");
        let local = page
            .replace("let e ", &format!("let {name} "))
            .replace("e.style", &format!("{name}.style"));
        admit(&local, "");
    }
}

#[test]
fn box_sizing_rechecks_follow_the_authored_selectors_and_guard() {
    let page = r#"<script>function measure() {
        checkLayout('[data-expected-width]');
        for (let box of document.querySelectorAll('.box')) {
            if (!box.hasAttribute('keep-size')) {
                box.style.boxSizing = 'border-box';
            }
        }
        checkLayout('[data-expected-width]:not([keep-size])');
    }</script><body onload="measure()"><div style="width:30px">
        <div class="box" data-expected-width="30" style="width:stretch;border:2px solid"></div>
        <div class="box" keep-size data-expected-width="30" style="width:26px;border:2px solid"></div>
    </div>"#;
    let run = fixture(page, "", crate::seeds::HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!(
        (
            run.reading.calls,
            run.reading.harness_tests,
            run.reading.expectations
        ),
        (2, 3, 3)
    );
    for name in [
        "event",
        "arguments",
        "window",
        "undefined",
        "test",
        "done",
        "setTimeout",
        "Array",
        "Math",
        "Set",
        "isNaN",
        "Object",
        "String",
        "assert_true",
    ] {
        refuse(
            &page.replace("measure()", &format!("{name}()")),
            "",
            "script",
        );
    }
    let generated = format!("<style>.box::before {{ content:''; display:block }}</style>{page}")
        .replace("[data-expected-width]", ".box");
    admit(&generated, "");
    refuse(
        &generated.replace(".box:not", ".box:not([keep-size]),style:first-child:not"),
        "",
        "script",
    );
    let unguarded = page
        .replace("if (!box.hasAttribute('keep-size')) {", "")
        .replacen('}', "", 1)
        .replace(":not([keep-size])", "")
        .replace(" keep-size ", " ")
        .replace("width:26px", "width:stretch");
    admit(&unguarded, "");
    let renamed = unguarded
        .replace("let box", "let ifBox")
        .replace("box.style", "ifBox.style");
    admit(&renamed, "");
    let local = unguarded
        .replace("let box", "let Array")
        .replace("box.style", "Array.style");
    admit(&local, "");
    for (source, got) in [
        (page.replace("width:stretch", "width:26px"), "26"),
        (page.replace("width:26px", "width:25px"), "29"),
    ] {
        let stale = fixture(&source, "", crate::seeds::HARNESS);
        assert!(
            matches!(&stale.outcome, Outcome::Differs(d)
                if d.attribute == "data-expected-width" && d.got == got),
            "{:?}",
            stale.outcome
        );
    }
    for bad in [
        page.replace("!box.", "!other."),
        page.replace("!box.", "box."),
        page.replace("hasAttribute", "getAttribute"),
        page.replace("keep-size])", "other-flag])"),
        page.replace("querySelectorAll('.box')", "querySelectorAll('.other')"),
        page.replace(".style.boxSizing", ".style.width"),
        page.replace("[data-expected-width]", "[style]"),
        page.replace("box.style", "extra(); box.style"),
        page.replace("class=\"box\" keep-size", "class=\"other\" keep-size"),
    ] {
        refuse(&bad, "", "script");
    }
    refuse(
        r#"<div id="t" keep-size data-expected-width="10" style="width:10px"></div>"#,
        CHECK,
        "attribute div.keep-size",
    );
}

#[test]
fn a_box_sizing_recheck_cannot_switch_targets_when_the_harness_appends_its_log() {
    let page = r#"<script>function measure() {
        checkLayout('.box');
        for (const b of document.querySelectorAll('.box')) {
            b.style.boxSizing = 'border-box';
        }
        checkLayout('.box:last-child,.peer:nth-last-child(3)');
    }</script><body onload="measure()">
        <div class="peer" style="width:35px" data-expected-width="35"></div>
        <div class="box" style="width:26px;border:2px solid" data-expected-width="30"></div>"#;
    refuse(page, "", "script");
    refuse(&page.replace(",.peer:nth-last-child(3)", ""), "", "script");
    refuse(
        &page.replace(".box:last-child,.peer:nth-last-child(3)", ".box,#log"),
        "",
        "script",
    );
}

#[test]
fn box_sizing_rechecks_require_styles_stable_when_the_harness_appends_its_log() {
    let page = r#"<style>.box{width:40px}.box:first-child{width:30px}</style>
        <script>function measure() {
            checkLayout('[data-expected-width]');
            for (let b of document.querySelectorAll('.box')) {
                b.style.boxSizing = 'border-box';
            }
            checkLayout('[data-expected-width]');
        }</script><body onload="measure()"><div class="box" data-expected-width="30"></div>"#;
    admit(page, "");
    for selector in [
        "last-child",
        "last-of-type",
        "only-child",
        "only-of-type",
        "nth-last-child(1)",
        "nth-last-of-type(1)",
    ] {
        refuse(&page.replace("first-child", selector), "", "script");
    }
}

#[test]
fn box_sizing_checks_keep_their_targets_when_the_reading_adds_generated_styles() {
    let page = r#"<script>function measure() {
        checkLayout('[class=box]');
        for (let box of document.querySelectorAll('.box')) {
            box.style.boxSizing = 'border-box';
        }
        checkLayout('[class=box]');
    }</script><body onload="measure()"><div style="width:30px">
        <div class="box" data-expected-width="30" style="width:stretch;border:2px solid"></div>
    </div>"#;
    refuse(page, "", "script");
    admit(&page.replace("[class=box]", "[data-expected-width]"), "");
    let generated = format!("<style>.box::before {{ content:''; display:block }}</style>{page}");
    admit(&generated.replace("[class=box]", ".box"), "");
    admit(
        &generated.replace("[class=box]", "[data-expected-width]"),
        "",
    );
    let reserved = generated
        .replace("[class=box]", ".box")
        .replace(".box", ".exact-before-8")
        .replace(r#"class="box""#, r#"class="exact-before-8""#);
    refuse(&reserved, "", "script");
    refuse(
        &generated.replace("[class=box]", ".box,style:first-child"),
        "",
        "script",
    );
    refuse(&generated, "", "script");
    refuse(&generated.replacen("[class=box]", ".box", 1), "", "script");
}

#[test]
fn a_box_sizing_recheck_cannot_depend_on_a_removed_stylesheet_url() {
    let page = r#"<script>function measure() {
        checkLayout('link[href]+.box');
        for (let box of document.querySelectorAll('.box')) {
            box.style.boxSizing = 'border-box';
        }
        checkLayout('link[href]+.box');
    }</script><body onload="measure()"><link rel="stylesheet" href="fonts/ahem.css">
        <div class="box" style="width:30px" data-expected-width="30"></div>"#;
    admit(&page.replace("link[href]+", ""), "");
    let kept = page.replace("fonts/ahem.css", "/fonts/ahem.css");
    admit(
        &kept.replace("link[href]+.box", "[data-expected-width]"),
        "",
    );
    refuse(&kept, "", "script");
    refuse(page, "", "script");
    refuse(&page.replace("[href]", "[ HREF ]"), "", "script");
}

#[test]
fn empty_controls_with_definite_boxes_keep_their_native_box_sizing() {
    for (tag, end, other) in [
        ("input", "", 30),
        ("textarea", "</textarea>", 30),
        ("button", "</button>", 20),
    ] {
        for (size, x, y) in [
            ("width:stretch;height:20px", 45, other),
            ("height:0;min-height:stretch;width:20px", other, 35),
            (
                "width:55px;max-width:-webkit-fill-available;height:20px",
                45,
                other,
            ),
        ] {
            let page = format!(
                r#"<div id="t" style="display:inline-block;vertical-align:top;width:50px;height:40px">
                <{tag} style="margin:2px 3px 3px 2px;border:3px solid;padding:2px;{size}"
                    data-expected-width="{x}" data-expected-height="{y}">{end}</div>"#
            );
            let run = fixture(&page, CHECK, crate::seeds::HARNESS);
            assert!(
                matches!(run.outcome, Outcome::Matched),
                "{:?} for {page}",
                run.outcome
            );
            assert_eq!(run.reading.expectations, 2);
            let reading = run.html.unwrap();
            let control = reading
                .split_once(&format!("<{tag} "))
                .unwrap()
                .1
                .split('>')
                .next()
                .unwrap();
            assert!(!control.contains("font-") && !control.contains("line-height"));
            assert!(!reading.contains("</input>"));
        }
    }
}

#[test]
fn empty_controls_require_stable_geometry_when_the_harness_writes_its_log() {
    let page = r#"<div style="display:inline-block;vertical-align:top;width:50px;height:40px">
        <input id="t" style="border:2px solid;padding:1px;width:stretch;height:12px"
            data-expected-width="50"></div>"#;
    admit(page, CHECK);
    refuse(&page.replace("<div", "<div id=log"), CHECK, "form control");
    refuse(&format!("<body id=log>{page}"), CHECK, "form control");
    let wider = page.replace(r#"data-expected-width="50""#, r#"data-expected-width="60""#);
    let styled =
        |selector| format!("<style>div:{selector} {{width:60px!important}}</style>{wider}");
    admit(&styled("first-child"), CHECK);
    refuse(&styled("last-of-type"), CHECK, "form control");
}

#[test]
fn control_metrics_and_unverified_defaults_stay_outside_admission() {
    let page = r#"<div id="t" style="display:inline-block;vertical-align:top;width:50px;height:40px">
        <textarea style="margin:0;border:2px solid;padding:1px;width:stretch;height:12px"
            data-expected-width="50"></textarea></div>"#;
    admit(page, CHECK);
    admit(&page.replace("margin:0", "margin:0.0"), CHECK);
    for unsupported in [
        page.replace("></textarea>", ">value</textarea>"),
        page.replace("height:12px", "height:auto"),
        page.replace("width:stretch", "width:2em"),
        page.replace("border:2px solid;", ""),
        page.replace("padding:1px;", ""),
        page.replace("width:50px", "width:auto"),
        page.replace("vertical-align:top", "vertical-align:baseline"),
        page.replace("data-expected-width", "data-expected-client-width"),
        page.replace("data-expected-width", "data-offset-y"),
        page.replace("</div>", "<div></div></div>"),
        format!("<style>div::before{{content:'';display:block}}</style>{page}"),
    ] {
        refuse(&unsupported, CHECK, "form control");
    }
    refuse(
        &page
            .replace("<textarea", "<input type=checkbox")
            .replace("</textarea>", ""),
        CHECK,
        "attribute input.type",
    );
}

#[test]
fn a_box_sizing_recheck_reserves_the_harness_log() {
    let page = r#"<script>function measure() {
        checkLayout('[data-expected-height]');
        for (let b of document.querySelectorAll('.box')) {
            b.style.boxSizing = 'border-box';
        }
        checkLayout('[data-expected-height]');
    }</script><body onload="measure()">
        <div id="t"><div class="box" data-expected-height="40">
            <div style="height:40px"></div>
        </div></div>"#;
    admit(page, "");
    refuse(&page.replace("class=", r#"id="log" class="#), "", "script");
    refuse(&page.replace(r#"id="t""#, r#"id="log""#), "", "script");
}

#[test]
fn a_box_sizing_recheck_cannot_measure_the_height_added_by_the_harness_log() {
    let page = r#"<script>function measure() {
        checkLayout('[data-expected-height]');
        for (let b of document.querySelectorAll('.box')) {
            b.style.boxSizing = 'border-box';
        }
        checkLayout('[data-expected-height]');
    }</script><body onload="measure()" style="position:relative;line-height:40px">
        <div style="height:20px"></div>
        <div id="t" class="box" style="position:absolute;top:0;height:stretch;width:20px"
            data-expected-height="20"></div>"#;
    refuse(page, "", "script");
    let local = page.replace(
        r#"<body onload="measure()""#,
        r#"<body onload="measure()"><div"#,
    ) + "</div>";
    admit(&local, "");
    refuse(
        &format!("<style>body {{ position:relative }}</style>{local}"),
        "",
        "script",
    );
    refuse(
        &local.replace("<body ", r#"<body data-expected-scroll-height="20" "#),
        "",
        "script",
    );
}
