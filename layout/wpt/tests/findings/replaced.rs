use super::*;
use crate::seeds::HARNESS;

#[test]
fn video_fallback_dimensions_do_not_supply_a_ratio() {
    let page = r#"<div id="t" style="float:left;border:2px solid" data-expected-client-width="300">
        <video style="max-height:72px" data-expected-height="72"></video>
    </div>"#;
    admit(page, CHECK);
    let with_ratio = page.replace("max-height:72px", "height:72px;aspect-ratio:3/2");
    let run = fixture(&with_ratio, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Differs(d) if d.got == "108"));
    admit(&with_ratio.replace("300", "108"), CHECK);
    admit(
        r#"<video id="t" style="width:120px" data-expected-height="150"></video>"#,
        CHECK,
    );
    for attr in ["src", "poster", "controls"] {
        refuse(
            &page.replace("<video", &format!("<video {attr}")),
            CHECK,
            &format!("attribute video.{attr}"),
        );
    }
    refuse(
        &page.replace("</video>", "<source src='clip.mp4'></video>"),
        CHECK,
        "video content",
    );
}

#[test]
fn svg_viewbox_sizes_the_flex_item_independently_of_its_shapes() {
    let page = r#"<div style="display:flex;flex-direction:column;width:270px">
        <svg id="t" viewBox="0 0 9 4" data-expected-bounding-client-rect-width="270"
            data-expected-bounding-client-rect-height="120">
            <g><rect width="18" height="12" fill="blue"/></g>
        </svg>
    </div>"#;
    admit(page, CHECK);
    let labeled = format!("A column{page}");
    let run = fixture(&labeled, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    let reading = run.html.unwrap();
    assert!(reading.contains("A column") && reading.contains("<g><rect "));
    let taller = labeled.replace("9 4", "9 5");
    let run = fixture(&taller, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Differs(d) if d.got == "150"));
    for attr in [
        "data-expected-width='18'",
        "style='width:15px'",
        "onclick='doTest()'",
    ] {
        refuse(
            &page.replace("<rect", &format!("<rect {attr}")),
            CHECK,
            "SVG content",
        );
    }
    for attr in ["data-offset-y='26'", "data-total-x='8'"] {
        refuse(
            &labeled.replace("<svg", &format!("<svg {attr}")),
            CHECK,
            "font",
        );
    }
    refuse(
        &format!("<style>rect {{ width:15px }}</style>{page}"),
        CHECK,
        "SVG content",
    );
    refuse(&page.replace("<g>", "<g><svg/>"), CHECK, "SVG content");
    refuse(
        page,
        r#"<script>document.getElementById('t').style.width = "90px";checkLayout('#t')</script>"#,
        "SVG content",
    );
}
