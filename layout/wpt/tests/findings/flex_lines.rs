use super::*;
use crate::seeds::HARNESS;

pub(crate) const COLUMNS: &str = r#"for (let direction of ["column", "column-reverse"]) {
    for (let minimum of ["min-content", "max-content"]) {
        const stack = document.createElement("div");
        stack.className = "stack";
        stack.style.display = "inline-flex";
        stack.style.flexDirection = direction;
        stack.dataset.expectedClientHeight = "46";

        const group = document.createElement("div");
        group.style.display = "flex";
        group.style.flexDirection = "column";
        group.style.flexBasis = "0px";
        group.style.minHeight = minimum;
        group.style.border = "1px solid";
        group.dataset.expectedClientHeight = "44";

        const first = document.createElement("div");
        first.style.flex = "0 0 20px";
        first.style.border = "1px solid";
        first.dataset.expectedHeight = "22";
        const last = first.cloneNode();
        first.textContent = "A";
        last.textContent = "B";
        group.appendChild(first);
        group.appendChild(last);
        stack.appendChild(group);
        document.body.appendChild(stack);
    }
    document.body.appendChild(document.createElement("br"));
}
checkLayout(".stack");"#;

#[test]
fn every_column_created_before_the_check_contributes_its_own_boxes() {
    let run = |code: &str| {
        fixture(
            r#"<div id="log"></div>"#,
            &format!("<script>{code}</script>"),
            HARNESS,
        )
    };
    let result = run(COLUMNS);
    assert!(
        matches!(result.outcome, Outcome::Matched),
        "{:?}",
        result.outcome
    );
    assert_eq!((result.reading.harness_tests, result.reading.calls), (4, 1));
    assert_eq!(
        (result.reading.elements, result.reading.expectations),
        (16, 16)
    );
    let html = result.html.unwrap();
    assert!(html.contains(COLUMNS));
    assert!(!html.contains(r#"<div class="stack""#));
    assert_eq!(
        html.matches("flex-direction:column-reverse!important")
            .count(),
        2
    );
    let wrong = COLUMNS.replace("expectedHeight = \"22\"", "expectedHeight = \"23\"");
    assert!(matches!(run(&wrong).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "22"));
}

#[test]
fn constructed_columns_require_a_complete_template_and_one_final_check() {
    let page = r#"<div id="log"></div>"#;
    let script = |source: &str| format!("<script>{source}</script>");
    for change in [
        COLUMNS.replace("let minimum", "let direction"),
        COLUMNS.replace("let direction", "let document"),
        COLUMNS.replace("= minimum;", "= unknown;"),
        COLUMNS.replace("= direction;", "= direction + '';"),
        COLUMNS.replace("column-reverse", "row"),
        COLUMNS.replace("first.cloneNode()", "first.cloneNode(true)"),
        COLUMNS.replace("last.textContent = \"B\";", ""),
        COLUMNS.replace("first.style.border", "first.style.flexBasis"),
        COLUMNS.replace("first.style.border", "first.style.color"),
        COLUMNS.replace("expectedHeight", "expectedWidth"),
        COLUMNS.replace("1px solid", "1px solid;padding:1px"),
        COLUMNS.replace("appendChild(last)", "appendChild(first)"),
        COLUMNS.replace("stack.appendChild(group)", "group.appendChild(stack)"),
        COLUMNS.replace(
            "stack.appendChild(group)",
            "first.offsetHeight; stack.appendChild(group)",
        ),
        COLUMNS.replace("createElement(\"br\")", "createElement(\"hr\")"),
        COLUMNS.replace(".stack", ".other"),
        format!("{COLUMNS} checkLayout('.stack');"),
    ] {
        refuse(page, &script(&change), "script");
    }
    for other in [
        r#"<div class="stack"></div>"#,
        r#"<div id="log">Text</div>"#,
        "<body>Label",
        "<style>.stack {height:0}</style>",
    ] {
        refuse(other, &script(COLUMNS), "script");
    }
    refuse(page, &format!("{}<div></div>", script(COLUMNS)), "script");
}

#[test]
fn bound_the_product_before_expanding_column_lists() {
    let cases = |rows, count| {
        let code = COLUMNS
            .replace(
                r#""column", "column-reverse""#,
                &vec!["'column'"; rows].join(","),
            )
            .replace(
                r#""min-content", "max-content""#,
                &vec!["'auto'"; count].join(","),
            );
        format!("<script>{code}</script>")
    };
    refuse("", &cases(2, 1), "script");
    let run = fixture("<body>", &cases(8, 32), HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!(run.reading.harness_tests, 256);
    refuse("<body>", &cases(2, 129), "script");

    let five = |rows, count| {
        cases(rows, count)
            .replace("46", "68")
            .replace("44", "66")
            .replace("\"A\"", "\"1\"")
            .replace("\"B\"", "\"2\"")
            .replace(
                "const last",
                r#"const extra = first.cloneNode();
            extra.textContent = "3";
            group.appendChild(extra);
            const last"#,
            )
    };
    // Five rows of 51 columns and one break each make 1,280 elements.
    let full = fixture("<body>", &five(5, 51), HARNESS);
    assert!(
        matches!(full.outcome, Outcome::Matched),
        "{:?}",
        full.outcome
    );
    assert_eq!(full.reading.harness_tests, 255);
    refuse("<body>", &five(2, 128), "script");
}

#[test]
fn a_second_flex_check_can_see_the_harness_log_grow() {
    let column = r#"<div id="t" style="display:inline-flex;flex-direction:column;min-height:567px"
        data-expected-height="567"><div style="display:flex;flex-direction:column"><div>1</div></div></div>"#;
    let existing = format!(r#"<div id="log"></div>{column}"#);
    let twice = "checkLayout('#t', false); checkLayout('#t')";
    admit(&existing, CHECK);
    refuse(&existing, &format!("<script>{twice}</script>"), "font");

    let appended = format!(
        r#"<style>div {{border:10px solid}}</style><body onload="{twice}">
        <div id="t" style="display:flex;flex-direction:column" data-expected-height="58">
          <div>1</div>
        </div>"#
    );
    let scoped = appended.replace("div {", "#t, #t > div {");
    admit(&scoped.replace(twice, "checkLayout('#t')"), "");
    refuse(&scoped, "", "font");
    refuse(&appended, "", "font");
}

#[test]
fn inline_columns_need_room_for_their_widest_item_and_each_border() {
    let check = "<script>checkLayout('.stack')</script>";
    let column = r#"<div class="stack" style="display:inline-flex;flex-direction:column;min-height:310px"
        data-expected-height="310"><div style="display:flex;flex-direction:column"><div>0</div></div></div>"#;
    admit(&column.repeat(98), check);
    refuse(&column.repeat(99), check, "font");
    refuse(&format!("{column} ").repeat(98), check, "font");
    let wide = column.replace(">0<", ">W<");
    refuse(&wide.repeat(60), check, "font");
    let borders = wide
        .replace(
            "flex-direction:column",
            "flex-direction:column;border-inline:128px solid",
        )
        .replace("<div>W", r#"<div style="border-inline:128px solid">W"#);
    admit(&borders, check);
    let wider = borders.replacen("128px", "129px", 1);
    refuse(&wider, check, "font");
    refuse(&wider.replace(">W<", ">W</div><div>0<"), check, "font");
}

#[test]
fn a_shrunken_flex_item_keeps_its_text_baseline_on_the_body_line() {
    let page = |height, basis, placement| {
        format!(
            r#"<div id="t" style="display:inline-flex;flex-direction:column"
            data-expected-height="{height}">
          <div style="display:flex;min-height:{height}px;{placement}">
            <div style="flex:0 0 {basis}px;min-height:0">1</div>
          </div>
        </div>"#
        )
    };
    for (basis, placement) in [
        (0, "flex-direction:column-reverse"),
        (6, "flex-direction:column;place-content:end"),
    ] {
        let limit = 600 - 2 * 8 - (18 - basis);
        admit(&page(limit, basis, placement), CHECK);
        refuse(
            &page(limit + 1, basis, placement),
            CHECK,
            "scrollbar geometry",
        );
    }
}

#[test]
fn adjacent_columns_can_supply_opposite_extents_of_the_same_line() {
    // The second column sets the baseline at 490 px. Increasing the first
    // line's descent from 94 to 95 px takes the row past the available 584.
    let row = r#"<div id="t" style="display:inline-flex;flex-direction:column" data-expected-height="199">
        <div style="display:flex;flex-direction:column"><div style="line-height:199px">1</div></div>
        </div><div style="display:inline-flex;flex-direction:column">
        <div style="display:flex;flex-direction:column;min-height:494px;place-content:end"><div>2</div></div>
        </div>"#;
    admit(row, CHECK);
    refuse(&row.replace("199", "200"), CHECK, "scrollbar geometry");
}

#[test]
fn a_reversed_column_shares_its_top_items_baseline_with_the_next_column() {
    let row = r#"<div id="t" style="display:inline-flex;flex-direction:column" data-expected-height="310">
          <div style="display:flex;flex-direction:column-reverse">
            <div style="flex:0 0 155px">1</div><div style="flex:0 0 155px">2</div>
          </div>
        </div><div style="display:inline-flex;flex-direction:column">
          <div style="display:flex;flex-direction:column;min-height:292px;place-content:end"><div>3</div></div>
        </div>"#;
    admit(row, CHECK);
    refuse(&row.replace("292px", "293px"), CHECK, "scrollbar geometry");
}

#[test]
fn a_break_requires_a_preceding_inline_column_on_the_same_line() {
    let column = r#"<div id="t" style="display:inline-flex;flex-direction:column;min-height:575px"
        data-expected-height="575"><div style="display:flex;flex-direction:column"><div>W</div></div></div>"#;
    admit(&format!("{column}<br>"), CHECK);
    refuse(&format!("<br>{column}"), CHECK, "font");
    refuse(&format!("{column}<br><br>"), CHECK, "font");
    let block = r#"<div id="t" style="display:flex;flex-direction:column;min-height:575px"
        data-expected-height="575"><div>W</div></div>"#;
    admit(block, CHECK);
    refuse(&format!("{block}<br>"), CHECK, "font");
    let stacked = COLUMNS.replace(
        "document.body.appendChild(stack);",
        r#"document.body.appendChild(stack);
           document.body.appendChild(document.createElement("br"));"#,
    );
    refuse("<body>", &format!("<script>{stacked}</script>"), "script");
}

#[test]
fn a_zero_basis_column_keeps_its_intrinsic_minimum_inside_an_inline_column() {
    let page = r#"<div id="log"></div>
        <div id="t" style="display:inline-flex;flex-direction:column-reverse;border:1px solid"
            data-expected-client-height="53">
          <div style="display:flex;flex-direction:column;flex-basis:0px;min-height:min-content;
              border:2px solid" data-expected-client-height="49">
            <div style="flex:0 0 6px;border:1px solid" data-expected-height="20">3</div>
            <div style="flex:1 1 27px;border:1px solid" data-expected-height="29">4</div>
          </div>
        </div><br>"#;
    for minimum in ["auto", "min-content", "max-content"] {
        admit(&page.replace("min-content", minimum), CHECK);
    }
    let zero = page.replace("min-height:min-content", "min-height:0");
    assert!(matches!(fixture(&zero, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-client-height" && d.got == "4"));
    for dependent in [
        page.replace("column-reverse", "row"),
        page.replace("column;", "column;flex-wrap:wrap;"),
        page.replace(">3<", ">3 4<"),
        page.replace("6px;", "6px;aspect-ratio:1;"),
        page.replace("6px;", "6px;font-weight:bold;"),
        page.replace("6px;", "6px;writing-mode:vertical-lr;"),
        page.replace("6px;", "6px;padding-top:10%;"),
        page.replace("client-height", "client-width"),
        page.replace("expected-height", "offset-y"),
    ] {
        refuse(&dependent, CHECK, "font");
    }
}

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

#[test]
fn a_vertical_line_supplies_the_intrinsic_width_of_a_flex_row() {
    for (tag, mode) in [("div", "vertical-lr"), ("span", "vertical-rl")] {
        let page = format!(
            r#"<div id="t" style="display:inline-flex" data-expected-width="22">
              <{tag} style="writing-mode:{mode};line-height:22px"
                   data-expected-width="22">Some text</{tag}>
            </div>"#
        );
        admit(&page, CHECK);
        let wider = page.replace("22px", "36px");
        assert!(matches!(fixture(&wider, CHECK, HARNESS).outcome,
            Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "36"));
        for dependent in [
            page.replace("22px", "22px;height:30px"),
            page.replace("22px", "22px;max-height:30px"),
            page.replace("22px", "22px;aspect-ratio:1"),
            page.replace("22px", "normal"),
            page.replace("inline-flex", "inline-flex;height:30px"),
            page.replace("inline-flex", "inline-flex;flex-direction:column"),
            page.replace("inline-flex", "inline-flex;flex-wrap:wrap"),
            page.replace("Some text", "Some <span>text</span>"),
            page.replace("Some text", &"Word ".repeat(9)),
            page.replace("expected-width", "expected-height"),
            page.replace("expected-width", "offset-x"),
        ] {
            refuse(&dependent, CHECK, "font");
        }
    }
}

#[test]
fn adjacent_rows_keep_each_vertical_items_own_width() {
    let page = r#"<div id="log"></div>
        <div class="row" style="display:inline-flex" data-expected-width="37">
          <div style="writing-mode:vertical-lr;width:37px;height:60px"></div>
        </div>
        <div class="row" style="display:inline-flex" data-expected-width="21">
          <span style="writing-mode:vertical-rl;line-height:21px">Text</span>
        </div>"#;
    let check = "<script>checkLayout('.row')</script>";
    admit(page, check);
    refuse(&page.replace("height:60px", "height:auto"), check, "font");
    refuse(
        &page.replace("</span>", "</span><div></div>"),
        check,
        "font",
    );
}

#[test]
fn ahem_rounds_the_ascent_and_descent_before_aligning_flex_items() {
    let column = format!(
        r#"{AHEM}<div id="t" style="display:flex;position:relative;writing-mode:vertical-lr;
            flex-direction:column;align-items:baseline;height:200px">
          <div style="writing-mode:horizontal-tb;font:16px/1 Ahem" data-offset-y="7">XX<br>X</div>
          <div style="writing-mode:horizontal-tb;font:13px/1 Ahem" data-offset-y="10">X<br>XX</div>
          <div style="font:16px/1 Ahem;width:40px;height:40px" data-offset-y="0"></div>
        </div>"#
    );
    admit(&column, READY);
    admit(&column.replace("13px", "12px"), READY);
    let changed = fixture(&column.replace("13px", "10px"), READY, HARNESS);
    assert!(matches!(changed.outcome,
        Outcome::Differs(d) if d.attribute == "data-offset-y" && d.got == "12"));
}

#[test]
fn ahem_uses_the_face_size_in_hundredths_for_both_baseline_edges() {
    let row = format!(
        r#"{AHEM}<div id="t" style="display:flex;position:relative;align-items:baseline">
          <div style="font:13.126px Ahem" data-offset-y="38">X</div>
          <div style="font:12.505px Ahem" data-expected-height="12">X</div>
          <div style="font:60px/1 Ahem">X</div>
        </div>"#
    );
    admit(&row, READY);
    let higher = fixture(&row.replace("13.126px", "13.13px"), READY, HARNESS);
    assert!(matches!(higher.outcome,
        Outcome::Differs(d) if d.attribute == "data-offset-y" && d.got == "37"));
    let taller = fixture(&row.replace("12.505px", "12.51px"), READY, HARNESS);
    assert!(matches!(taller.outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "13"));
}

#[test]
fn ahem_glyphs_and_font_relative_widths_use_the_same_face_size() {
    let page = format!(
        r#"{AHEM}<div id="t" style="display:flex;flex-direction:column;align-items:start;font:7.009px/1 Ahem">
          <div data-expected-width="700">{}</div>
          <div style="width:100ch" data-expected-width="700"></div>
          <div style="width:100ex" data-expected-width="560"></div>
          <div style="width:100em" data-expected-width="701"></div>
        </div>"#,
        "X".repeat(100)
    );
    admit(&page, READY);
    let wider = fixture(&page.replace("7.009px", "7.01px"), READY, HARNESS);
    assert!(matches!(wider.outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "701"));
}

#[test]
fn ahem_uses_half_an_em_for_ex_when_the_face_size_reaches_zero() {
    let page = format!(
        r#"{AHEM}<div id="t" style="font:0.009px/1 Ahem">
          <div style="width:1000ex" data-expected-width="5">X</div>
          <div style="width:1000ch" data-expected-width="0"></div>
          <div style="width:1000em" data-expected-width="9"></div>
        </div>"#
    );
    admit(&page, READY);
    let larger = page.replace("0.009px", "0.01px");
    assert!(matches!(fixture(&larger, READY, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "8"));
}

#[test]
fn two_distinct_ahem_sizes_must_not_share_a_browser_face_key() {
    for (first, next) in [("16.88", "16.885"), ("16.885", "16.88")] {
        let row = format!(
            r#"{AHEM}<div id="t" style="display:flex" data-expected-width="784">
              <div style="font:{first}px Ahem">X</div>
              <div style="font:{next}px Ahem">X</div>
            </div>"#
        );
        refuse(&row, READY, "font");
        admit(&row.replace(&format!("{next}px"), "16.89px"), READY);
    }
}

#[test]
fn a_font_size_edit_can_reuse_the_face_from_a_previous_layout() {
    let page = format!(
        r#"{AHEM}<div id="box" style="font:16.88px Ahem" data-expected-height="16">X</div>"#
    );
    let edit = r#"<script>document.fonts.ready.then(() => {
        checkLayout('#box', false);
        box.style.fontSize = "16.885px";
        checkLayout('#box', true);
    });</script>"#;
    refuse(&page, edit, "font");
    admit(&page, &edit.replace("16.885px", "16.875px"));
}

#[test]
fn flex_columns_align_orthogonal_text_at_the_first_baseline_on_load() {
    let page = format!(
        r#"{AHEM}<body onload="checkLayout('#t')">
        <div id="t" style="display:flex;position:relative;writing-mode:vertical-rl;
            flex-direction:column;align-items:baseline;height:150px">
          <div style="writing-mode:horizontal-tb;font:30px/1 Ahem" data-offset-y="0">XX<br>X</div>
          <div style="writing-mode:horizontal-tb;font:20px/1 Ahem" data-offset-y="8">X<br>XX</div>
        </div>"#
    );
    let run = fixture(&page, "", HARNESS);
    assert!(
        matches!(run.outcome, Outcome::Matched) && run.check_ahem_at_load,
        "{:?}",
        run.outcome
    );
    let changed = fixture(&page.replace("30px", "40px"), "", HARNESS);
    assert!(
        matches!(changed.outcome, Outcome::Differs(d) if d.attribute == "data-offset-y" && d.got == "16")
    );
    refuse(&page.replace(AHEM, ""), "", "font");
}

#[test]
fn flex_load_checks_require_a_visited_container_and_the_pinned_face() {
    let page = format!(
        r#"{AHEM}<style>.box {{display:flex}}</style>
           <body onload="checkLayout('#t')">
           <div id="t" style="font:20px Ahem" data-expected-height="20">X</div>
           <div class="box"></div>"#
    );
    refuse(&page, "", "font");
    refuse(&page.replace(r#"class="box""#, ""), "", "font");
    let used = page.replace(r#"id="t""#, r#"id="t" class="box""#);
    admit(&used, "");
    admit(&used.replace("display:flex", "display:inline-flex"), "");
    refuse(&used.replace(AHEM, ""), "", "font");
    refuse(&used.replace("<body ", r#"<body id="log" "#), "", "font");
    let last = used.replace(r#"<div class="box"></div>"#, "");
    refuse(&last.replace(".box {", ".box:last-child {"), "", "font");
    let fixed = format!(
        r#"{AHEM}<body onload="checkLayout('#t')">
        <div id="t" style="display:flex;font:16px/1 Ahem">
          <div><span style="position:fixed;top:50%" data-offset-y="300">X</span></div>
          <div style="height:100px"></div>
        </div>"#
    );
    refuse(&fixed, "", "font");
    let outside = format!(
        r#"{AHEM}<body onload="checkLayout('#t')"><div id="t">
          <div style="display:flex;font:16px Ahem">XX</div>
          <div style="font:20px/1 Ahem" data-expected-height="20">X</div>
        </div>"#
    );
    refuse(&outside, "", "font");

    let early = used.replace(r#"<body onload="checkLayout('#t')">"#, "<body>");
    refuse(&early, CHECK, "font");
    refuse(
        &early,
        "<script>t.style.height='20px';checkLayout('#t')</script>",
        "font",
    );
}

#[test]
fn a_flex_box_without_visible_ahem_text_keeps_its_normal_font_policy() {
    for content in [
        "",
        "<div></div>",
        "<div style=\"display:none\">X</div>",
        "<div style=\"display:none\"><span>X</span></div>",
        r#"<canvas width="20" height="20">Fallback</canvas>"#,
        r#"<video style="width:20px;height:20px">Fallback</video>"#,
        r#"<svg width="20" height="20">Fallback</svg>"#,
        r#"<svg width="20" height="20"><desc>Fallback</desc></svg>"#,
    ] {
        let page = format!(
            r#"{AHEM}<body onload="checkLayout('#t')">
            <div id="t" style="display:flex;font:16px Ahem;height:20px" data-expected-height="20">{content}</div>"#
        );
        let run = fixture(&page, "", HARNESS);
        assert!(
            matches!(run.outcome, Outcome::Matched) && !run.check_ahem_at_load,
            "{content} produced {:?}",
            run.outcome
        );
        let outside = page.replace(
            r#"<div id="t" "#,
            r#"<div id="t" style="height:20px" data-expected-height="20"></div><div "#,
        );
        admit(&outside, "");
    }
}

#[test]
fn only_regular_ahem_text_requests_the_flex_load_check() {
    let page = format!(
        r#"{AHEM}<body onload="checkLayout('#t')">
        <div style="display:inline-flex;font:bold 16px/1 Ahem">
          <div id="t" style="contain:strict;width:100px;height:50px" data-expected-width="100">{}</div>
        </div>"#,
        "X".repeat(32)
    );
    let reset = page.replace("contain:strict", "font-weight:400;contain:strict");
    for (source, check) in [
        (&page, false),
        (&reset, true),
        (&reset.replace("bold ", "").replace("400", "700"), false),
    ] {
        let run = fixture(source, "", HARNESS);
        assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
        assert_eq!(run.check_ahem_at_load, check, "{source}");
        let reading = run.html.unwrap();
        let (_, item) = reading.rsplit_once("<div ").unwrap();
        assert!(item.contains("font-family:Ahem;"));
    }
}

#[test]
fn unchecked_flex_text_does_not_require_a_face_for_an_independent_sibling() {
    let page = format!(
        r#"{AHEM}<body onload="checkLayout('#t')">
        <div style="display:inline-flex;font:16px/1 Ahem">
          <div style="contain:strict;width:100px;height:50px">X</div>
        </div><div id="t" style="display:inline-block;contain:size;width:50px;height:50px"
          data-expected-width="50"></div>"#
    );
    let run = fixture(&page, "", HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert!(!run.check_ahem_at_load);
    let both = page
        .replace("'#t'", "'.box'")
        .replace("id=\"t\"", "class=box")
        .replace(">X", " class=box data-expected-width=100>X");
    let run = fixture(&both, "", HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert!(run.check_ahem_at_load);
    assert_eq!(run.reading.expectations, 2);
    refuse(
        &both.replace("data-expected-width", "data-offset-x"),
        "",
        "size containment",
    );
}

pub(crate) const RELATIVE_INLINE: &str = r#"<body onload="checkLayout('#t')">
        <div id="t" style="display:flex;position:relative;flex-wrap:wrap;width:200px;font:16px/1 Ahem">
          <div style="width:50%"><label style="position:relative;top:50%" data-offset-y="50">XXX XXX XXX</label></div>
          <div style="width:50%;height:100px"></div>
        </div>"#;

#[test]
fn loaded_flex_lines_use_the_first_fragment_of_a_relative_inline() {
    let page = format!("{AHEM}{RELATIVE_INLINE}");
    let run = fixture(&page, "", HARNESS);
    assert!(
        matches!(run.outcome, Outcome::Matched) && run.check_ahem_at_load,
        "{:?}",
        run.outcome
    );
    let shorter = page.replace("height:100px", "height:75px");
    for line in [&shorter, &shorter.replace("16px", "12.5px")] {
        let changed = fixture(line, "", HARNESS);
        assert!(matches!(changed.outcome,
            Outcome::Differs(d) if d.attribute == "data-offset-y" && d.got == "38"));
    }
    refuse(
        &page.replace("data-offset-y", "data-expected-height"),
        "",
        "inline CSSOM geometry",
    );
}

#[test]
fn a_relative_inline_needs_the_first_line_to_itself() {
    let page = format!(
        r#"{AHEM}<body onload="checkLayout('#t')">
        <div id="t" style="display:flex;position:relative;width:50px;height:100px;font:10px/1 Ahem">
          <div style="width:50px">AAAAA<label style="position:relative;top:50%;padding-left:2px"
            data-offset-y="50"> XXX</label></div>
        </div>"#
    );
    refuse(&page, "", "inline CSSOM geometry");
    let atom = r#"<span style="display:inline-block;width:55px;height:10px"></span>"#;
    refuse(&page.replace("AAAAA", atom), "", "inline CSSOM geometry");
    admit(&page.replace("AAAAA", " \n "), "");
}

#[test]
fn inline_top_requires_measured_horizontal_text_in_a_flex_item() {
    let page = format!(
        r#"{AHEM}<div id="t" style="display:flex;position:relative;font:16px/1 Ahem">
          <div style="height:80px"><span style="position:relative;top:50%" data-offset-y="40">Text</span></div>
        </div>"#
    );
    admit(&page, READY);
    for invalid in [
        page.replace("Text", ""),
        page.replace("Text", " "),
        page.replace("Text", "<span>X</span>"),
        page.replace("top:50%", "writing-mode:vertical-rl;top:50%"),
        page.replace("height:80px", "writing-mode:vertical-lr;height:80px"),
        page.replace("display:flex", "display:block"),
        page.replace("position:relative;top", "position:static;top"),
        page.replace("data-offset-y", "data-offset-x"),
        page.replace("data-offset-y", "data-total-y"),
        page.replace("data-offset-y", "data-expected-width"),
    ] {
        refuse(&invalid, READY, "inline CSSOM geometry");
    }
    refuse(
        &page,
        "<script>document.fonts.ready.then(()=>{t.style.width='100px';checkLayout('#t')})</script>",
        "inline CSSOM geometry",
    );
}

#[test]
fn flex_offsets_cannot_read_a_newly_styled_harness_log() {
    let body = format!(
        r#"{AHEM}<style>#log {{height:80px}}</style><body>
        <div id="t" style="display:flex;font:16px/1 Ahem;position:relative">
          <div style="height:100px"><span style="position:relative;top:50%" data-offset-y="50">Text</span></div>
        </div>"#
    );
    let calls = "checkLayout('#t > div', false); checkLayout('#t')";
    let load = body.replace("<body>", &format!(r#"<body onload="{calls}">"#));
    refuse(&load, "", "font");
    let ready = format!("<script>document.fonts.ready.then(() => {{{calls}}})</script>");
    refuse(&body, &ready, "inline CSSOM geometry");
    admit(&body, READY);
}

#[test]
fn inline_labels_do_not_add_form_controls_or_script_targets() {
    let page = format!(
        r#"{AHEM}<div id="t" style="display:flex;font:16px/1 Ahem">
          <div style="height:80px" data-expected-height="80"><label>Text</label></div>
        </div>"#
    );
    admit(&page, READY);
    refuse(&page.replace("Text", "<input>"), READY, "label content");
    refuse(
        &page.replace("<label>", r#"<label for="c">"#),
        READY,
        "attribute label.for",
    );
    refuse(
        &page.replace("<label>", r#"<label style="position:fixed">"#),
        READY,
        "inline label",
    );
    refuse(
        &page,
        "<script>document.fonts.ready.then(()=>{t.style.width='100px';checkLayout('#t')})</script>",
        "inline label",
    );
}

#[test]
fn a_block_inside_an_inline_splits_the_line_even_when_generated() {
    let page = format!(
        r#"{AHEM}<style>label::before {{ content:'';display:block;width:20px;height:20px }}</style>
        <body onload="checkLayout('#t')">
          <div id="t" style="display:flex;width:200px;font:16px/1 Ahem" data-expected-height="23">
            <div><label>XXX</label></div>
          </div>"#
    );
    refuse(&page, "", "block in inline");
    refuse(&page.replace("label", "span"), "", "block in inline");
    let plain = page.replace("content:''", "content:none");
    admit(&plain.replace("23", "16"), "");
    let atom = plain.replace(
        "<label>XXX</label>",
        r#"<span><span style="display:inline-block;width:20px;height:20px"></span>XXX</span>"#,
    );
    admit(&atom, "");
    for display in ["block", "flow-root", "flex", "grid"] {
        refuse(
            &atom.replace("inline-block", display),
            "",
            "block in inline",
        );
    }
}

#[test]
fn flex_lines_at_load_require_uniform_white_space_within_each_run() {
    let item = format!(
        r#"{AHEM}<body onload="checkLayout('#t')">
        <div style="display:flex"><div id="t" style="width:500px;font:10px/1 Ahem;
          white-space:pre-wrap;overflow-wrap:anywhere" data-expected-height="20">A&#9;<span
          style="white-space:normal"> </span><span> </span><span style="padding-right:5px"></span>&#10;B</div></div>"#
    );
    refuse(&item, "", "inline white space");
    admit(
        &item.replace("white-space:normal", "white-space:pre-wrap"),
        "",
    );
}

#[test]
fn inline_offsets_and_labels_cannot_change_the_break_policy() {
    let page = format!(
        r#"{AHEM}<div id="t" style="display:flex;font:10px/1 Ahem;position:relative">
        <div style="width:50px">AA BB<span style="position:relative;white-space:nowrap"
        data-offset-y="10"> CCC</span></div></div>"#
    );
    refuse(&page, READY, "inline CSSOM geometry");
    refuse(&page.replace("AA BB", ""), READY, "inline white space");
    let label = page
        .replace("span", "label")
        .replace(r#"data-offset-y="10""#, "")
        .replace(r#"id="t""#, r#"id="t" data-expected-height="20""#);
    refuse(&label, READY, "inline white space");
    admit(&label.replace("label", "span"), READY);
}

pub(crate) const BALANCED: &str = r#"<style>
    #t {position:relative;display:flex;width:100px;gap:10px;flex-wrap:balance}
    #t > div {width:25px;height:10px}
    </style>
    <div id="t" data-expected-height="30">
        <div></div><div></div>
        <div data-offset-y="20" data-offset-x="0"></div><div></div>
    </div>"#;

#[test]
fn balanced_wrapping_keeps_the_fixed_part_of_a_cyclic_gap() {
    for (axis, width, height, x, y) in [("row", 115, 25, 42, 15), ("column", 25, 55, 0, 30)] {
        let page = format!(
            r#"<style>
            #t {{position:relative;display:inline-flex;flex-flow:{axis} balance;gap:calc(5px + 10%)}}
            #t > div {{width:25px;height:10px}}
            </style>
            <div id="t" data-expected-width="{width}" data-expected-height="{height}">
                <div></div><div data-offset-x="{x}"></div>
                <div data-offset-y="{y}"></div><div></div>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn a_capped_column_fits_the_tallest_line_after_wrapping() {
    for (wrap, height, third) in [("wrap", 85, 60), ("balance", 55, 0)] {
        let page = format!(
            r#"<style>
            #t {{position:relative;display:flex;flex-flow:column {wrap};
                max-height:100px;row-gap:calc(5px + 10%)}}
            #t > div {{flex:none;height:25px}}
            </style>
            <div id="t" data-expected-height="{height}">
                <div></div><div></div><div data-offset-y="{third}"></div><div></div>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn a_percentage_limit_can_narrow_a_column_after_the_height_is_assigned() {
    for (limit, width, second) in [("0%", 60, 20), ("0px", 90, 35)] {
        let page = format!(
            r#"<div id="t" style="position:relative;display:flex;width:100px;
                flex-direction:column;align-items:flex-start">
                <div style="display:flex;flex-flow:column balance;height:15px;
                    flex-basis:content;min-height:{limit}"
                    data-expected-width="{width}" data-expected-height="20">
                    <div style="width:20px;height:10px;flex:none"></div>
                    <div style="width:30px;height:20px;flex:none" data-offset-x="{second}"></div>
                    <div style="width:40px;height:10px;flex:none;margin-bottom:-15px"
                        data-offset-y="20"></div>
                </div>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn a_column_keeps_the_fixed_part_of_a_cyclic_minimum() {
    for (height, minimum) in [("auto", 5), ("60px", 17)] {
        let page = format!(
            r#"<div id="t" style="display:flex;flex-direction:column;height:{height}">
                <div style="display:flex;flex-flow:column balance;
                    min-height:calc(5px + 20%);max-height:2px" data-expected-height="{minimum}">
                    <div style="height:0"></div><div style="height:0"></div>
                </div>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn a_negative_margin_can_shorten_a_column_without_breaking_it() {
    for wrap in ["wrap", "wrap-reverse", "balance", "wrap-reverse balance"] {
        let page = format!(
            r#"<style>
            #t {{display:flex;flex-direction:column;align-items:flex-start}}
            #t > div {{position:relative;display:flex;flex-flow:column {wrap}}}
            #t > div > div {{width:40px;height:10px;flex:none}}
            </style>
            <div id="t"><div data-expected-width="40" data-expected-height="10">
                <div></div><div data-offset-x="0" data-offset-y="10"></div>
                <div style="margin-bottom:-20px" data-offset-y="20"></div>
            </div></div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn a_column_item_contributes_its_tallest_line_before_flexing() {
    for (wrap, limit, height, last) in [
        ("balance", "50px", 40, 20),
        ("wrap", "50px", 50, 0),
        ("balance", "50%", 50, 20),
    ] {
        let page = format!(
            r#"<style>
            #t {{display:flex;flex-direction:column;height:100px;position:relative}}
            #t > div {{display:flex;flex-flow:column {wrap};max-height:{limit}}}
            </style>
            <div id="t"><div data-expected-height="{height}">
                <div style="height:10px"></div><div style="height:20px"></div>
                <div style="height:30px"></div><div style="height:20px"></div>
                <div style="height:20px" data-offset-y="{last}"></div>
            </div></div>"#
        );
        admit(&page, CHECK);
    }
    // A single oversized item still contributes its full 70 px. The 60 px
    // parent shrinks both items in proportion to their 70 and 50 px bases.
    let page = r#"<div id="t" style="display:flex;flex-direction:column;height:60px">
        <div style="display:flex;flex-flow:column balance;max-height:50px;min-height:0"
            data-expected-height="35">
            <div style="height:70px"></div><div style="height:10px"></div>
        </div>
        <div style="height:50px;min-height:0" data-expected-height="25"></div>
    </div>"#;
    admit(page, CHECK);
}

#[test]
fn a_column_break_limit_leaves_percentages_indefinite_during_measurement() {
    let page = r#"<div id="t" style="display:flex;flex-direction:column;align-items:start">
        <div style="display:flex;flex-flow:column balance;flex-basis:content;
            height:50px;row-gap:10%" data-expected-width="10" data-expected-height="30">
            <div style="width:10px;height:50%" data-expected-height="0"></div>
            <div style="width:10px;height:20px"></div>
            <div style="width:10px;height:10px"></div>
        </div>
    </div>"#;
    admit(page, CHECK);
}

#[test]
fn an_inline_flex_ratio_resolves_both_the_line_gap_and_item_height() {
    let row = r#"<style>
        #t {display:inline-flex;position:relative;aspect-ratio:2/1;gap:10%;flex-wrap:balance}
        #t > div {width:40px;height:25%;flex:none}
        </style>
        <div id="t" data-expected-width="120" data-expected-height="60">
            <div></div><div></div><div data-offset-y="33" data-expected-height="15"></div>
        </div>"#;
    admit(row, CHECK);
    let cyclic = row.replace("aspect-ratio:2/1;", "");
    assert!(matches!(
        fixture(&cyclic, CHECK, HARNESS).outcome,
        Outcome::Differs(_)
    ));
}

#[test]
fn inline_flex_height_limits_constrain_the_width_before_breaking_lines() {
    for (limit, width, x, y) in [
        ("min-height:80px", 160, 112, 0),
        ("max-height:50px", 100, 0, 28),
        ("height:50px", 100, 0, 28),
    ] {
        let row = format!(
            r#"<style>
            #t {{display:inline-flex;position:relative;aspect-ratio:2/1;gap:10%;
                 flex-wrap:balance;{limit}}}
            #t > div {{width:40px;height:25%;flex:none}}
            </style>
            <div id="t" data-expected-width="{width}">
                <div></div><div></div><div data-offset-x="{x}" data-offset-y="{y}"></div>
            </div>"#
        );
        admit(&row, CHECK);
        admit(&row.replace("balance", "wrap"), CHECK);
    }
}

#[test]
fn balanced_flex_lines_move_the_third_item_before_distributing_space() {
    for rule in [
        "flex-wrap:balance",
        "flex-wrap:wrap balance",
        "flex-wrap:balance wrap",
        "flex-flow:row balance",
        "flex-flow:balance wrap row",
    ] {
        admit(&BALANCED.replace("flex-wrap:balance", rule), CHECK);
    }
    let greedy = BALANCED.replace("balance", "wrap");
    assert!(matches!(
        fixture(&greedy, CHECK, HARNESS).outcome,
        Outcome::Differs(_)
    ));
    let fitted = BALANCED.replace(
        "display:flex;width:100px;gap:10px",
        "display:inline-flex;gap:10px 10%",
    );
    admit(&fitted, CHECK);
    let reversed = BALANCED.replace(r#"data-offset-y="20""#, r#"data-offset-y="0""#);
    for rule in [
        "flex-wrap:wrap-reverse balance",
        "flex-wrap:balance wrap-reverse",
        "flex-flow:row wrap-reverse balance",
    ] {
        admit(&reversed.replace("flex-wrap:balance", rule), CHECK);
    }
}

pub(crate) const BALANCED_ITEMS: &str = r#"<style>
    #t {display:flex;flex-wrap:wrap;flex-wrap:balance;width:100px;gap:10px;margin:100px}
    #t > div {flex-grow:1;height:10px}
    </style>
    <div id="t">
        <div style="width:150px"></div>
        <div style="width:0;max-width:10px;margin:0 -50px" data-expected-width="10"></div>
        <div style="width:0" data-expected-width="120"></div>
        <div style="max-width:50px" data-expected-width="50"></div>
    </div>"#;

#[test]
fn a_flex_item_without_a_width_check_still_counts_as_a_target() {
    let script = "<script>checkLayout('#t > div')</script>";
    let run = |page: &str| fixture(page, script, HARNESS);
    let result = run(BALANCED_ITEMS);
    assert!(
        matches!(result.outcome, Outcome::Matched),
        "{:?}",
        result.outcome
    );
    assert_eq!((result.reading.harness_tests, result.reading.calls), (4, 1));
    assert_eq!(
        (result.reading.elements, result.reading.expectations),
        (3, 3)
    );
    for width in [10, 120, 50] {
        let wrong = BALANCED_ITEMS.replace(
            &format!(r#"data-expected-width="{width}""#),
            &format!(r#"data-expected-width="{}""#, width + 1),
        );
        assert!(matches!(run(&wrong).outcome, Outcome::Differs(d) if d.got == width.to_string()));
    }
    let first = BALANCED_ITEMS.replace(
        r#"style="width:150px""#,
        r#"style="width:150px" data-expected-width="99""#,
    );
    assert!(matches!(run(&first).outcome, Outcome::Differs(d) if d.got == "100"));
    let unknown = first.replace("data-expected-width=\"99\"", "data-expected-wdith=\"100\"");
    refuse(&unknown, script, "expectation data-expected-wdith");
}

#[test]
fn balanced_flex_lines_keep_signed_margins_when_growing() {
    let row = BALANCED_ITEMS
        .replace(
            r#"style="width:150px""#,
            r#"style="width:150px" data-expected-width="100""#,
        )
        .replace(r#"id="t""#, r#"id="t" data-expected-height="30""#);
    admit(&row, CHECK);
    let clamped = row.replace(r#"width="120""#, r#"width="70""#);
    assert!(matches!(fixture(&clamped, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.got == "120"));
}

#[test]
fn unmeasured_flex_items_require_a_complete_static_group() {
    let script = "<script>checkLayout('#t > div')</script>";
    for page in [
        BALANCED_ITEMS.replace("display:flex", "display:block"),
        BALANCED_ITEMS.replace("<style>", r#"<div id="log"></div><style>"#),
        BALANCED_ITEMS.replace("width:150px", "width:150px;position:absolute"),
        BALANCED_ITEMS.replace("width:150px", "width:150px;display:none"),
        BALANCED_ITEMS.replace(r#"<div id="t">"#, r#"<div id="t"><span></span>"#),
        BALANCED_ITEMS.replacen("</div>", "<div></div></div>", 1),
        BALANCED_ITEMS.replace("data-expected-width", "data-offset-x"),
        BALANCED_ITEMS.replace("data-expected-width", "data-expected-client-width"),
        BALANCED_ITEMS.replace("</style>", "#t:last-child {width:30px}</style>"),
    ] {
        refuse(&page, script, "unchecked target");
    }
    refuse(
        BALANCED_ITEMS,
        "<script>checkLayout('#t > div', false);checkLayout('#t')</script>",
        "unchecked target",
    );
    refuse(
        BALANCED_ITEMS,
        "<script>window.onload = () => {checkLayout('#t > div');};</script>",
        "unchecked target",
    );
    refuse(
        BALANCED_ITEMS,
        "<script>document.fonts.ready.then(() => checkLayout('#t > div'))</script>",
        "unchecked target",
    );
    let none = BALANCED_ITEMS.replace("data-expected-width", "data-test-width");
    refuse(&none, script, "no checked expectations");
}

#[test]
fn positioned_flex_rows_need_a_known_height_basis() {
    let row = r#"<style>
        body {margin:0}
        #t {display:flex;flex-wrap:balance;position:absolute;width:100px;top:0;bottom:0}
        #t > div {width:50px}
        </style>
        <div id="t"><div data-expected-height="0"></div><div></div></div>"#;
    refuse(row, CHECK, "flex viewport height");
    refuse(
        &row.replace("top:0;bottom:0", "height:50%"),
        CHECK,
        "flex viewport height",
    );
    let local = row.replace("<style>", "<style>body {position:relative}");
    admit(&local, CHECK);
    refuse(
        &local.replace("position:absolute", "position:fixed"),
        CHECK,
        "flex viewport height",
    );
    let fixed = row
        .replace("top:0;bottom:0", "height:80px")
        .replace("height=\"0\"", "height=\"80\"");
    admit(&fixed, CHECK);
}

#[test]
fn a_positioned_flex_box_needs_the_viewport_along_the_document_block_axis() {
    for mode in ["vertical-rl", "vertical-lr"] {
        let page = |body: &str, style: &str, expected: &str| {
            format!(
                r#"<style>html {{writing-mode:{mode}}} body {{margin:0;{body}}}
                #t {{display:flex;flex-wrap:balance;position:absolute;top:0;{style}}}
                </style><div id="t" {expected}></div>"#
            )
        };
        for style in [
            "right:0;width:50%;height:40px",
            "left:0;width:stretch;height:40px",
            "left:50%;width:40px;height:40px",
            "left:0;right:0;height:40px",
            "writing-mode:horizontal-tb;left:0;max-width:50%;height:40px",
        ] {
            refuse(
                &page("", style, r#"data-expected-width="0""#),
                CHECK,
                "flex viewport width",
            );
        }
        let fixed = "width:20px;height:20px";
        if mode == "vertical-rl" {
            refuse(
                &page("width:100px", fixed, r#"data-offset-x="80""#),
                CHECK,
                "flex viewport width",
            );
        } else {
            admit(&page("width:100px", fixed, r#"data-offset-x="0""#), CHECK);
        }
        let inline = "left:0;width:40px;height:50%";
        let height = r#"data-expected-height="300""#;
        admit(&page("", inline, height), CHECK);
        admit(&page("position:relative", inline, height), READY);
        let block = "left:0;right:0;height:40px";
        let body = "position:relative;height:80px";
        let variable = page(body, block, r#"data-expected-width="0""#);
        admit(&variable, CHECK);
        refuse(&variable, READY, "harness log");
        admit(
            &page(
                "position:relative;width:80px",
                block,
                r#"data-expected-width="80""#,
            ),
            READY,
        );
    }
}

#[test]
fn an_appended_log_can_stretch_a_flex_row_before_the_first_check() {
    let row = r#"<style>
        body {margin:0;position:relative}
        #t {position:absolute;top:0;bottom:0;width:100px;display:flex;flex-wrap:balance}
        #t > div {width:50px}
        </style>
        <div id="t"><div></div><div data-expected-height="0"></div></div>"#;
    let direct = "<script>checkLayout('#t > div')</script>";
    let later = "<script>document.fonts.ready.then(() => checkLayout('#t > div'))</script>";
    admit(row, direct);
    refuse(row, later, "unchecked target");
    let checked = row.replace("<div></div>", r#"<div data-expected-height="0"></div>"#);
    admit(&checked, direct);
    admit(
        &checked,
        "<script>checkLayout('#t > div', false);checkLayout('#t > div')</script>",
    );
    refuse(&checked, later, "harness log");
    refuse(&checked, READY, "harness log");
    refuse(
        &checked,
        "<script>window.onload = () => {t.style.width='100px';checkLayout('#t > div');};</script>",
        "harness log",
    );
    admit(&checked.replace("position:absolute;", ""), later);
    let fixed_body = checked
        .replace("margin:0", "margin:0;height:80px")
        .replace("height=\"0\"", "height=\"80\"");
    admit(&fixed_body, later);
}

#[test]
fn a_positioned_wrapper_can_pass_its_height_to_a_flex_row() {
    let wrapped = r#"<style>
        body {margin:0}
        #box {position:absolute;top:0;bottom:0;width:100px}
        #t {display:flex;flex-wrap:balance;height:100%}
        </style>
        <div id="box"><div id="t" data-expected-height="0"></div></div>"#;
    refuse(wrapped, CHECK, "flex viewport height");
    let local = wrapped.replace("margin:0", "margin:0;position:relative");
    admit(&local, CHECK);
    refuse(&local, READY, "harness log");
    let nested = local.replace("height:100%", "position:absolute;top:0;bottom:0");
    refuse(&nested, READY, "harness log");
    let fixed = local
        .replace("top:0;bottom:0", "height:40px")
        .replace(r#"height="0""#, r#"height="40""#);
    admit(&fixed, READY);
}

#[test]
fn an_intrinsic_bound_can_let_the_log_resize_a_positioned_body() {
    for sizes in [
        "height:0;min-height:min-content",
        "height:0;min-height:fit-content",
        "height:60px;max-height:max-content",
    ] {
        let page = format!(
            r#"<style>body {{position:relative;margin:0;{sizes}}}
            #t {{position:absolute;top:0;bottom:0;display:flex;flex-wrap:balance}}
            </style><div id="t" data-expected-height="0"></div>"#
        );
        admit(&page, CHECK);
        refuse(&page, READY, "harness log");
    }
}

#[test]
fn a_fixed_height_row_can_still_need_the_viewport_for_its_offset() {
    for (placement, offset) in [
        ("top:50%", 0),
        ("bottom:0", -20),
        ("top:0;bottom:0;margin:auto 0", -10),
        ("top:0;bottom:0;align-self:center", -10),
    ] {
        let page = format!(
            r#"<style>body {{margin:0}} #t {{display:flex;flex-wrap:balance;
                position:absolute;height:20px;{placement}}}</style>
                <div id="t" data-offset-y="{offset}"></div>"#
        );
        refuse(&page, CHECK, "flex viewport height");
    }
}

#[test]
fn default_alignment_keeps_an_overflowing_flex_box_at_the_start_edge() {
    for (property, axis) in [("align-self", "y"), ("justify-self", "x")] {
        let page = |alignment: &str, offset: i32| {
            format!(
                r#"<div style="position:relative;width:10px;height:10px">
                <div id="t" style="position:absolute;inset:0;display:flex;flex-wrap:balance;
                    width:20px;height:20px;{property}:{alignment}" data-offset-{axis}="{offset}"></div>
                </div>"#
            )
        };
        for (alignment, inset, wrong) in [("center", 0, -5), ("end", 0, -10), ("start", 4, 4)] {
            let placed =
                |offset| page(alignment, offset).replace("inset:0", &format!("inset:{inset}px"));
            admit(&placed(0), CHECK);
            assert!(matches!(
                fixture(&placed(wrong), CHECK, HARNESS).outcome,
                Outcome::Differs(d) if d.got == "0"
            ));
        }
        admit(&page("unsafe center", -5), CHECK);
        admit(&page("safe end", 0), CHECK);
        admit(&page("center", 10).replace("10px", "40px"), CHECK);
    }
}

#[test]
fn a_positioned_edge_cannot_lose_its_unsafe_preference() {
    for parent in ["block", "flex", "grid"] {
        for (property, edge, axis) in [
            ("justify-self", "left", "x"),
            ("justify-self", "right", "x"),
            ("justify-self", "self-start", "x"),
            ("align-self", "self-end", "y"),
        ] {
            let page = format!(
                r#"<div style="display:{parent};position:relative;width:10px;height:10px">
                <div id="t" style="position:absolute;inset:4px;display:flex;flex-wrap:balance;
                    width:20px;height:20px;{property}:unsafe {edge}" data-offset-{axis}="0"></div>
                </div>"#
            );
            // The containing block limits the default position to zero.
            // An unsafe edge would instead place the box at 4 or −14 px.
            let default = page.replace("unsafe ", "");
            admit(&default, CHECK);
            refuse(&page, CHECK, "positioned alignment");
            if edge == "right" {
                let edit = "<script>document.getElementById('t').style.justifySelf = 'unsafe right'; checkLayout('#t');</script>";
                refuse(&default, edit, "positioned alignment");
            }
        }
    }
}

#[test]
fn positioned_flex_alignment_uses_the_overflow_preference_at_each_check() {
    for (property, setter, axis) in [
        ("justify-self", "justifySelf", "x"),
        ("align-self", "alignSelf", "y"),
        ("place-self", "placeSelf", "x"),
    ] {
        let page = |value: &str| {
            format!(
                r#"<div style="position:relative;width:10px;height:10px">
                <div id="t" style="position:absolute;inset:0;display:flex;flex-wrap:balance;
                    width:20px;height:20px;{property}:{value}" data-offset-{axis}="-5"></div>
                </div>"#
            )
        };
        let edit = |before: &str, value: &str| {
            format!(
                "<script>{before}document.getElementById('t').style.{setter} = '{value}'; checkLayout('#t');</script>"
            )
        };
        let original = page("unsafe center");
        admit(&original.replace("\"-5\"", "\"0\""), &edit("", "center"));
        for before in ["", "checkLayout('#t', false); "] {
            assert!(matches!(
                fixture(&original, &edit(before, "center"), HARNESS).outcome,
                Outcome::Differs(d) if d.got == "0"
            ));
        }
        admit(&page("center"), &edit("", "unsafe center"));
    }
}

#[test]
fn stretching_a_positioned_flex_box_can_move_it_inside_the_padding_edges() {
    for (property, axis, size) in [
        ("justify-self", "x", "width"),
        ("align-self", "y", "height"),
    ] {
        let page = |bounds: &str, offset| {
            format!(
                r#"<div style="position:relative;width:10px;height:10px">
                <div id="t" style="position:absolute;inset:4px;display:flex;flex-wrap:balance;
                    {bounds};{property}:stretch" data-offset-{axis}="{offset}"></div>
                </div>"#
            )
        };
        admit(&page("", 4), CHECK);
        admit(&page(&format!("{size}:2px"), 4), CHECK);
        for (bound, offset) in [(format!("{size}:8px"), 2), (format!("min-{size}:20px"), 0)] {
            admit(&page(&bound, offset), CHECK);
            assert!(matches!(
                fixture(&page(&bound, 4), CHECK, HARNESS).outcome,
                Outcome::Differs(d) if d.got == offset.to_string()
            ));
        }
    }
    let width = r#"<div style="position:relative;width:10px;height:10px">
        <div id="t" style="position:absolute;inset:4px;display:flex;flex-wrap:balance;
            width:8px;justify-self:stretch" data-expected-width="8"></div></div>"#;
    admit(width, CHECK);
    let wrong = width.replace("width=\"8\"", "width=\"9\"");
    assert!(matches!(
        fixture(&wrong, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.got == "8"
    ));
    assert!(matches!(
        fixture(&width.replace("8px", "8.5px"), CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.got == "9"
    ));
    let viewport = r#"<div id="t" style="position:absolute;inset:4px;display:flex;
        flex-wrap:balance;height:8px;align-self:stretch" data-offset-y="4"></div>"#;
    refuse(viewport, CHECK, "flex viewport height");
}

#[test]
fn balanced_flex_lines_require_one_contiguous_wrap_value() {
    for value in [
        "nowrap balance",
        "balance nowrap",
        "balance balance",
        "wrap balance wrap-reverse",
    ] {
        refuse(
            &BALANCED.replace("balance", value),
            CHECK,
            "value flex-wrap",
        );
    }
    for value in [
        "wrap row balance",
        "balance column wrap",
        "row balance column",
        "nowrap balance",
    ] {
        let page = BALANCED.replace("flex-wrap:balance", &format!("flex-flow:{value}"));
        refuse(&page, CHECK, "value flex-flow");
    }
    refuse(
        &BALANCED.replace("balance", "balance;flex-line-count:3"),
        CHECK,
        "property flex-line-count",
    );
}
