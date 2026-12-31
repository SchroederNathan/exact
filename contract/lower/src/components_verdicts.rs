//! What is checked or chosen once for a shared body.
use super::*;

#[test]
fn repeated_styles_share_the_verdict_across_components() {
    for (style, valid) in [("margin-top=(gap + 1)", true), ("widows=gap", false)] {
        let source = format!(
            r#"component App
  view
    column
      Tag(gap=0)
      Tag(gap=0)
      Badge(gap=0)
      Badge(gap=0)
component Tag(gap: number)
  view
    text "Tag" {style}
component Badge(gap: number)
  view
    text "Badge" {style}
"#
        );
        let (names, work) = kept(&contract_syntax::parse(&source).unwrap());
        assert_eq!(names.len(), if valid { 2 } else { 0 }, "{style}");
        assert_eq!(work.style_checks, 1, "{style}");
    }
}

/// A state that a color reads starts from what its component is given, so the props that its start
/// value reads count as the color's own. A length can stay in a shared body.
#[test]
fn a_color_reads_the_props_that_its_state_starts_from() {
    for (start, style, shared) in [
        ("name", "background-color", 0),
        ("(size > 1 ? \"red\" : name)", "background-color", 0),
        ("\"red\"", "background-color", 2),
        ("name", "height", 2),
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      Dot(name="red", size=1)
      Dot(name="blue", size=2)
component Dot(name: string, size: number):
  state start = {start}
  state room = size
  view:
    column width=room {style}=start
"#
        );
        let (plan, _) = lower_with_census(&source, None, crate::ComponentTier::Frames, false);
        assert_eq!(plan.component_uses.len(), shared, "{start} {style}");
    }
}

#[test]
fn publication_reuses_each_selection_and_literal_style() {
    let icon = r##"  view:
    svg width=16 height=16 viewBox="0 0 24 24" color=tint:
      path d="M2 2h20v20H2z" fill="currentColor""##;
    // Badge loses both calls to dynamic tints before Icon loses just one.
    for (extra, expansions) in [
        ("", 1),
        ("      Icon(tint=shade)", 2),
        (
            "      Icon(tint=shade)\n      Badge(tint=shade)\n      Badge(tint=shade)",
            3,
        ),
    ] {
        let source = format!(
            r##"component App:
  state shade = "red"
  view:
    column width=321:
      Icon(tint="red")
      Icon(tint="blue")
{extra}
      Label(flag=false)
component Label(flag: bool):
  view:
    column:
      if flag:
        text "Discard"
      else:
        text "Keep"
component Icon(tint: string):
{icon}
component Badge(tint: string):
{icon}
"##
        );
        crate::components_admit::EXPANSIONS.set(0);
        crate::cx::STYLE_PROBES.set(0);
        let (plan, _) = lower_with_census(&source, None, crate::ComponentTier::Frames, false);
        assert_eq!(plan.component_uses.len(), 2);
        assert!(!plan.strings.iter().any(|s| s == "Discard"));
        assert_eq!(crate::components_admit::EXPANSIONS.get(), expansions);
        // The column width and both SVG dimensions are checked once each.
        assert_eq!(crate::cx::STYLE_PROBES.get(), 3);
    }
}

#[test]
fn literal_helper_calls_keep_only_the_chosen_text() {
    let source = r#"fn label(n: number) -> string = n < 0 ? "Below" : "Above"
component App:
  view:
    text label(-2)
"#;
    let (plan, _) = lower_with_census(source, None, crate::ComponentTier::Inline, false);
    let labels: Vec<_> = plan
        .strings
        .iter()
        .filter(|s| matches!(*s, "Below" | "Above"))
        .collect();
    assert_eq!(labels, ["Below"]);
}

#[test]
fn settled_grouped_labels_keep_the_else_text() {
    for (condition, written) in [
        ("flag", "false"),
        ("!enabled", "!true"),
        (r#"name == "b""#, r#""a" == "b""#),
    ] {
        for tag in ["header", "footer"] {
            let source = format!(
                r#"component App:
  view:
    Labels(flag=false, enabled=true, name="a")
component Labels(flag: bool, enabled: bool, name: string):
  view:
    list listStyle="inset-grouped":
      section:
        {tag}:
          if {condition}:
            text "Excluded"
          else:
            text "Visible"
      section:
        {tag}:
          if {written}:
            text "Other"
          else:
            text "Written"
"#
            );
            let file = designed(&source, None);
            let mut checked = contract_types::check(&file, crate::is_module_tag).unwrap();
            assert!(checked.expanded.decided_arms);
            for publish in [false, true] {
                checked.expanded.decided_arms = publish;
                let analysis = contract_analyze::check(&checked).unwrap();
                let plan = crate::lower(&checked, &analysis, None).unwrap();
                assert!(plan.strings.iter().any(|s| s == "Written"), "{source}");
                assert!(plan.strings.iter().any(|s| s == "Visible"), "{source}");
                assert_eq!(
                    plan.strings.iter().any(|s| s == "Excluded"),
                    !publish,
                    "{source}"
                );
            }
        }
    }
}

#[test]
fn the_census_distinguishes_self_sized_and_placed_windows() {
    for (size, reason, copies) in [
        ("height=90", None, 0),
        ("flex=1", Some("placed-scroller"), 2),
    ] {
        let source = format!(
            r#"component App:
  view:
    column height=400:
      Feed(count=20)
      Feed(count=30)
component Feed(count: number):
  view:
    list virtualized=true {size}:
      for i in range(count) key=i:
        text `${{i}}` height=30
"#
        );
        let (_, census) = lower_with_census(&source, None, crate::ComponentTier::Frames, true);
        let census = census.unwrap();
        let feed = census.components.iter().find(|c| c.name == "Feed").unwrap();
        assert_eq!(feed.rejection_reason.as_deref(), reason);
        assert_eq!(feed.remaining_inline_uses, copies);
    }
}
