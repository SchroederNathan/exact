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
