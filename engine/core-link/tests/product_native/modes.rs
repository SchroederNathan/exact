use super::number_tokens::compile;
use exact_plan::code_links::{DIALS, THEME_MODES};

const DESIGN: &str = "axes
  dark-style = black | dim  under scheme=dark
  brand = blue | green

theme
  surface.page = light-dark(#ffffff, #000000)
    when dark-style=dim: light-dark(#ffffff, #15202b)
  surface.bar = light-dark(#ffffff, #000000)
    when dark-style=dim: light-dark(#ffffff, #1e2732)
  surface.plain = light-dark(#ffffff, #000000)
";

const PAIR: &str = "PaintOp::background([4294967295, 255])";

/// The generated arm that reads `value`.
fn arm<'a>(links: &'a str, value: &str) -> &'a str {
    let read = format!("Some({value:?})");
    links.lines().find(|line| line.contains(&read)).unwrap()
}

#[test]
fn a_sliced_colour_has_one_operand_for_each_distinct_value() {
    let source = r#"component App:
  view:
    column background-color="surface.page":
      column background-color="surface.bar" height=1
      column background-color="surface.plain" height=1
      column background-color="light-dark(#ffffff, #000000)" height=1
"#;
    let plan = compile(source, DESIGN);
    for links in [
        exact_core_link::emit(&plan).unwrap(),
        exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap(),
        exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap(),
        exact_core_link::emit_android(&plan).unwrap(),
    ] {
        assert!(links.contains(THEME_MODES) && !links.contains(DIALS));
        for (token, dim) in [
            ("surface.page", 0x15202bff_u32),
            ("surface.bar", 0x1e2732ff),
        ] {
            let arm = arm(&links, token);
            assert_eq!(arm.matches("PaintOp::background").count(), 2, "{arm}");
            assert!(arm.contains(PAIR), "{arm}");
            assert!(arm.contains(&format!("[4294967295, {dim}]")), "{arm}");
        }
        for value in ["surface.plain", "light-dark(#ffffffff, #000000ff)"] {
            let arm = arm(&links, value);
            assert!(arm.contains(PAIR) && !arm.contains("modes::"), "{arm}");
        }
    }
    let fixed = compile(
        &source.replace("surface.page", "surface.plain"),
        "theme\n  surface.plain = light-dark(#ffffff, #000000)\n  surface.bar = #112233\n",
    );
    let links = exact_core_link::emit(&fixed).unwrap();
    assert!(!links.contains(THEME_MODES) && !links.contains("modes::"));
}

/// The markers link the code for a dial, which needs that for modes too, into no other app.
#[test]
fn a_dial_links_its_code_and_the_formulas_as_constants() {
    let source = "component App:\n  view:\n    column background-color=\"surface.page\" height=1\n";
    let design = "dials
  hue: number = 295  in 0..360  step=1  runtime

theme
  surface.page = oklch(0.6 0.1 hue)
";
    let links = exact_core_link::emit(&compile(source, design)).unwrap();
    assert!(links.contains(THEME_MODES) && links.contains(DIALS));
    assert!(arm(&links, "surface.page").contains("Formula { l: 0.6"));
    let fixed = "theme\n  surface.page = oklch(0.6 0.1 295)\n";
    let links = exact_core_link::emit(&compile(source, fixed)).unwrap();
    assert!(!links.contains(DIALS) && !links.contains("dials::"));
}

#[test]
fn an_android_caret_has_the_colour_of_each_mode() {
    let source =
        "component App:\n  view:\n    input aria-label=\"Name\" caret-color=\"surface.bar\"\n";
    let links = exact_core_link::emit_android(&compile(source, DESIGN)).unwrap();
    let arm = arm(&links, "surface.bar");
    for dark in [0x000000ff_u32, 0x1e2732ff] {
        let caret = format!("caret_color(Some([4294967295, {dark}]))");
        assert!(arm.contains(&caret), "{arm}");
    }
}

/// An editor compiles these colours into a table that has one pair for each.
#[test]
fn a_decoration_refuses_a_colour_that_a_mode_changes() {
    let source = r#"decoration mention color="surface.bar"
component App:
  state note = ""
  action edit(value: string):
    note = value
  view:
    textarea aria-label="Note" value=note input=edit decorations=TextDecorations(value=note, spans=[TextDecorationSpan(name="mention", start=0, end=1)])
"#;
    use exact_core_plan::AdmissionHost::{AndroidCanvas, UIKit};
    for host in [UIKit, AndroidCanvas] {
        let check =
            |source: &str| exact_core_link::check_decorations(&compile(source, DESIGN), host);
        let error = check(source).unwrap_err();
        assert!(error.contains("`surface.bar`"), "{error}");
        check(&source.replace("surface.bar", "surface.plain")).unwrap();
    }
}

const VARYING: &str = "axes
  brand = blue | green

theme
  ink.first = light-dark(#102030, #405060)
    when brand=green: light-dark(#102030, #708090)
  ink.second = light-dark(#ffffff, #000000)
    when brand=green: #00ba7c
";

const FIXED: &str = "theme
  ink.first = light-dark(#102030, #405060)
  ink.second = light-dark(#ffffff, #000000)
";

/// Elements that paint each kind of value with a token, as text and as a choice.
fn painted() -> Vec<String> {
    let mut views = Vec::new();
    for (element, style, value) in [
        ("column height=9", "background-color", "INK"),
        ("text \"A\"", "color", "INK"),
        ("column height=9", "border", "1px solid INK"),
        (
            "column height=9",
            "box-shadow",
            "0 1px 2px INK, 0 2px 4px #000000",
        ),
        ("text \"A\"", "text-shadow", "0 1px 2px INK"),
        ("text \"A\"", "filter", "drop-shadow(0 1px 2px INK)"),
        ("column height=9", "filter", "drop-shadow(0 1px 2px INK)"),
        (
            "column height=9 overflow=\"hidden\"",
            "filter",
            "drop-shadow(0 1px 2px INK)",
        ),
        (
            "column height=9",
            "background-image",
            "linear-gradient(INK, #000000)",
        ),
        (
            "column height=9",
            "background-image",
            "radial-gradient(INK, #000000)",
        ),
        (
            "column height=9",
            "background-image",
            "linear-gradient(INK, #000000), linear-gradient(90deg, #ffffff00, INK)",
        ),
        (
            "image \"symbol:add\" aria-label=\"Add\"",
            "-exact-tint-color",
            "INK",
        ),
        ("input aria-label=\"Name\"", "accent-color", "INK"),
        ("input aria-label=\"Name\"", "caret-color", "INK"),
        (
            "input aria-label=\"Name\" placeholder=\"Name\"\n        ::placeholder\n         ",
            "color",
            "INK",
        ),
        (
            "button \"A\" press=flip\n        :active\n         ",
            "background-color",
            "INK",
        ),
    ] {
        let [first, second] = ["ink.first", "ink.second"].map(|ink| value.replace("INK", ink));
        views.push(format!("{element} {style}=\"{first}\""));
        views.push(format!(
            "{element} {style}=(chosen ? \"{first}\" : \"{second}\")"
        ));
    }
    views.push("text \"A\"\n        ::selection\n          background-color=\"ink.first\"".into());
    views.push(
        "svg width=9 height=9 viewBox=\"0 0 9 9\" aria-label=\"A\":\n        rect width=9 height=9 fill=\"ink.first\" stroke=\"ink.second\"".into(),
    );
    views
}

/// What each native host refuses of a plan, and what it links for the rest.
fn answers(plan: &exact_plan::Plan) -> Vec<(&'static str, String)> {
    use exact_core_link::*;
    use exact_core_plan::{AdmissionHost::*, StyleColumn};
    let mut out = Vec::new();
    for (name, host, links) in [
        ("UIKit", UIKit, ios_target()),
        ("AppKit", AppKit, appkit_development(true)),
        ("Android", AndroidCanvas, android_target()),
        ("Gtk", Gtk, dynamic_window(StyleColumn::Neutral, true)),
    ] {
        let missing = links.admit_on(host, plan, |_, _| {}).map(|a| a.missing);
        out.push((name, format!("{missing:?}")));
    }
    out.push((
        "Android source",
        format!("{:?}", check_android_source_plan(plan)),
    ));
    // The rest of the links hold the values and the string ids, which differ by design.
    let units = |links: Result<String, String>| match links {
        Ok(links) => match links.split_once(", paint: ") {
            Some((_, unit)) => unit.split_once(", offsets: ").unwrap().0.to_owned(),
            None => "None".to_owned(),
        },
        Err(why) => format!("refused: {why}"),
    };
    out.extend([
        (
            "iOS paint",
            units(emit_uikit(plan, false, false, true, false)),
        ),
        (
            "macOS paint",
            units(emit_appkit(plan, false, false, true, false)),
        ),
        ("Android paint", units(emit_android(plan))),
    ]);
    out.extend([
        ("layers", plan_uses_background_layers(plan).to_string()),
        ("alpha shadow", plan_uses_alpha_shadow(plan).to_string()),
        ("blur", plan_uses_foreground_blur(plan).to_string()),
        ("accent", plan_paints_accent(plan).to_string()),
        ("system", format!("{:?}", system_backgrounds(plan))),
        ("roles", plan_uses_colour_roles(plan).to_string()),
    ]);
    out
}

#[test]
fn a_varying_colour_is_refused_and_linked_as_a_fixed_one() {
    let mut differ = Vec::new();
    for view in painted() {
        let source = format!(
            "component App:\n  state chosen = false\n  action flip:\n    chosen = !chosen\n  view:\n    column:\n      button \"Flip\" press=flip\n      {view}\n"
        );
        let [varying, fixed] = [VARYING, FIXED].map(|theme| answers(&compile(&source, theme)));
        for ((what, varying), (_, fixed)) in varying.into_iter().zip(fixed) {
            if varying != fixed {
                differ.push(format!("{view}\n  {what}: {varying}\n  fixed: {fixed}"));
            }
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
