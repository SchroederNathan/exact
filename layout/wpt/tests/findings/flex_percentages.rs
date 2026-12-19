use super::*;
use crate::seeds::{fixture_files, HARNESS};

fn checked(doctype: &str, page: &str) -> crate::Run {
    crate::evaluate(
        &format!("{doctype}{HARNESS}{page}{CHECK}"),
        "flex.html",
        &fixture_files(),
        &crate::Font::read(None).unwrap(),
        |_| true,
    )
}

const COLUMN: &str = r#"<style>
    .column {display:flex;flex-direction:column}
    .column > div {flex:none}
    </style>
    <div style="height:180px">
        <div id="t" class="column">
            <div style="height:50%" data-expected-height="0"></div>
            <div style="min-height:50%;height:12px" data-expected-height="12"></div>
            <div style="max-height:50%;height:105px" data-expected-height="105"></div>
            <div style="flex:0 0 25%" data-expected-height="0"></div>
        </div>
    </div>"#;

#[test]
fn an_auto_height_flex_column_stops_the_quirks_percentage_walk() {
    for mode in ["", "<!doctype quirks>"] {
        let run = checked(mode, COLUMN);
        assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
        assert_eq!(run.reading.expectations, 4);
        let reading = run.html.unwrap();
        assert_eq!(
            scraper::Html::parse_document(&reading).quirks_mode,
            scraper::Html::parse_document(COLUMN).quirks_mode
        );
        let definite = COLUMN.replace("display:flex", "display:flex;height:120px");
        assert!(matches!(checked(mode, &definite).outcome, Outcome::Differs(d) if d.got == "60"));
        let resized = definite
            .replacen(r#"height="0""#, r#"height="60""#, 1)
            .replace(r#"height="12""#, r#"height="60""#)
            .replace(r#"height="105""#, r#"height="60""#)
            .replace(r#"height="0""#, r#"height="30""#);
        assert!(matches!(checked(mode, &resized).outcome, Outcome::Matched));
    }
}

pub(crate) const RATIO: &str = r#"<p>Two items</p><div id="t" style="height:240px">
        <div style="display:flex" data-expected-height="40">
            <canvas width="4" height="2" style="width:80px;height:50%" data-expected-height="40"></canvas>
            <div style="width:30px;height:100%" data-expected-height="0"></div>
        </div></div>"#;

#[test]
fn a_replaced_items_ratio_supplies_an_unresolved_cross_size() {
    let run = checked("", RATIO);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    let square = RATIO.replace(r#"width="4""#, r#"width="2""#);
    assert!(matches!(checked("", &square).outcome, Outcome::Differs(d) if d.got == "80"));
}

#[test]
fn quirks_checks_exclude_other_height_bases_and_case_folding() {
    for page in [
        COLUMN.replace("display:flex", "display:block"),
        COLUMN.replace("display:flex", "display:flex;contain:size"),
        COLUMN.replace("flex:none", "flex:none;contain:strict"),
        COLUMN.replace("class=\"column\"", "class=\"Column\""),
        COLUMN.replace(".column", ".Column"),
        COLUMN.replace("height:180px", "height:50%"),
        COLUMN.replace("data-expected-height", "data-offset-y"),
        COLUMN.replace("display:flex", "display:flex;writing-mode:vertical-rl"),
        COLUMN.replace("height:50%", "height:calc(20% + 2px)"),
        COLUMN.replace(
            "class=\"column\"",
            "class=\"column\" data-expected-client-height=\"0\"",
        ),
        format!(r#"<div id="log" style="height:10px"></div>{COLUMN}"#),
        format!(r#"<style>[id] {{height:120px}}</style>{COLUMN}"#),
        format!("<style>.column::before {{content:''}}</style>{COLUMN}"),
        format!("<style>body {{height:120px}}</style>{COLUMN}"),
        format!("<style>body > div:last-child {{height:120px}}</style>{COLUMN}"),
        format!("{COLUMN}</span>"),
    ] {
        let run = checked("", &page);
        assert!(
            matches!(run.outcome, Outcome::Unsupported(_)),
            "{:?} for {page}",
            run.outcome
        );
    }
    assert!(matches!(
        checked("<!doctype other>", COLUMN).outcome,
        Outcome::Unsupported(reason) if reason == "quirks mode"
    ));
}
