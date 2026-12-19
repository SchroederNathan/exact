use super::*;
use crate::seeds::HARNESS;

pub(crate) const PADDING: &str = r#"
    <body onload="checkLayout('.stack')">
    <div id="log"></div>
    <p>Padded item</p>
    <div class="stack" style="display:flex;flex-direction:column" data-expected-height="34">
      <div id="box" data-expected-height="34"></div>
    </div>
    <script>
      document.getElementById('box').offsetHeight;
      document.getElementById('box').style.padding = "17px";
    </script>"#;

#[test]
fn padding_before_load_changes_the_auto_height_of_a_flex_column() {
    let run = fixture(PADDING, "", HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.calls, run.reading.harness_tests), (1, 1));
    assert_eq!(run.reading.expectations, 2);
    let html = run.html.unwrap();
    assert!(html.contains(r#"onload="checkLayout('.stack')""#));
    assert!(html.contains(r#"style.padding = "17px""#));
    let changed = PADDING.replace("17px", "12px");
    assert!(matches!(fixture(&changed, "", HARNESS).outcome, Outcome::Differs(d) if d.got == "24"));
}

#[test]
fn before_load_padding_needs_one_stable_item_and_one_later_check() {
    for page in [
        PADDING.replace("17px", "5%"),
        PADDING.replace("17px", "2px 4px"),
        PADDING.replace("offsetHeight;", "offsetHeight; done();"),
        PADDING.replace("('box').style", "('log').style"),
        PADDING.replace("<p>", r#"<p id="box">"#),
        PADDING.replace("'.stack'", "'.stack',false"),
        PADDING.replace("'.stack'", "'.stack, #log'"),
        PADDING.replace("id=\"box\"", r#"id="box" style="padding-inline:1px""#),
        format!("{PADDING}<div></div>"),
        format!("<style>[style]{{height:4px}}</style>{PADDING}"),
        format!("<style>div:last-child{{height:4px}}</style>{PADDING}"),
    ] {
        refuse(&page, "", "script");
    }
    for page in [
        PADDING.replace("display:flex", "display:block"),
        PADDING.replace("<p>", r#"<p data-expected-height="18">"#),
        PADDING.replace("data-expected-height", "data-offset-y"),
        PADDING.replace(r#"id="log">"#, r#"id="log">content"#),
        format!("<style>.stack::before{{content:'';display:block}}</style>{PADDING}"),
    ] {
        refuse(&page, "", "flex relayout context");
    }
    let important = PADDING.replace(r#"id="box""#, r#"id="box" style="padding:1px!important""#);
    refuse(&important, "", "script priority");
}
