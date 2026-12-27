use super::*;

#[test]
fn nested_column_overlap_script_is_admitted_only_after_text_flush_support() {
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
        &script.replace("getElementById(\"relpos\")", "getElementById(\"missing\")"),
        "font",
    );
    refuse(
        &page.replace("flex-direction:column", "flex-direction:row"),
        script,
        "font",
    );
    refuse(&page.replace("top:1px", "top:2px"), script, "font");
    refuse(
        &page.replace("<p>", "<p data-expected-height=\"18\">"),
        script,
        "font",
    );
}
