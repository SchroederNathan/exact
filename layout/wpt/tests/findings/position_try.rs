use super::*;

pub(crate) const FALLBACK: &str = r#"<style>
    .badge { position:absolute; left:anchor(--A right); top:12px;
        width:20px; height:8px; margin:1px 4px 0 5px;
        position-try-fallbacks:--Before, --corner }
    @position-try --Before {
        inset:auto; right:anchor(--A left); top:anchor(--A bottom);
        width:28px; margin:0 6px 0 0
    }
    @position-try --corner { inset:auto; left:2px; top:3px; margin:0 }
    </style>
    <div id="t" style="position:relative;width:116px;height:60px;border:3px solid">
        <div style="position:absolute;anchor-name:--A;left:70px;top:10px;width:18px;height:12px"></div>
        <div class="badge" data-offset-x="36" data-offset-y="22"
             data-expected-width="28" data-expected-margin-right="6"></div>
    </div>"#;

#[test]
fn position_try_uses_the_first_fitting_margin_box() {
    admit(FALLBACK, CHECK);
    let reordered = FALLBACK.replace("--Before, --corner", "--corner, --Before");
    assert!(matches!(
        fixture(&reordered, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "20"
    ));
}

#[test]
fn position_try_keeps_the_base_on_an_exact_fit_or_if_every_option_overflows() {
    let base = FALLBACK
        .replace("x=\"36\"", "x=\"93\"")
        .replace("y=\"22\"", "y=\"13\"")
        .replace("width=\"28\"", "width=\"20\"")
        .replace("right=\"6\"", "right=\"4\"");
    admit(&base.replace("116px", "117px"), CHECK);
    admit(
        &base.replace(", --corner", "").replace("28px", "128px"),
        CHECK,
    );
}

#[test]
fn position_try_fits_from_the_static_edge_with_two_automatic_insets() {
    let page = r#"<style>
        @position-try --move { left:5px; top:12px; width:13px; height:13px }
        </style>
        <div style="position:relative;display:flow-root;width:100px;height:60px">
            <div style="margin-left:-20px;height:60px">
                <div id="t" style="position:absolute;top:0;width:120px;height:15px;
                    position-try-fallbacks:--move" data-offset-x="-20"></div>
            </div>
        </div>"#;
    let end = page
        .replace("margin-left", "margin-right")
        .replace("x=\"-20\"", "x=\"0\"");
    for (source, x) in [
        (page.to_string(), "-20"),
        (end.replace("top:0", "top:0;justify-self:end"), "0"),
        (
            end.replace("margin-right", "direction:rtl;margin-right"),
            "0",
        ),
    ] {
        admit(&source, CHECK);
        let wide = source
            .replace("120px", "120.015625px")
            .replace(&format!("x=\"{x}\""), "x=\"5\"");
        admit(&wide, CHECK);
    }
}

#[test]
fn position_try_fits_an_end_aligned_block_and_a_hypothetical_inline() {
    for (tag, height, y) in [
        ("div", "10", 0),
        ("div", "10.015625", 12),
        ("span", "50", 10),
        ("span", "50.015625", 12),
    ] {
        let page = format!(
            r#"<style>@position-try --move {{ top:12px; height:13px }}</style>
            <div style="position:relative;width:100px;height:60px">
                <div style="height:10px"></div>
                <{tag} id="t" style="position:absolute;left:0;align-self:end;width:18px;
                    height:{height}px;position-try-fallbacks:--move" data-offset-y="{y}"></{tag}>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn position_try_requires_the_original_point_for_safe_or_centered_static_alignment() {
    let page = r#"<style>
        @position-try --move { left:5px; top:12px; height:13px }
        </style>
        <div style="position:relative;width:100px;height:60px">
            <div style="height:10px"></div>
            <div id="t" style="position:absolute;left:0;align-self:center;width:18px;
                height:20.015625px;position-try-fallbacks:--move" data-offset-y="12"></div>
        </div>"#;
    for align in ["center", "safe center", "safe end"] {
        refuse(
            &page.replace("center", align),
            CHECK,
            "position try static alignment",
        );
    }
}

#[test]
fn position_options_share_the_base_cascade_but_choose_independently() {
    let page = r#"<style>
        .tip { position:absolute; left:95px; top:0; height:8px;
            position-try-fallbacks:--restore, --Restore }
        @position-try --restore { left:0; height:90px }
        @position-try --Restore { top:10px }
        </style>
        <style>@position-try --Restore { left:30px; left:4px }</style>
        <div id="t" style="position:relative;width:100px;height:40px">
            <div class="tip" style="width:5px" data-offset-x="95"></div>
            <div class="tip" style="width:8px" data-offset-x="4" data-offset-y="0"
                data-expected-height="8"></div>
            <div class="tip" style="width:100px" data-offset-x="95"></div>
        </div>"#;
    admit(page, CHECK);
}

#[test]
fn position_try_measures_min_content_against_both_insets() {
    let page = r#"<style>
        @position-try --after { left:anchor(--a right); right:0 }
        @position-try --last { inset:0 }
        </style>
        <div id="t" style="transform:scale(1);width:180px;height:60px">
            <div style="margin-left:40px;width:20px;height:15px;anchor-name:--a"></div>
            <div style="position:absolute;top:0;left:0;right:anchor(--a left);
                width:min-content;height:20px;position-try-fallbacks:--after, --last"
                data-offset-x="60" data-expected-width="70">
                <span style="display:inline-block;width:70px;height:8px"></span>
            </div>
        </div>"#;
    admit(page, CHECK);
    for (from, to) in [
        ("width:180px", "width:109px"),
        ("margin-left:40px", "margin-left:80px"),
    ] {
        admit(
            &page.replace(from, to).replace("x=\"60\"", "x=\"0\""),
            CHECK,
        );
    }
    refuse(
        &page.replace("scale(1)", "scale(1.01)"),
        CHECK,
        "property transform",
    );
}

#[test]
fn position_try_needs_the_line_height_around_an_empty_atomic_inline() {
    let page = r#"<style>
        @position-try --right { left:70px; top:43px; width:min-content }
        @position-try --inside { left:5px; top:10px }
        </style>
        <div style="position:relative;width:100px;height:60px">
            <div id="t" style="position:absolute;left:100px;top:0;width:30px;
                position-try-fallbacks:--right, --inside;font-family:serif"
                data-offset-x="5" data-offset-y="10" data-expected-height="18">
                <span style="display:inline-block;width:30px;height:8px"></span>
            </div>
        </div>"#;
    admit(page, CHECK);
    for face in [
        "serif, monospace",
        "serif;font-size:17px",
        "serif;font-weight:bold",
    ] {
        refuse(&page.replace("serif", face), CHECK, "font");
    }
}

#[test]
fn position_try_cannot_drop_a_line_before_the_anchor() {
    let page = r#"<style>
        body { margin:0; position:relative; width:120px; height:30px }
        @position-try --move { left:55px; top:0 }
        </style>
        <body><br><div style="anchor-name:--a;width:20px;height:8px"></div>
        <div id="t" style="position:absolute;left:0;top:anchor(--a bottom);
            width:20px;height:10px;position-try-fallbacks:--move" data-offset-x="55"></div>"#;
    admit(
        &page.replace("<br>", "").replace("x=\"55\"", "x=\"0\""),
        CHECK,
    );
    refuse(page, CHECK, "br context");
}

#[test]
fn a_space_before_an_inline_anchor_can_change_the_selected_width() {
    let page = r#"<style>
        body { margin:0; position:relative; width:100px; height:60px }
        span { display:inline-block; height:8px }
        @position-try --move { left:0; width:10px }
        </style>
        <body><span style="width:40px"></span> <span style="width:20px;anchor-name:--a"></span>
        <div id="t" style="position:absolute;left:anchor(--a right);top:0;
            width:40px;height:5px;position-try-fallbacks:--move" data-expected-width="10"></div>"#;
    let adjacent = page.replace("</span> <span", "</span><span");
    admit(&adjacent.replace("width=\"10\"", "width=\"40\""), CHECK);
    refuse(page, CHECK, "font");
}

#[test]
fn position_try_rebinds_only_the_default_anchor() {
    let page = r#"<style>
        @position-try --swap { position-anchor:--a }
        </style>
        <div id="t" style="position:relative;width:120px;height:80px">
            <div style="anchor-name:--A;margin-left:90px;width:25px;height:11px"></div>
            <div style="anchor-name:--a;margin-left:8px;width:31px;height:19px"></div>
            <div style="position:absolute;position-anchor:--A;left:anchor(right);
                top:anchor(--A bottom);width:anchor-size(width);height:8px;
                position-try-fallbacks:--swap"
                data-offset-x="39" data-offset-y="11" data-expected-width="31"></div>
        </div>"#;
    admit(page, CHECK);
    let unchanged = page.replace("position-anchor:--a ", "position-anchor:--A ");
    assert!(matches!(
        fixture(&unchanged, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "25"
    ));
}

#[test]
fn position_try_substitutes_the_targets_own_anchor_queries() {
    let page = r#"<style>
        .label { position:absolute; top:0; left:120px; width:24px; height:10px;
            --X:anchor(--a right); --x:anchor(--a bottom);
            position-try-fallbacks:--move }
        @position-try --move { inset:var(--x) 0 0 var(--X) }
        </style>
        <div id="t" style="position:relative;width:120px;height:80px">
            <div style="anchor-name:--a;margin-left:14px;width:20px;height:16px"></div>
            <div class="label" data-offset-x="34" data-offset-y="16"></div>
            <div class="label" style="--X:anchor(--a left)" data-offset-x="14" data-offset-y="16"></div>
        </div>"#;
    admit(page, CHECK);
    let longhands = page.replace("inset:var(--x) 0 0 var(--X)", "top:var(--x);left:var(--X)");
    admit(&longhands, CHECK);
    let overridden = page.replace(
        "inset:var(--x) 0 0 var(--X)",
        "inset:var(--missing) 0 0 var(--X);top:var(--x)",
    );
    refuse(&overridden, CHECK, "position try variable");
    admit(&overridden.replace("--missing", "--x"), CHECK);
    refuse(
        &page.replace("var(--x)", "var(--missing)"),
        CHECK,
        "position try variable",
    );
    refuse(
        &page.replace("var(--X)", "var(--X, 10px)"),
        CHECK,
        "position try variable",
    );
}

const GRID: &str = r#"<style>
    @position-try --wide { inset:auto; left:anchor(right); top:anchor(top); width:124px }
    @position-try --after { inset:auto; left:anchor(right); top:anchor(top) }
    </style>
    <div style="display:grid;position:relative;grid-template-columns:repeat(3,70px);
        grid-template-rows:35px 65px;gap:4px 6px;padding:3px;border:2px solid">
        <div></div><div></div><div></div><div></div>
        <div>
            <div style="height:11px"></div>
            <div style="anchor-name:--a;margin-left:9px;width:14px;height:10px"></div>
        </div>
        <div id="t" style="position:absolute;grid-column:2/4;grid-row:2/3;
            position-anchor:--a;right:anchor(left);top:anchor(top);width:36px;height:18px;
            position-try-fallbacks:--wide,--after"
            data-offset-x="102" data-offset-y="53" data-expected-width="36"></div>
    </div>"#;

#[test]
fn position_try_resolves_and_fits_in_the_positioned_grid_area() {
    admit(GRID, CHECK);
    let exact = GRID.replace("124px", "123px");
    assert!(matches!(
        fixture(&exact, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "123"
    ));
    admit(&exact.replace("width=\"36\"", "width=\"123\""), CHECK);
    admit(
        &GRID.replace("2/4", "-3/-1").replace("2/3", "span 1/3"),
        CHECK,
    );
    for (from, to) in [
        ("2/4", "2/5"),
        ("2/3", "auto"),
        ("70px", "1fr"),
        ("display:grid", "display:grid;justify-content:center"),
        ("<div></div>", "<div></div><div></div>"),
    ] {
        refuse(&GRID.replace(from, to), CHECK, "anchor grid area");
    }
}

#[test]
fn position_try_checks_the_symmetric_space_of_a_centered_grid_item() {
    for (track, align, height) in [
        ("20", "center", 12),
        ("20.015625", "center", 7),
        ("20.015625", "safe center", 7),
        ("20.015625", "start", 12),
        ("20.03125", "center", 12),
    ] {
        let page = format!(
            r#"<style>@position-try --move {{ inset:0; width:7px; height:7px }}</style>
            <div style="display:grid;position:relative;grid-template-columns:{track}px;
                grid-template-rows:30px">
                <div id="t" style="position:absolute;grid-column:1/2;grid-row:1/2;top:0;
                    justify-self:{align};width:{track}px;height:12px;position-try-fallbacks:--move"
                    data-expected-height="{height}"></div>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn position_try_can_use_an_anchor_in_a_grid_without_absolute_items() {
    let page = r#"<style>@position-try --move { left:anchor(--a right); top:0 }</style>
        <div style="position:relative;width:100px;height:60px">
            <div style="display:grid;position:relative;grid-template-columns:35px;grid-template-rows:30px">
                <div style="anchor-name:--a"></div>
            </div>
            <div id="t" style="position:absolute;left:100px;top:0;width:20px;height:10px;
                position-try-fallbacks:--move" data-offset-x="35"></div>
        </div>"#;
    admit(page, CHECK);
    refuse(&page.replace("35px", "1fr"), CHECK, "anchor grid area");
}

#[test]
fn position_try_keeps_unmeasured_grid_labels_out_of_the_checks() {
    let page = GRID.replace("<div></div>", "<div>label</div>");
    admit(&page, CHECK);
    let translucent = page.replace("width:36px", "opacity:.2;width:36px");
    let run = fixture(&translucent, CHECK, HARNESS);
    assert!(matches!(run.outcome, Outcome::Matched), "{:?}", run.outcome);
    let html = run.html.unwrap();
    assert!(html.contains("opacity:.2;"));
    assert_eq!(html.matches(">label</div>").count(), 4);
    refuse(
        &page.replace("<div>label", "<div data-expected-height=\"35\">label"),
        "<script>checkLayout('div')</script>",
        "font",
    );
    for (from, to) in [
        ("35px 65px", "auto 65px"),
        ("display:grid", "display:grid;align-items:baseline"),
        ("<div>label", "<div style=\"align-self:end\">label"),
    ] {
        refuse(&page.replace(from, to), CHECK, "font");
    }
}

#[test]
fn a_position_option_can_read_the_height_of_a_stretched_label() {
    let page = r#"<style>
        @position-try --move { left:0; width:anchor-size(--a height) }
        </style>
        <div style="display:grid;position:relative;grid-template-columns:70px 70px;
                    grid-template-rows:35px">
            <div></div>
            <div style="anchor-name:--a">label</div>
            <div id="t" style="position:absolute;grid-column:1/3;grid-row:1/2;left:150px;
                top:0;width:45px;height:12px;position-try-fallbacks:--move"
                data-expected-width="35"></div>
        </div>"#;
    admit(page, CHECK);
    let implicit = page
        .replace("<div></div>", "<div></div><div></div>")
        .replace(r#"width="35""#, r#"width="18""#);
    refuse(&implicit, CHECK, "anchor grid area");
}

#[test]
fn position_try_requires_a_static_bounded_list_and_independent_boxes() {
    for (from, to, reason) in [
        ("--Before, --corner", "flip-block", "position try list"),
        (
            "--Before, --corner",
            "--a,--b,--c,--d,--e",
            "position try list",
        ),
        ("--Before, --corner", "--before", "position try context"),
        (
            "right:anchor",
            "padding:0;right:anchor",
            "position try descriptor",
        ),
        (
            "width:28px",
            "width:28px!important",
            "position try descriptor",
        ),
        (
            "width:20px",
            "width:20px!important",
            "position try priority",
        ),
        (
            "width:20px",
            "anchor-name:--X;width:20px",
            "anchor dependency",
        ),
        (
            "width:116px",
            "overflow:auto;width:116px",
            "position try scroll container",
        ),
    ] {
        assert!(FALLBACK.contains(from));
        refuse(&FALLBACK.replace(from, to), CHECK, reason);
    }
    refuse(
        FALLBACK,
        "<script>checkLayout('#t',false);checkLayout('#t')</script>",
        "anchor context",
    );
}
