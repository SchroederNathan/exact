use super::*;

#[test]
fn word_wrap_and_overflow_wrap_cascade_as_one_property() {
    for (rule, height) in [
        ("overflow-wrap:anywhere", 24),
        ("word-wrap:break-word", 24),
        ("word-wrap:anywhere;overflow-wrap:normal", 12),
        ("overflow-wrap:normal;word-wrap:anywhere", 24),
        ("overflow-wrap:anywhere!important;word-wrap:normal", 24),
        ("word-wrap:normal!important;overflow-wrap:anywhere", 12),
    ] {
        let page = format!(
            r#"{AHEM}<div id="t" style="font:12px/1 Ahem;width:4ch"
                data-expected-height="{height}">654321<span style="{rule}">78</span></div>"#
        );
        admit(&page, READY);
    }
    let page = format!(
        r#"{AHEM}<style>#t {{ word-wrap: ANYWHERE }} span {{ overflow-wrap:normal }}</style>
        <div id="t" style="font:12px/1 Ahem;width:4ch"
            data-expected-height="24"><span style="WORD-WRAP:break-word">123456</span></div>"#
    );
    admit(&page, READY);
    refuse(
        &page.replace("break-word", "break-all"),
        READY,
        "value overflow-wrap",
    );
}
