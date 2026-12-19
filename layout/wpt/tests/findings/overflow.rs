use super::{admit, fixture, refuse, Outcome, CHECK};
use crate::seeds::HARNESS;

pub(crate) const SPANNING: &str = r#"<p>Scroll below</p>
    <div id="t" style="width:80px;height:90px;overflow:auto" data-expected-scroll-height="139">
        <div style="display:grid;grid-template-columns:80px;grid-template-rows:33px 45px;row-gap:12px;height:90px">
            <div style="grid-row:span 2"><div style="position:relative;top:100%;height:49px"></div></div>
        </div>
    </div>"#;

#[test]
fn grid_descendants_extend_the_reachable_scroll_height() {
    admit(SPANNING, CHECK);
    admit(&SPANNING.replace("top:100%", "bottom:-100%"), CHECK);
    let implicit = SPANNING
        .replace("grid-template-rows:33px 45px;row-gap:12px;", "")
        .replace("grid-row:span 2", "");
    admit(&implicit, CHECK);
    let clipped = SPANNING
        .replace("display:grid", "display:grid;overflow:hidden")
        .replace("139", "90");
    admit(&clipped, CHECK);
    let moved = SPANNING.replace("top:100%", "top:50%");
    assert!(matches!(fixture(&moved, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-scroll-height" && d.got == "94"));
}

#[test]
fn grid_scroll_height_requires_a_local_physical_scrollport() {
    for page in [
        SPANNING.replace("overflow:auto", "overflow:visible"),
        SPANNING.replace("overflow:auto", "overflow:auto;direction:rtl"),
        SPANNING.replace("height:90px;overflow", "height:auto;overflow"),
        SPANNING.replace("display:grid", "display:block"),
        SPANNING.replace("position:relative", "position:sticky"),
        SPANNING.replace("scroll-height", "scroll-width"),
    ] {
        refuse(
            &page.replace("<p>Scroll below</p>", ""),
            CHECK,
            "scrolling area",
        );
    }
    refuse(
        &SPANNING.replace("id=\"t\"", "id=\"t\" data-offset-y=\"42\""),
        CHECK,
        "font",
    );
}

pub(crate) const COLUMNS: &str = r#"<div id="t" style="display:grid;grid-template-columns:31px 46px 23px;
        column-gap:7px;width:min-content;overflow-y:scroll;padding:0 4px;border:2px solid"
        data-expected-client-width="122">words</div>"#;

#[test]
fn fixed_grid_columns_determine_the_scrollports_intrinsic_width() {
    for width in ["min-content", "max-content"] {
        let page = COLUMNS
            .replace("min-content", width)
            .replace("words", &"i".repeat(220));
        let run = fixture(&page, CHECK, HARNESS);
        assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
        let reading = run.html.unwrap();
        assert!(reading.contains(&"i".repeat(220)));
        assert!(reading.contains("overflow-y:scroll;"));
    }
    let wider = COLUMNS.replace("46px", "50px");
    assert!(matches!(fixture(&wider, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-client-width" && d.got == "126"));
}

#[test]
fn a_text_dependent_track_or_check_still_needs_a_known_font() {
    for page in [
        COLUMNS.replace("46px", "auto"),
        COLUMNS.replace("46px", "1fr"),
        COLUMNS.replace("client-width", "client-height"),
        COLUMNS.replace("client-width", "scroll-width"),
        COLUMNS.replace("words", "<div>words</div>"),
        COLUMNS.replace("width:min-content", "width:min-content;aspect-ratio:2"),
        COLUMNS.replace("display:grid", "display:grid;grid-auto-flow:column"),
        format!("<style>#t::before {{content:'';display:block}}</style>{COLUMNS}"),
    ] {
        refuse(&page, CHECK, "font");
    }
}
