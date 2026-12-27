use super::*;

#[test]
fn nested_column_overlap_admits_one_space_write_and_refuses_variants() {
    let page = r#"<style>
      html { line-height:1; font-size:18px }
      .flex { flex:1; min-height:0 }
      .layout-column, .layout-row { display:flex }
      .layout-column { flex-direction:column }
      #relpos { position:relative; top:1px }
    </style>
    <p>XXX and YYY should be on separate lines and not overlap.</p>
    <div class="layout-column" id="container">
      <div class="layout-row"><div class="layout-column">
        <div class="flex" data-expected-height="18">XXX<span id="relpos"></span></div>
        <div>YYY</div>
      </div></div>
    </div>"#;
    let script = r##"<script>
      document.body.offsetHeight;
      document.getElementById("relpos").innerText = " ";
      checkLayout("#container");
    </script>"##;
    admit(page, script);
    refuse(
        page,
        &script.replace("innerText = \" \"", "innerText = \"x\""),
        "script",
    );
    refuse(
        page,
        &script.replace(
            "checkLayout(\"#container\")",
            "document.getElementById(\"relpos\").innerText = \" \"; checkLayout(\"#container\")",
        ),
        "script",
    );
    refuse(
        page,
        &script.replace("getElementById(\"relpos\")", "getElementById(\"missing\")"),
        "script",
    );
    refuse(
        &page.replace("flex-direction:column", "flex-direction:row"),
        script,
        "script",
    );
    refuse(&page.replace("top:1px", "top:2px"), script, "script");
    refuse(
        &page.replace("top:1px", "left:5px;top:1px"),
        script,
        "script",
    );
    refuse(
        &page.replace("top:1px", "top:1px;white-space:pre"),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { white-space:pre; position"),
        script,
        "script",
    );
    refuse(
        &page.replace("top:1px", "top:1px;overflow-wrap:anywhere"),
        script,
        "script",
    );
    refuse(
        &page.replace(".flex { flex:1;", ".flex { word-break:break-all; flex:1;"),
        script,
        "property word-break",
    );
    refuse(
        &page.replace("top:1px", "top:1px;aspect-ratio:1"),
        script,
        "script",
    );
    refuse(
        &page.replace("top:1px", "top:1px;overflow:auto"),
        script,
        "script",
    );
    refuse(
        &page.replace("top:1px", "top:1px;writing-mode:vertical-lr"),
        script,
        "script",
    );
    refuse(&page.replace("flex:1", "flex:1 2 0"), script, "script");
    refuse(&page.replace("flex:1", "flex:1 1 10px"), script, "script");
    refuse(
        &page.replace(
            "</style>",
            "#relpos::before { content:''; display:block } </style>",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "flex-direction:column",
            "flex-direction:column;flex-wrap:wrap",
        ),
        script,
        "script",
    );
    refuse(&page.replace("flex:1", "flex:2"), script, "script");
    refuse(
        &page.replace("min-height:0", "min-height:auto"),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "id=\"relpos\"></span>",
            "id=\"relpos\"><span></span></span>",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { font-size:100px; position"),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { line-height:50px; position"),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "#relpos { position",
            "#relpos { font-family:monospace; position",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { font-weight:700; position"),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { padding:20px; position"),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { margin:0 20px; position"),
        script,
        "script",
    );
    refuse(
        &page.replace("#relpos { position", "#relpos { border:3px solid; position"),
        script,
        "script",
    );
    refuse(
        &page.replace("<p>", "<p data-expected-height=\"18\">"),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "id=\"container\">",
            "id=\"container\" data-offset-y=\"54\">",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "<div>YYY</div>",
            "<div data-expected-height=\"18\">YYY</div>",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace("<div>YYY</div>", "<div style=\"font-size:30px\">YYY</div>"),
        script,
        "script",
    );
    refuse(
        page,
        &script.replace("checkLayout(\"#container\")", "checkLayout(\"#relpos\")"),
        "script",
    );
    refuse(
        page,
        &script.replace(
            "document.body.offsetHeight",
            "document.getElementById(\"missing\").offsetHeight",
        ),
        "script",
    );
    refuse(
        page,
        &script.replace(
            "document.body.offsetHeight",
            "let missing = document.getElementById(\"missing\"); missing.offsetHeight",
        ),
        "script",
    );
    refuse(
        page,
        &script.replace("document.getElementById(\"relpos\")", "relpos"),
        "script",
    );
    refuse(
        page,
        &script.replace("innerText = \" \";", "innerText = \" \" "),
        "script",
    );
    refuse(
        &page.replace(
            "<div class=\"layout-row\">",
            "<div class=\"layout-row\" style=\"aspect-ratio:1\">",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "<div class=\"layout-row\">",
            "<div class=\"layout-row\" style=\"height:100px\">",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace("<div>YYY</div>", "<div style=\"width:10px\">YYY</div>"),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "<div>YYY</div>",
            "<div style=\"padding-top:100%\">YYY</div>",
        ),
        script,
        "script",
    );
    refuse(
        &page.replace("<p>XXX", "<p style=\"width:10px\">XXX"),
        script,
        "font",
    );
    refuse(
        &page.replace("<p>XXX", "<p style=\"float:left\">XXX"),
        script,
        "font",
    );
    refuse(
        &page.replace("<span id=\"relpos\"></span>", "<i id=\"relpos\"></i>"),
        script,
        "element i",
    );
    refuse(
        &page.replace("<div>YYY</div>", "<div>ZZZ</div>"),
        script,
        "script",
    );
    refuse(
        &page.replace(
            "XXX<span id=\"relpos\"></span>",
            "<span id=\"relpos\"></span>XXX",
        ),
        script,
        "script",
    );
    let differs = fixture(
        &page.replace("data-expected-height=\"18\"", "data-expected-height=\"0\""),
        script,
        HARNESS,
    );
    assert!(
        matches!(differs.outcome, Outcome::Differs(_)),
        "{:?}",
        differs.outcome
    );
}
