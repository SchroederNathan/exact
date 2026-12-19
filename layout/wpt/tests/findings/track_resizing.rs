use super::*;
use crate::seeds::HARNESS;

#[test]
fn flexible_rows_follow_changes_in_height_definiteness() {
    let page = r#"<style>
        .grid { display:grid; grid:minmax(4px,1fr) minmax(4px,2fr) / 60px }
        #shrink { height:120px }
        </style>
        <p>Definite height</p>
        <div style="height:20px"><div id="grow" class="grid"><div data-expected-height="36"></div>
            <div data-expected-height="72"></div></div></div>
        <hr style="margin-top:30px">
        <p>Automatic height</p>
        <div style="height:20px"><div id="shrink" class="grid"><div data-expected-height="4"></div>
            <div data-expected-height="8"></div></div></div>"#;
    let script = r#"<script>
        document.body.offsetHeight;
        document.getElementById("grow").style.height = "108px";
        document.getElementById("shrink").style.height = "auto";
        checkLayout(".grid");
    </script>"#;
    let run = fixture(page, script, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!(
        (run.reading.harness_tests, run.reading.expectations),
        (2, 4)
    );
    let reading = run.html.unwrap();
    assert!(reading.contains("margin-top:30px;") && !reading.contains("</hr>"));
    for (from, to, got) in [("108px", "auto", "4"), ("auto", "120px", "40")] {
        let stale = fixture(page, &script.replace(from, to), HARNESS);
        assert!(matches!(stale.outcome, Outcome::Differs(d) if d.got == got));
    }
}

#[test]
fn horizontal_rules_use_logical_margins_and_accept_author_overrides() {
    let page = r#"<div id="t" style="position:relative;width:200px;border:1px solid">
        <hr data-expected-width="200" data-expected-height="2" data-offset-y="8">
        <hr style="font-size:24px;width:100px" data-expected-width="102"
            data-offset-x="49" data-offset-y="22">
        <hr style="writing-mode:vertical-rl;height:30px" data-expected-width="2"
            data-expected-height="32" data-offset-x="8">
        <hr style="border:none" data-expected-height="0"></div>"#;
    admit(page, CHECK);
    let visible = page.replace("border:none", "border:none;overflow:visible");
    let run = fixture(&visible, CHECK, HARNESS);
    assert!(run.html.unwrap().contains("overflow:visible;"));
    refuse(
        &page.replacen("<hr ", "<hr size=4 ", 1),
        CHECK,
        "attribute hr.size",
    );
}

pub(crate) const AUTO_REPEAT: &str = r#"<style>
    .board { display:grid; min-width:28px; position:relative }
    .wide { width:max-content }
    .narrow { width:min-content }
    </style>
    <div>Track widths after an edit</div><div id="log"></div>
    <div class="board wide" id="sheet">
        <div id="bar" style="grid-column:1/-1"></div>
        <div id="cell" style="position:absolute;grid-column:2/3;width:100%;height:4px"></div>
    </div>"#;

pub(crate) const RESIZE: &str = r#"
    function tracks(id, cols) {
        const target = document.getElementById(id);
        target.style.gridTemplateColumns = cols;
    }
    function size(id, width) {
        const bar = document.getElementById(id);
        bar.style.width = width;
    }
    function measure(rows) {
        var count = rows.length;
        for (i = 0; i < count; ++i) {
            var node = document.getElementById(rows[i].key);
            node.setAttribute('data-expected-width', rows[i].width);
            node.setAttribute('data-offset-x', rows[i].left);
        }
        checkLayout('.board', false);
    }
    function update() {
        tracks('sheet', 'repeat(auto-fill, 16px) minmax(min-content, 32px)');
        size('bar', '96px');
        measure([{key:'bar', width:'96', left:'0'}, {key:'cell', width:'16', left:'16'}]);
        size('bar', '12px');
        measure([{key:'bar', width:'12', left:'0'}, {key:'cell', width:'32', left:'16'}]);
        var board = document.getElementById('sheet');
        board.className = board.className.replace('wide', 'narrow');
        measure([{key:'bar', width:'12', left:'0'}, {key:'cell', width:'12', left:'16'}]);
        done();
    }
    window.addEventListener("load", update, false);
"#;

#[test]
fn remeasure_auto_fill_after_an_item_resize_and_a_change_of_intrinsic_width() {
    let script = format!("<script>{RESIZE}</script>");
    let run = fixture(AUTO_REPEAT, &script, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.calls, run.reading.harness_tests), (3, 3));
    assert_eq!((run.reading.elements, run.reading.expectations), (6, 12));
    assert!(run.html.unwrap().contains(RESIZE));
    for (from, to, got) in [
        ("'96px'", "'80px'", "80"),
        ("width:'32'", "width:'16'", "32"),
        ("width:'12', left:'16'", "width:'32', left:'16'", "12"),
    ] {
        let wrong = fixture(AUTO_REPEAT, &script.replace(from, to), HARNESS);
        assert!(matches!(wrong.outcome, Outcome::Differs(d) if d.got == got));
    }
}

#[test]
fn the_width_change_must_preserve_every_other_rule_and_target() {
    let script = format!("<script>{RESIZE}</script>");
    for rule in [
        ".narrow #cell { height:8px }",
        ".wide + div { width:10px }",
        ".wide::before { content:'' }",
        ".narrow { width:fit-content!important }",
        ".narrow { padding:5px }",
        ".board { inline-size:40px }",
        ".board[data-expected-width] { width:100px }",
        "div:last-child { width:100px }",
    ] {
        let page = format!("<style>{rule}</style>{AUTO_REPEAT}<div></div>");
        refuse(&page, &script, "script");
    }
    for page in [
        AUTO_REPEAT.replace("board wide", "board wider wide"),
        AUTO_REPEAT.replace("board wide", "board narrow wide"),
        AUTO_REPEAT.replace("width:min-content", "width:45px"),
        format!(r#"{AUTO_REPEAT}<div id="sheet"></div>"#),
        format!(r#"{AUTO_REPEAT}<div id="bar"></div>"#),
    ] {
        refuse(&page, &script, "script");
    }
    for page in [
        AUTO_REPEAT.replace("position:relative", "position:static"),
        AUTO_REPEAT.replace("position:absolute", "position:fixed"),
        AUTO_REPEAT.replace("<div>Track", "<div data-expected-height='18'>Track"),
        AUTO_REPEAT.replace("id=\"log\">", "id=\"log\">Notice"),
        AUTO_REPEAT.replace(".wide {", "body { width:fit-content } .wide {"),
        AUTO_REPEAT.replace(
            ".wide {",
            ".board::before { content:''; display:block } .wide {",
        ),
    ] {
        refuse(&page, &script, "grid resize context");
    }
}

#[test]
fn indexed_grid_checks_keep_the_loop_bounds_and_bindings() {
    let no_log = AUTO_REPEAT.replace("<div id=\"log\"></div>", "");
    for (from, to) in [
        ("var count", "var rows"),
        ("rows.length", "other.length"),
        ("i = 0", "i = 1"),
        ("i < count", "i <= count"),
        ("++i", "i++"),
        ("rows[i].width", "rows[0].width"),
        ("rows[i].key", "rows[j].key"),
        ("var node", "var i"),
        ("rows[i].left", "rows[i].left + 1"),
        ("key:'bar'", "key:'sheet'"),
        ("width:'32'", "height:'32'"),
        ("width:'32'", "width:'32',width:'33'"),
        ("function tracks", "function i"),
        ("var board", "var size"),
        ("'sheet', 'repeat", "'cell', 'repeat"),
        ("size('bar'", "size('sheet'"),
        ("bar.style.width", "bar.style.gridRow"),
        ("gridTemplateColumns", "gridTemplateAreas"),
        ("'narrow'", "'narrow.other'"),
        ("'.board'", "'.wide'"),
        ("'.board'", "'.board:last-of-type'"),
        ("'.board'", "'.board,#log'"),
        (r#""load""#, r#""error""#),
        ("update, false", "size, false"),
        ("done();", "done(); update();"),
    ] {
        let changed = RESIZE.replace(from, to);
        assert_ne!(changed, RESIZE);
        let run = fixture(&no_log, &format!("<script>{changed}</script>"), HARNESS);
        assert!(
            matches!(&run.outcome, Outcome::Unsupported(r) if r == "script"),
            "{from} to {to}: {:?}",
            run.outcome
        );
    }
    let write = "size('bar', '96px');";
    let copies = |n| {
        format!(
            "<script>{}</script>",
            RESIZE.replace(write, &write.repeat(n))
        )
    };
    // The rest of the handler expands to 18 writes and checks.
    admit(&no_log, &copies(238));
    refuse(&no_log, &copies(239), "script");
}
