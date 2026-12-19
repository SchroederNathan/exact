use super::{admit, fixture, refuse, Outcome, CHECK};
use crate::seeds::HARNESS;

#[test]
fn a_bare_span_cannot_override_an_earlier_grid_placement() {
    let page = r#"<style>
        #t {display:grid;position:relative;grid-template:10px 20px / 30px 40px}
        #item {grid-area:2 / 2;grid-column:span / span 3!important;grid-row:span / AUTO}
        </style>
        <div id="t"><div id="item" style="grid-column-start:SPAN;grid-area:1/1/span/2"
          data-offset-x="30" data-offset-y="10" data-expected-width="40"></div></div>"#;
    admit(page, CHECK);
    let moved = fixture(
        &page.replace("grid-area:2 / 2", "grid-area:2 / 1"),
        CHECK,
        HARNESS,
    );
    assert!(
        matches!(moved.outcome, Outcome::Differs(d) if d.attribute == "data-expected-width" && d.expected == "40" && d.got == "30")
    );
    refuse(
        &page.replace("span / span 3", "span / var(--count)"),
        CHECK,
        "value grid-column",
    );
}

#[test]
fn span_conflicts_leave_named_and_numeric_spans_different_widths() {
    let page = r#"<div id="t" style="display:grid;position:relative;
          grid-template-columns:[a] 30px [a] 40px [a] 50px;grid-auto-rows:10px">
        <div style="grid-column:2 a span / span 3" data-expected-width="30"></div>
        <div style="grid-column:span 2 / span a" data-offset-x="30" data-expected-width="90"></div>
        <div style="grid-column:1 / a 2 span" data-expected-width="70" data-offset-y="10"></div>
        </div>"#;
    admit(page, CHECK);
}
