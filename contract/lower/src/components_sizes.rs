use super::{designed, lower_with_census};

#[test]
fn control_size_at_each_call_and_around_children() {
    use crate::ComponentTier::{Defs, Frames, Inline};
    use exact_plan::{BindingKind, Opcode, StrId};
    let edit = r#"component Edit:
  view:
    button "Edit"
"#;
    let wrapper = r#"component Wrap:
  slot
  view:
    row -exact-control-size="mini":
      children
"#;
    let different = r#"    column:
      row -exact-control-size="mini":
        Edit()
      row -exact-control-size="large":
        Edit()
"#;
    let same = "    row class=Compact:\n      Edit()\n      Edit()\n";
    let children = r#"    column:
      Wrap():
        button "A"
      Wrap():
        button "B"
"#;
    for tier in [Inline, Defs, Frames] {
        for (calls, body, expected) in [
            (different, edit, ["mini", "large"]),
            (same, edit, ["mini", "mini"]),
            (children, wrapper, ["mini", "mini"]),
        ] {
            let source = format!(
                r#"style Compact:
  -exact-control-size="mini"
component App:
  view:
{calls}{body}"#
            );
            let plan = lower_with_census(&source, None, tier, false).0;
            let sizes: Vec<_> = plan
                .bindings
                .iter()
                .filter(|b| {
                    b.kind == BindingKind::Style
                        && b.id == exact_kernel_style::StyleId::ControlSize as u16
                })
                .map(|b| {
                    let mut reader = exact_plan::bytes::Reader::new(plan.code(b.expr));
                    assert_eq!(Opcode::from_wire(reader.u8().unwrap()), Some(Opcode::Str));
                    plan.str(StrId(reader.u32().unwrap()))
                })
                .collect();
            assert_eq!(sizes, expected, "{tier:?} {calls}");
        }
    }
}

#[test]
fn control_size_lint_accepts_ordered_ranges() {
    let file = designed(
        "component App:\n  view:\n    button \"A\" -exact-control-size=\"small regular\"\n",
        None,
    );
    let errors = crate::lint(&file);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn ios_radio_control_size_minimum() {
    let mut reserved = Vec::new();
    for (group, button, caption) in [
        ("row", "", "text item"),
        ("row appearance=\"none\"", "", "text item"),
        ("row aria-orientation=\"vertical\"", "", "text item"),
        ("column", "", "text item"),
        ("row hover=hovered", "", "text item"),
        ("row keycapture=key", "", "text item"),
        ("row keydown=key", "", "text item"),
        ("row contextmenu=menu", "", "text item"),
        ("row", "opacity=0.5", "text item"),
        ("row gap=8", "", "text item"),
        ("row column-gap=4", "", "text item"),
        (r#"row flex-wrap="wrap""#, "", "text item"),
        (r#"row background-color="red""#, "", "text item"),
        (r#"row overflow="hidden""#, "", "text item"),
        ("row", r#"buttonStyle="bordered""#, "text item"),
        ("row", r#"-exact-corner-style="capsule""#, "text item"),
        ("row", r#"appearance="auto" border-radius=4"#, "text item"),
        ("row", r#"accent-color="red""#, "text item"),
        ("row", "aria-label=item", "image \"symbol:star\""),
        ("row", "height=36", "text item"),
        ("row", "min-height=36", "text item"),
    ] {
        let source = format!(
            r#"component App:
  state active = false
  action hovered(inside: bool):
    active = inside
  action key(name: string):
    active = name != ""
  action menu:
    active = true
  view:
    {group} role="radiogroup" -exact-control-size="large":
      for item in ["Read", "Write"] key=item:
        button role="radio" {button} aria-checked=(item == "Write"):
          {caption}
"#
        );
        if ios_minimum(&source, crate::ComponentTier::Inline) {
            reserved.push((group, button, caption));
        }
    }
    assert_eq!(reserved, [("row", "", "text item")]);
}

fn ios_minimum(source: &str, tier: crate::ComponentTier) -> bool {
    let options = crate::LowerOptions {
        ios_target: true,
        ..Default::default()
    };
    let plan = super::lower_with_options(source, None, tier, options).0;
    if matches!(tier, crate::ComponentTier::Frames) {
        assert_eq!(plan.component_uses.len(), 1);
    }
    let minimum = plan.bindings.iter().find(|b| {
        !b.written
            && b.kind == exact_plan::BindingKind::Style
            && b.id == exact_kernel_style::StyleId::MinHeight as u16
    });
    if let Some(binding) = minimum {
        let mut reader = exact_plan::bytes::Reader::new(plan.code(binding.expr));
        assert_eq!(reader.u8().unwrap(), exact_plan::Opcode::Number as u8);
        assert_eq!(reader.f64().unwrap(), 48.);
    }
    minimum.is_some()
}

#[test]
fn ios_radio_captions() {
    let mut missed = Vec::new();
    for caption in [
        "match mode:\n  case \"a\":\n    text item\n  case \"b\":\n    text item",
        "let label = item\ntext label",
        "match some(item):\n  some(label):\n    text label\n  none:\n    text item",
        "with style(color=\"red\"):\n  text item",
    ] {
        let source = format!(
            r#"component App:
  state mode: enum<"a", "b"> = "a"
  view:
    row role="radiogroup" -exact-control-size="large":
      for item in ["Read", "Write"] key=item:
        button role="radio" aria-checked=(item == "Write"):
          {}
"#,
            caption.replace('\n', "\n          ")
        );
        if !ios_minimum(&source, crate::ComponentTier::Inline) {
            missed.push(caption);
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn ios_radio_slot_uses_its_own_parent() {
    let source = r#"component App:
  view:
    row role="radiogroup":
      Wrap() key="wrap":
        button "A" role="radio" aria-checked=false -exact-control-size="large"
component Wrap:
  slot
  view:
    column:
      children
"#;
    assert!(!ios_minimum(source, crate::ComponentTier::Frames));
}

#[test]
fn ios_radio_custom_sibling_excludes_the_whole_group() {
    for custom in [
        r#"buttonStyle="bordered""#,
        r#"-exact-control-size="extra-large""#,
    ] {
        let source = format!(
            r#"component App:
  view:
    row role="radiogroup" -exact-control-size="large":
      button "Read" role="radio" aria-checked=true
      button "Write" role="radio" aria-checked=false {custom}
"#
        );
        assert!(
            !ios_minimum(&source, crate::ComponentTier::Inline),
            "{custom}"
        );
    }
}

fn grouped_radio_layout(host: Option<&'static str>, group: &str, button: &str) -> [String; 3] {
    use exact_kernel_style::{PropId, StyleId};
    use exact_plan::{BindingKind, Opcode, StrId};
    let style = if group.contains("class=") {
        "style Spaced:\n  gap=12\n"
    } else {
        ""
    };
    let source = format!(
        r#"{style}component App:
  state mode = "Read"
  action choose(value: string):
    mode = value
  view:
    list listStyle="inset-grouped":
      section:
        row testId="mode" {group} role="radiogroup" aria-label="Mode":
          button "Read" role="radio" aria-checked=(mode == "Read") press=choose("Read") flex=1
          button "Write" role="radio" aria-checked=(mode == "Write") press=choose("Write") flex=1{button}
"#
    );
    let options = crate::LowerOptions {
        shortcut_platform: host,
        named_host: host,
        android_target: host == Some("android"),
        ios_target: host == Some("ios"),
        web_target: host == Some("web"),
        ..Default::default()
    };
    let plan = super::lower_with_options(&source, None, crate::ComponentTier::Inline, options).0;
    let literal = |code| {
        let mut reader = exact_plan::bytes::Reader::new(plan.code(code));
        match Opcode::from_wire(reader.u8().unwrap()) {
            Some(Opcode::Str) => plan.str(StrId(reader.u32().unwrap())).to_owned(),
            Some(Opcode::Number) => reader.f64().unwrap().to_string(),
            op => panic!("{op:?}"),
        }
    };
    let row = plan
        .nodes
        .iter()
        .find(|node| {
            node.bindings.iter().map(|id| plan.binding(id)).any(|b| {
                b.kind == BindingKind::Prop
                    && b.id == PropId::TestId as u16
                    && literal(b.expr) == "mode"
            })
        })
        .expect("the radio row");
    [
        (StyleId::RowGap, "0"),
        (StyleId::ColumnGap, "0"),
        (StyleId::AlignItems, "stretch"),
    ]
    .map(|(style, initial)| {
        row.bindings
            .iter()
            .map(|id| plan.binding(id))
            .filter(|b| b.kind == BindingKind::Style && b.id == style as u16)
            .last()
            .map_or_else(|| initial.to_owned(), |b| literal(b.expr))
    })
}

const CELL_GAP: &str = "-exact-grouped-row-gap";

#[test]
fn grouped_radio_row_has_no_cell_gap_or_centering_on_apple() {
    for host in ["ios", "macos"] {
        for (group, expected) in [
            ("", ["0", "0", "stretch"]),
            (r#"direction="rtl""#, ["0", "0", "stretch"]),
            ("gap=0", ["0", "0", "stretch"]),
            (r#"align-items="flex-end""#, ["0", "0", "flex-end"]),
        ] {
            let layout = grouped_radio_layout(Some(host), group, "");
            assert_eq!(layout, expected, "{host} {group}");
        }
    }
}

#[test]
fn grouped_radio_row_keeps_the_cell_layout_where_no_segments_join() {
    let cell = [CELL_GAP, CELL_GAP, "center"];
    for host in ["ios", "macos"] {
        for (group, button, expected) in [
            ("gap=12", "", ["12", "12", "center"]),
            ("class=Spaced", "", ["12", "12", "center"]),
            ("column-gap=12", "", [CELL_GAP, "12", "center"]),
            (r#"appearance="none""#, "", cell),
            (r#"appearance=(mode == "Read" ? "none" : "auto")"#, "", cell),
            (r#"aria-orientation="vertical""#, "", cell),
            ("", r#" -exact-control-size="large""#, cell),
            ("", r##" background-color="#eeeeee""##, cell),
            ("", "\n          text \"Hint\"", cell),
        ] {
            let layout = grouped_radio_layout(Some(host), group, button);
            assert_eq!(layout, expected, "{host} {group} {button}");
        }
    }
    for host in [
        None,
        Some("web"),
        Some("android"),
        Some("linux"),
        Some("windows"),
    ] {
        assert_eq!(grouped_radio_layout(host, "", ""), cell, "{host:?}");
    }
}

#[test]
fn row_sizes_both_toggles_and_menu() {
    let source = r#"component App:
  state sound = true
  state repeatAudio = false
  state rate = "normal"
  view:
    row -exact-control-size="small":
      input type="checkbox" switch bind=sound aria-label="Sound"
      input type="checkbox" bind=repeatAudio aria-label="Repeat"
      select bind=rate aria-label="Speed":
        option "Normal" value="normal"
        option "Slow" value="slow"
"#;
    let plan = lower_with_census(source, None, crate::ComponentTier::Inline, false).0;
    assert_eq!(
        plan.bindings
            .iter()
            .filter(|b| b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::ControlSize as u16)
            .count(),
        3
    );
}
