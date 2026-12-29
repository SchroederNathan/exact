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

pub(crate) const DIGITS: &str = r#"<div id="t" style="font-size:12px;line-height:1.5;width:4ch"
    data-expected-width="24" data-expected-height="36">654321<span style="word-wrap:anywhere">78</span></div>"#;

#[test]
fn serif_digits_wrap_across_inline_boundaries_in_character_widths() {
    admit(DIGITS, CHECK);
    let unwrapped = DIGITS.replace("anywhere", "normal");
    let result = fixture(&unwrapped, CHECK, HARNESS);
    assert!(
        matches!(&result.outcome, Outcome::Differs(d)
            if d.attribute == "data-expected-height" && d.got == "18"),
        "{:?}",
        result.outcome
    );
}

pub(crate) fn ten_digits(width: &str, height: u32) -> String {
    format!(
        r#"<p id="t" style="font:16px/1 serif;width:{width};word-wrap:break-word"
            data-expected-height="{height}">01<span>234<span>56</span></span>789</p>"#
    )
}

#[test]
fn serif_digit_advances_and_ch_agree_at_the_wrap_boundary() {
    for (width, height) in [
        ("5ch", 32),
        ("40px", 32),
        ("39px", 48),
        ("10ch", 16),
        ("stretch", 16),
        ("-webkit-fill-available", 16),
    ] {
        admit(&ten_digits(width, height), CHECK);
    }
}

#[test]
fn serif_digit_kerning_crosses_inline_boundaries() {
    let page = |text| {
        format!(
            r#"<div id="t" style="font:64px/1 serif;width:62px;word-wrap:anywhere"
                data-expected-height="64">{text}</div>"#
        )
    };
    for text in [
        "11",
        "1<!-- split -->1",
        "1<span>1</span>",
        "<span>1</span>1",
        r#"<span>1</span><span style="overflow-wrap:break-word">1</span>"#,
        "<span><span>1</span></span><span>1</span>",
    ] {
        refuse(&page(text), CHECK, "font");
    }
    admit(
        &page("10").replace("height=\"64\"", "height=\"128\""),
        CHECK,
    );
    admit(
        &format!(r#"{}<div style="font:64px/1 serif">1</div>"#, page("1")),
        CHECK,
    );
}

#[test]
fn character_widths_need_a_verified_paragraph_even_without_text() {
    refuse(
        r#"<div><div id="t" style="line-height:16px;width:5ch" data-expected-width="40"></div></div>"#,
        CHECK,
        "font",
    );
}

#[test]
fn digit_runs_exclude_empty_spans_with_their_own_wrapping_rules() {
    let run = r#"<div id="t" style="font:16px/1 serif;width:min-content;overflow-wrap:anywhere"
           data-expected-width="8" data-expected-height="64">1<span style="word-wrap:normal"></span>234</div>"#;
    admit(
        &run.replace(r#"<span style="word-wrap:normal"></span>"#, ""),
        CHECK,
    );
    refuse(run, CHECK, "font");
    refuse(
        &run.replace("</span>", "<span></span></span>"),
        CHECK,
        "font",
    );
}

fn intrinsic(wrap: &str, text: &str, width: u32) -> String {
    format!(
        r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:min-content;overflow-wrap:{wrap}"
            data-expected-width="{width}">{text}</div>"#
    )
}

#[test]
fn empty_inlines_need_uniform_intrinsic_wrapping_in_their_block() {
    let mixed = intrinsic(
        "anywhere",
        r#"1<span style="word-wrap:normal"></span>234"#,
        8,
    );
    admit(&mixed.replace("normal", "anywhere"), READY);
    admit(&intrinsic("anywhere", "1<span></span>234", 8), READY);
    let adjacent = intrinsic(
        "normal",
        r#"<span style="word-wrap:anywhere">1</span><span style="word-wrap:anywhere">234</span>"#,
        8,
    );
    admit(
        &format!(r#"{adjacent}<div style="font:8px/2 Ahem"><span></span></div>"#),
        READY,
    );
    for input in [
        adjacent.replace("</span><span", "</span><span></span><span"),
        mixed.replace("word-wrap", "overflow-wrap"),
        mixed.replace("normal", "break-word"),
        mixed.replace("</span>", "<span></span></span>"),
        mixed.replace("</span>", r#"<span style="display:none">2</span></span>"#),
        intrinsic(
            "break-word",
            r#"1<span style="word-wrap:anywhere"></span>234"#,
            32,
        ),
        mixed,
    ] {
        refuse(&input, READY, "inline wrapping");
    }
}

#[test]
fn out_of_flow_placeholders_cannot_supply_intrinsic_breaks() {
    admit(
        &intrinsic(
            "break-word",
            r#"1<span style="position:absolute">2</span>345"#,
            32,
        ),
        READY,
    );
    for text in [
        r#"1<span style="word-wrap:anywhere;position:absolute">2</span>345"#,
        r#"1<span style="word-wrap:anywhere;position:fixed"></span>345"#,
        r#"1<span style="word-wrap:anywhere"><span style="position:absolute">2</span></span>345"#,
    ] {
        refuse(&intrinsic("break-word", text, 32), READY, "inline wrapping");
    }
    let text =
        r#"1<span style="word-wrap:break-word">2</span><span style="position:absolute"></span>345"#;
    refuse(&intrinsic("anywhere", text, 16), READY, "inline wrapping");
}

#[test]
fn bidi_controls_cannot_supply_the_wrap_rule_of_an_adjacent_digit() {
    let isolated = r#"123<span dir="ltr" style="word-wrap:anywhere">45</span>"#;
    let plain = r#"123<span style="word-wrap:anywhere">45</span>"#;
    admit(&intrinsic("normal", plain, 32), READY);
    admit(&intrinsic("anywhere", isolated, 8), READY);
    refuse(&intrinsic("normal", isolated, 32), READY, "inline wrapping");
    let inner = r#"1<span style="unicode-bidi:isolate;word-wrap:normal">2</span>345"#;
    refuse(&intrinsic("anywhere", inner, 8), READY, "inline wrapping");

    let digits = |text| {
        format!(
            r#"<div id="t" style="font:16px/1 serif;width:min-content"
                data-expected-width="32" data-expected-height="32">{text}</div>"#
        )
    };
    admit(&digits(plain), CHECK);
    refuse(&digits(isolated), CHECK, "inline wrapping");
}

#[test]
fn bidi_controls_can_change_emergency_breaks_at_a_fixed_width() {
    let opening = r#"<div id="t" style="font:16px/1 serif;width:24px;overflow-wrap:normal"
        data-expected-height="16">123<span dir="ltr" style="word-wrap:break-word">4</span></div>"#;
    admit(&opening.replace(r#" dir="ltr""#, ""), CHECK);
    refuse(opening, CHECK, "inline wrapping");

    let closing = format!(
        r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:8px;overflow-wrap:break-word"
            data-expected-height="48">1<span dir="ltr" style="word-wrap:normal">2</span>3</div>"#
    );
    admit(&closing.replace("normal", "break-word"), READY);
    refuse(&closing, READY, "inline wrapping");
}

#[test]
fn nowrap_in_a_directional_isolate_can_suppress_a_break() {
    let page = format!(
        r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:8px;word-wrap:break-word"
            data-expected-height="48">1<span dir="ltr" style="white-space:nowrap">2</span>3</div>"#
    );
    admit(&page.replace(r#" dir="ltr""#, ""), READY);
    refuse(&page, READY, "inline wrapping");
}

#[test]
fn nowrap_spans_cannot_switch_intrinsic_breaks() {
    for (outer, inner, width) in [("break-word", "anywhere", 40), ("anywhere", "normal", 8)] {
        let text = format!(r#"1<span style="word-wrap:{inner};white-space:nowrap">2</span>345"#);
        refuse(&intrinsic(outer, &text, width), READY, "inline wrapping");
    }
}

#[test]
fn atomic_inlines_need_plain_text_at_wrap_boundaries() {
    let atom =
        r#"<span style="display:inline-block;word-wrap:normal;width:8px;height:8px"></span>"#;
    admit(&intrinsic("normal", &format!("1{atom}0.23"), 32), READY);
    let canvas = format!(
        r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:min-content;overflow-wrap:normal"
            data-expected-height="32">1<canvas style="word-wrap:anywhere;width:8px;height:8px"></canvas>.23</div>"#
    );
    refuse(&canvas, READY, "inline wrapping");
    let nested = format!("1<span>{atom}</span><span>.23</span>");
    refuse(&intrinsic("normal", &nested, 24), READY, "inline wrapping");
    for between in [
        r#"<span style="display:none">0</span>"#,
        r#"<span style="position:absolute"></span>"#,
        "<span></span>",
    ] {
        let text = format!("1{atom}{between}.23");
        refuse(&intrinsic("normal", &text, 24), READY, "inline wrapping");
    }
    let before = format!(
        r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:8px;overflow-wrap:normal"
            data-expected-height="48">1&nbsp;{atom}23</div>"#
    );
    refuse(&before, READY, "inline wrapping");
}

#[test]
fn spaces_do_not_separate_an_atom_from_punctuation_for_wrapping() {
    let atom = r#"<span style="display:inline-block;width:8px;height:8px"></span>"#;
    admit(&intrinsic("normal", &format!("1{atom} 023"), 24), READY);
    for gap in [" ", "<span> </span>"] {
        let text = format!("1{atom}{gap}!23");
        refuse(&intrinsic("normal", &text, 24), READY, "inline wrapping");
    }
}

#[test]
fn a_break_after_an_atom_depends_on_the_surrounding_wrap_mode() {
    let page = |mode, text: &str, height| {
        format!(
            r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:8px;white-space:{mode};word-wrap:anywhere"
                data-expected-height="{height}">{text}</div>"#
        )
    };
    let atom = |mode| {
        format!(
            r#"<span style="display:inline-block;width:8px;height:8px;white-space:{mode}"></span>"#
        )
    };
    let wrap = atom("normal");
    let nowrap = atom("nowrap");
    admit(&page("normal", &format!("{wrap}2"), 32), READY);
    admit(&page("normal", &format!("1{nowrap}"), 32), READY);
    admit(&page("nowrap", &format!("{nowrap}{nowrap}"), 16), READY);
    admit(&page("pre-line", &format!("{nowrap}&#10;2"), 32), READY);
    let nested = format!(r#"<span style="white-space:nowrap">{nowrap}</span>{nowrap}"#);
    let preserved = format!(r#"{wrap}<span style="white-space:pre">&#32;</span>"#);
    for input in [
        page("normal", &format!("{nowrap}2"), 32),
        page("normal", &format!("{nowrap}&#10;2"), 32),
        page("normal", &format!("{}2", atom("pre")), 32),
        page("nowrap", &format!("{wrap}{wrap}"), 16),
        page("normal", &nested, 32),
        page("normal", &preserved, 32),
        page("break-spaces", &format!("{nowrap}&#32;"), 32),
    ] {
        refuse(&input, READY, "inline wrapping");
    }
}

#[test]
fn an_interleaved_float_can_split_a_text_line() {
    for side in ["left", "right"] {
        let page = format!(
            r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:min-content;word-wrap:normal"
                data-expected-height="16">1<span style="float:{side}"></span>345</div>"#
        );
        refuse(&page, READY, "inline float");
    }
}

#[test]
fn a_float_inside_a_span_can_displace_the_line_that_contains_it() {
    let page = |text| {
        format!(
            r#"{AHEM}<div id="t" style="font:8px/2 Ahem;width:min-content;word-wrap:normal"
                data-expected-width="32" data-expected-height="16">{text}</div>"#
        )
    };
    admit(&page(r#"1345<span style="float:left">2</span>"#), READY);
    let empty = r#"1<span style="word-wrap:anywhere"><span style="float:left"></span></span>345"#;
    refuse(&intrinsic("break-word", empty, 32), READY, "inline float");
    for text in [
        r#"1<span><span style="float:left">2</span></span>345"#,
        r#"1<span><span style="float:right">2</span>3</span>45"#,
        r#"<span>1<span><span style="float:left">2</span></span>345</span>"#,
        r#"1345<span><span style="float:right;width:8px;height:16px"></span></span>"#,
    ] {
        refuse(&page(text), READY, "inline float");
    }
}

#[test]
fn preserved_spaces_and_inline_boxes_can_straddle_a_float() {
    let page = |space, before, after| {
        format!(
            r#"{AHEM}<div id="t" style="font:8px/2 Ahem;white-space:{space};width:80px;word-wrap:normal"
                data-expected-height="16">{before}<span style="float:left"></span>{after}</div>"#
        )
    };
    admit(&page("normal", "1", "&#32;"), READY);
    admit(&page("pre", "", "2"), READY);
    let space = r#"<span style="white-space:pre">&#32;</span>"#;
    let atom = r#"<span style="display:inline-block;width:8px;height:8px"></span>"#;
    for input in [
        page("pre", "1", "&#32;"),
        page("pre-wrap", "&#32;", "1"),
        page("break-spaces", "&#32;", "&#32;"),
        page("normal", space, space),
        page("normal", atom, atom),
    ] {
        refuse(&input, READY, "inline float");
    }
}

#[test]
fn short_lines_can_extend_serif_text_beyond_the_viewport() {
    let page = |before, line| {
        format!(
            r#"<div style="font:16px/{before}px serif">1</div>
            <div id="t" style="font:64px/{line}px serif" data-expected-height="{line}"><span>0</span></div>"#
        )
    };
    refuse(&page(560, 1), CHECK, "font");
    admit(&page(520, 64), CHECK);
    refuse(&page(521, 64), CHECK, "scrollbar geometry");

    let paragraph = |line| {
        format!(
            r#"<p id="t" style="font:64px/{line}px serif;width:2ch;word-wrap:anywhere"
                data-expected-height="{line}">23</p>"#
        )
    };
    admit(&paragraph(472), CHECK);
    refuse(&paragraph(473), CHECK, "scrollbar geometry");
}

#[test]
fn only_anywhere_reduces_the_min_content_width_of_a_number() {
    for (wrap, width, height) in [("anywhere", 6.5, 78), ("break-word", 39., 13)] {
        let page = format!(
            r#"<div id="t" style="font-size:13px;line-height:1;width:min-content;word-wrap:{wrap}"
              data-expected-bounding-client-rect-width="{width}" data-expected-height="{height}">012<span>345</span></div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn serif_digit_metrics_do_not_cover_other_glyphs_or_baselines() {
    for (from, to) in [
        ("654321", "65432a"),
        ("78", "7 8"),
        ("12px", "12.5px"),
        ("12px", "4px"),
        ("12px", "66px"),
        ("12px", "12px;font-family:monospace"),
        ("12px", "12px;font-weight:bold"),
        ("line-height:1.5", "line-height:normal"),
        ("line-height:1.5", "line-height:19.5px"),
        ("4ch", "4ex"),
        ("anywhere", "anywhere;font-size:14px"),
        ("anywhere", "anywhere;line-height:2"),
        ("anywhere", "anywhere;font-weight:bold"),
        ("anywhere", "anywhere;position:relative"),
        ("anywhere", "anywhere;white-space:nowrap"),
        ("<span", r#"<span data-offset-y="0""#),
        ("<span", r#"<span data-expected-height="14""#),
    ] {
        assert!(DIGITS.contains(from));
        refuse(&DIGITS.replace(from, to), CHECK, "font");
    }
    refuse(
        &format!(r#"<style>span::before {{ content:""; display:block }}</style>{DIGITS}"#),
        CHECK,
        "font",
    );
    refuse(
        DIGITS,
        "<script>checkLayout('#t', false);checkLayout('#t')</script>",
        "font",
    );
}
