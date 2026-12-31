//! What a grouped list leaves to UIKit: the lines of its labels and the curve of its cards.

use super::*;
use std::{cell::Cell, rc::Rc};

/// The size, line height and face sent to the host for this text.
#[derive(Clone)]
struct Label(&'static str, Rc<Cell<Option<(f32, Option<f32>, u16)>>>);
impl exact_engine_api::StyledPlatform for Label {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> exact_engine_api::Metrics {
        let run = &r.runs[0];
        if run.text == self.0 {
            self.1.set(Some((
                run.style.font_size,
                run.style.line_height,
                run.style.font_family,
            )));
        }
        exact_engine_api::Metrics::new(60., 20., 16.)
    }
}

/// UIKit gives a section's footer the footnote with tight leading: 2 points less at every size.
#[test]
fn grouped_footers_take_the_tight_lines_of_uikit() {
    let footnote = exact_kernel_style::TEXT_STYLES.iter();
    let rows = |name| footnote.clone().find(|s| s.name == name).unwrap();
    let [plain, tight] = ["footnote", "list-footer"].map(rows);
    assert_eq!(plain.sizes, tight.sizes);
    for (plain, tight) in plain.ios_pitches.iter().zip(tight.ios_pitches) {
        assert_eq!(plain - tight, 2.);
    }
    for (outer, footer, text, at_17, at_53) in [
        ("", "", "", (13., 16.), (44., 50.)),
        (r#"line-height="36px""#, "", "", (13., 36.), (44., 36.)),
        ("", r#"font-size="-exact-body""#, "", (17., 22.), (53., 62.)),
        // The author's size keeps the proportion of the footer's lines.
        ("", "", "font-size=26", (26., 32.), (26., 26. * 50. / 44.)),
    ] {
        let plan = compile(&format!(
            r#"
component App:
  view:
    column flex=1 {outer}:
      list listStyle="inset-grouped" height=300:
        section:
          row:
            text "Row"
          footer {footer}:
            text "Footer" {text}
"#
        ));
        let label = Label("Footer", Rc::default());
        let at = |font| Viewport {
            width: 360.,
            height: 600.,
            font,
        };
        let mut inputs = host(at(17.));
        inputs.platform = Box::new(label.clone());
        let mut engine = uikit(&plan, inputs);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (body, (size, line)) in [(17., at_17), (53., at_53)] {
            if body != 17. {
                assert_eq!(engine.resize(at(body)), Verdict::Accepted);
            }
            sync_snapshot(&mut engine, &mut scene);
            let (found, height, family) = label.1.take().unwrap();
            let preferred = outer.is_empty() && footer.is_empty() && text.is_empty();
            assert_eq!(
                family,
                if preferred { 65533 } else { 0 },
                "{outer} / {footer} / {text}"
            );
            if preferred {
                assert_eq!((found, height), (size, None));
                continue;
            }
            let height = height.unwrap();
            assert_eq!(found, size, "{outer} / {footer} / {text}");
            assert!((height - line).abs() < 0.001, "{height}, not {line}");
        }
    }
}

/// UIKit cuts a card's corners with the continuous curve. A `grouped` list has no corners there.
#[test]
fn only_an_inset_grouped_card_has_continuous_corners() {
    use exact_core_plan::{presentation::resolve_for, AdmissionHost::*};

    for (style, host, curved) in [
        ("inset-grouped", UIKit, 1),
        ("grouped", UIKit, 0),
        ("plain", UIKit, 0),
        ("inset-grouped", AppKit, 0),
    ] {
        let plan = compile(&format!(
            r#"
component App:
  view:
    list listStyle="{style}" height=300:
      section:
        row:
          text "Row"
"#
        ));
        let rows = resolve_for(&plan, None, host);
        let found = rows.iter().filter(|(_, row)| row.continuous).count();
        assert_eq!(found, curved, "{style}");
    }
}

#[test]
fn grouped_headers_leave_ios_leading_to_the_host() {
    use exact_core::style_ir::named::line_and_room;

    for (outer, local, height, gap) in [
        ("", "", None, 0.),
        ("", r#"line-height="-exact-gap(4px)""#, None, 4.),
        (r#"line-height="36px""#, "", Some(36.), 0.),
        (
            r#"line-height="36px""#,
            r#"line-height="38px""#,
            Some(38.),
            0.,
        ),
        ("", r#"font-size="-exact-body""#, Some(22.), 0.),
        ("", r#"font-size="-exact-headline""#, Some(22.), 0.),
        ("", "font-weight=600", None, 0.),
    ] {
        let plan = compile(&format!(
            r#"
component App:
  view:
    column flex=1 {outer}:
      list listStyle="inset-grouped" height=300:
        section:
          header position="sticky" top=0 {local}:
            text "Heading" testId="heading"
          row:
            text "Row" testId="ordinary" font-weight=600
"#
        ));
        let label = Label("Heading", Rc::default());
        let at = |font| Viewport {
            width: 360.,
            height: 600.,
            font,
        };
        let mut inputs = host(at(17.));
        inputs.platform = Box::new(label.clone());
        let mut engine = uikit(&plan, inputs);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        sync_snapshot(&mut engine, &mut scene);
        let family = if outer.is_empty() && local.is_empty() {
            65534
        } else {
            0
        };
        let measured = || {
            let (size, line, face) = label.1.take().unwrap();
            (size, line.map(line_and_room).unwrap_or_default(), face)
        };
        assert_eq!(
            measured(),
            (17., (height, gap), family),
            "{outer} / {local}"
        );
        #[cfg(exact_typography)]
        {
            let mut face = |name| {
                scene
                    .row::<exact_scene::TextStyle>(node_id(&mut engine, name))
                    .unwrap()
                    .0
                    .family
            };
            assert_eq!(face("heading"), u32::from(family));
            assert_eq!(face("ordinary"), 0);
        }
        assert_eq!(engine.resize(at(33.)), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        let larger = if local.contains("font-size") {
            Some(40.)
        } else {
            height
        };
        assert_eq!(
            measured(),
            (33., (larger, gap), family),
            "{outer} / {local}"
        );
    }
}

#[test]
fn font_leading_carries_the_style_and_category_through_resize_and_restyle() {
    let plan = compile(
        r#"component App:
  state compact = true
  action toggle:
    compact = !compact
  view:
    column:
      column font="-exact-footnote":
        text "Note" testId="note" user-select="text" line-height=(compact ? "-exact-tight" : "-exact-loose")
      button "Toggle" press=toggle testId="toggle"
"#,
    );
    let label = Label("Note", Rc::default());
    let viewport = |font| Viewport {
        width: 360.,
        height: 600.,
        font,
    };
    let mut inputs = host(viewport(17.));
    inputs.platform = Box::new(label.clone());
    let mut engine = uikit(&plan, inputs);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let mut check = |engine: &mut CoreEngine, size, bits| {
        sync_snapshot(engine, &mut scene);
        let (points, line, face) = label.1.take().unwrap();
        assert_eq!((points, line.unwrap().to_bits(), face), (size, bits, 0));
        #[cfg(exact_typography)]
        assert_eq!(
            scene
                .row::<exact_scene::TextStyle>(node_id(engine, "note"))
                .unwrap()
                .0
                .line_height
                .to_bits(),
            bits
        );
    };
    check(&mut engine, 13., 0xa094_0000);
    assert_eq!(engine.resize(viewport(28.)), Verdict::Accepted);
    check(&mut engine, 23., 0xa098_0000);
    press_toggle(&mut engine);
    check(&mut engine, 23., 0xa098_8000);
}

#[test]
fn font_leading_leaves_an_unnamed_face_at_its_normal_height() {
    let plan = compile(
        r#"component App:
  view:
    column font="-exact-footnote" line-height="-exact-tight":
      text "Note" font-size=13
"#,
    );
    let label = Label("Note", Rc::default());
    let mut inputs = host(Viewport {
        width: 360.,
        height: 600.,
        font: 17.,
    });
    inputs.platform = Box::new(label.clone());
    let mut engine = uikit(&plan, inputs);
    engine.open("/").unwrap();
    sync_snapshot(&mut engine, &mut Snapshot::default());
    assert_eq!(label.1.take(), Some((13., None, 0)));
}

#[test]
fn local_style_and_size_limit_choose_the_leading() {
    for (outer, name, size, bits) in [
        ("", "headline", 17., 0xa054_0000),
        ("body", "footnote", 13., 0xa094_0000),
        ("body", "headline", 17., 0xa054_0000),
        ("footnote", "body", 17., 0xa064_0000),
    ] {
        let parent = if outer.is_empty() {
            String::new()
        } else {
            format!(r#" font="-exact-{outer}""#)
        };
        let plan = compile(&format!(
            r#"component App:
  view:
    column{parent} -exact-max-text-size="large":
      text "Note" font="-exact-{name}" line-height="-exact-tight"
"#
        ));
        let label = Label("Note", Rc::default());
        let mut inputs = host(Viewport {
            width: 360.,
            height: 600.,
            font: 28.,
        });
        inputs.platform = Box::new(label.clone());
        let mut engine = uikit(&plan, inputs);
        engine.open("/").unwrap();
        sync_snapshot(&mut engine, &mut Snapshot::default());
        let (points, line, family) = label.1.take().unwrap();
        assert_eq!(
            (points, line.map(f32::to_bits), family),
            (size, Some(bits), 0),
            "{name} inside {outer}"
        );
    }
}

#[test]
fn implied_styles_and_system_families_keep_font_leading() {
    let check = |plan: Plan, bits| {
        let label = Label("Note", Rc::default());
        let mut inputs = host(Viewport {
            width: 360.,
            height: 600.,
            font: 17.,
        });
        inputs.platform = Box::new(label.clone());
        let mut engine = uikit(&plan, inputs);
        engine.open("/").unwrap();
        sync_snapshot(&mut engine, &mut Snapshot::default());
        let (_, height, family) = label.1.take().unwrap();
        assert_eq!(height.map(f32::to_bits), Some(bits), "family {family}");
    };
    let app_source = |view: &str| format!("component App:\n  view:\n    {view}\n");
    for tag in ["h4", "h5", "h6"] {
        let view = format!(r#"{tag} "Note" line-height="-exact-tight""#);
        check(compile(&app_source(&view)), 0xa054_0000);
    }
    let section = r#"list listStyle="inset-grouped" height=300:
      section:
        header line-height="-exact-tight":
          text "Note"
        row:
          text "Row""#;
    check(compile(&app_source(section)), 0xa054_0000);
    for family in ["ui-sans-serif", "sans-serif"] {
        let view = format!(
            r#"text "Note" font="-exact-body" font-family="{family}" line-height="-exact-loose""#
        );
        check(compile(&app_source(&view)), 0xa064_8000);
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"name":"A","app":{"name":"A","id":"com.example.a"},"renderer":"uniform"}"#,
    )
    .unwrap();
    let source = app_source(r#"h1 "Note" line-height="-exact-tight""#);
    let plan = contract::compile_path_source(&app.path().join("app.contract"), &source).unwrap();
    check(plan, 0xa024_0000);
}
