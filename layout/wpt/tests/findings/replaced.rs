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
