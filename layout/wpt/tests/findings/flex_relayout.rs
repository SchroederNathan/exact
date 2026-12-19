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

pub(crate) const REMOVE: &str = r#"
    <style>
      .row { display:flex; width:72px }
      .row > div { margin:3px; min-width:12px; min-height:14px }
      .tall { height:108px; width:40px }
    </style>
    <body onload="checkLayout('.row')">
    <div id="log"></div>
    <div class="row" data-expected-height="20">
      <div data-expected-width="12" data-expected-height="14"></div>
      <div class="tall"></div>
    </div>
    <div class="row" style="flex-direction:column" data-expected-height="20">
      <div style="writing-mode:vertical-lr" data-expected-width="66" data-expected-height="14"></div>
      <div class="tall"></div>
    </div>
    <script>
      document.body.offsetTop;
      var boxes = document.getElementsByClassName('tall');
      for (var i = boxes.length - 1; i >= 0; i--) {
        boxes[i].remove();
      };
    </script>"#;

#[test]
fn removing_tall_siblings_resizes_stretched_items_on_both_axes() {
    let run = fixture(REMOVE, "", HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!((run.reading.calls, run.reading.harness_tests), (1, 2));
    assert_eq!((run.reading.elements, run.reading.expectations), (4, 6));
    let html = run.html.unwrap();
    assert_eq!(html.matches(r#"class="tall""#).count(), 2);
    assert!(html.contains("boxes[i].remove()"));
    let changed = REMOVE.replace("min-height:14px", "min-height:24px");
    assert!(matches!(fixture(&changed, "", HARNESS).outcome, Outcome::Differs(d) if d.got == "30"));
}

#[test]
fn removal_requires_an_unchecked_final_leaf_and_a_reverse_walk() {
    for page in [
        REMOVE.replace("i >= 0", "i > 0"),
        REMOVE.replace("i--", "i++"),
        REMOVE.replace("i--", "i\n--"),
        REMOVE.replace("boxes[i]", "boxes[0]"),
        REMOVE.replace("boxes", "checkLayout"),
        REMOVE.replace("boxes", "i"),
        REMOVE.replace("'tall'", "'not-here'"),
        REMOVE.replace("'tall'", "'tall other'"),
        REMOVE.replace(".remove();", ".remove(); done();"),
        format!("<style>.row > :only-child{{height:80px}}</style>{REMOVE}"),
    ] {
        refuse(&page, "", "script");
    }
    let leaf = r#"<div class="tall"></div>"#;
    for replacement in [
        r#"<div class="tall" data-expected-height="108"></div>"#,
        r#"<div class="tall"><div></div></div>"#,
        r#"<div class="tall"></div><div></div>"#,
        r#"<div class="tall"></div><div class="tall"></div>"#,
        r#"<div><div class="tall"></div></div>"#,
        "",
    ] {
        refuse(
            &REMOVE.replacen(leaf, replacement, 1),
            "",
            "flex relayout context",
        );
    }
}

#[test]
fn the_read_and_check_share_the_action_limit_with_each_removal() {
    let (_, script) = REMOVE.split_once("<script>").unwrap();
    let row = r#"<div class="row" style="display:flex"><div data-expected-height="0"></div><div class="tall"></div></div>"#;
    let page = |n| {
        format!(
            r#"<body onload="checkLayout('.row')">{}<script>{script}"#,
            row.repeat(n)
        )
    };
    let run = fixture(&page(254), "", HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    assert_eq!(run.reading.expectations, 254);
    refuse(&page(255), "", "script");
}
