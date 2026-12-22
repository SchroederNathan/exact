use super::*;
use crate::seeds::HARNESS;

#[test]
fn stretch_uses_the_block_container_across_an_inline_split() {
    let page = r#"<div style="width:100px;height:100px;border:solid">
        <span style="border:3px solid">
            <div id="t" style="height:stretch;margin:25px" data-expected-height="50"></div>
        </span></div>"#;
    admit(page, CHECK);
    let bare = page.replace("border:solid", "outline:solid");
    admit(&bare.replace(r#"height="50""#, r#"height="100""#), CHECK);
    assert!(matches!(fixture(&bare, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-height" && d.got == "100"));
    admit(
        &page
            .replace("<span", "<div></div><span")
            .replace("25px", "20px")
            .replace("50", "60"),
        CHECK,
    );
}

#[test]
fn each_side_of_a_split_inline_contributes_its_own_edges() {
    let page = format!(
        r#"{AHEM}<div style="display:inline-block;font:10px/1 Ahem">
        <div style="display:inline-block;width:135px;height:10px"></div><span
        style="padding-left:5px;border-right:10px solid"><div id="t" style="height:50px"
        data-expected-width="140"></div></span><div
        style="display:inline-block;width:100px;height:10px"></div></div>"#,
    );
    admit(&page, READY);
    admit(&page.replace("135px", "40px").replace("140", "110"), READY);
    let wrong = page.replace("135px", "136px");
    assert!(matches!(fixture(&wrong, READY, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "141"));
}

#[test]
fn a_fragmented_inline_has_no_single_box_for_the_checker() {
    let page = format!(
        r#"{AHEM}<div style="width:100px;font:10px/1 Ahem"><span>
        <div id="t" style="height:25px" data-expected-width="100"></div></span></div>"#
    );
    admit(&page, READY);
    for changed in [
        page.replace("<span>", "<span data-expected-height=\"25\">"),
        page.replace("data-expected-width", "data-offset-x"),
        page.replace("<span>", "<span style=\"position:relative\">"),
        page.replace("<span>", "<span style=\"white-space:pre\">"),
        page.replace("</span>", "text</span>"),
        page.replace("</span>", "<div></div></span>"),
        page.replace("height:25px", "height:25px;display:grid"),
    ] {
        refuse(&changed, READY, "block in inline");
    }
}

#[test]
fn a_split_edge_can_wrap_away_from_an_atomic_neighbor() {
    let page = format!(
        r#"{AHEM}<div style="font:12px/1 Ahem;width:100px">
        <div style="display:inline-block;width:100px;height:12px"></div><span
        style="border:solid"><div id="t" style="height:553px"
        data-expected-height="553"></div></span></div>"#
    );
    refuse(&page, READY, "block in inline");
    admit(&page.replace("Ahem;width:100", "Ahem;width:103"), READY);
}

#[test]
fn fixed_width_atoms_dominate_short_labels_in_a_shrink_to_fit_block() {
    let page = r#"<div style="justify-self:start;border:1px solid">
        <span style="display:inline-block;width:200px;height:50px">wide inline-block</span>
        <div id="t" style="height:50px" data-expected-width="200">block-in-inline</div>
        <span style="display:inline-block;width:100px;height:50px">inline-block</span>
        </div>"#;
    admit(page, CHECK);
    admit(&page.replace("200", "190"), CHECK);
    let wrong = page.replace("200px", "220px");
    assert!(matches!(fixture(&wrong, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "220"));
    for changed in [
        page.replace("block-in-inline", "wider than the available line"),
        page.replace("inline-block</span>", "unbreakableword</span>"),
        page.replace("50px", "15px"),
        page.replace("200px", "200px;max-width:60px"),
        page.replace("100px", "100px;padding:3px"),
        page.replace("data-expected-width", "data-expected-height"),
        page.replace("height:50px", "height:50px;font-weight:bold"),
        page.replace("block-in-inline", "WWWWWWWWWWWWW"),
        page.replace("justify-self:start", "justify-self:start;font-size:20px"),
        page.replace("data-expected-width", "data-offset-y"),
    ] {
        refuse(&changed, CHECK, "font");
    }
}
