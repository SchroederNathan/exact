use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};
use exact_scene::KernelBorderStyle as Style;

#[cfg(exact_android_border_patterns)]
mod wire;

const CHART: &str = r##"component App:
  state stage = 0
  action next:
    stage = stage + 1
  view:
    column width=232 height=100:
      button "Next" testId="next" press=next
      view position="absolute" top=70 left=0 right=0 height=0 opacity=0.45 testId="average"
        border-top-style=(stage == 1 ? "dotted" : (stage == 2 ? "solid" : "dashed"))
        border-top-width=1 border-top-color="#174a99"
"##;

fn boot(plan: &exact_plan::Plan) -> Result<Session, String> {
    Session::boot(
        &plan.encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
}

#[test]
fn android_style_tags_follow_the_scene() {
    let source = include_str!("../app/src/main/java/exact/android/borders/BorderPatterns.kt");
    for (name, tag) in [("DOTTED", Style::Dotted), ("DASHED", Style::Dashed)] {
        let declaration = format!("const val {name} = {}", tag as u32);
        assert!(
            source.lines().any(|s| s.ends_with(&declaration)),
            "{declaration}"
        );
    }
    let magic = format!("const val EXBP = 0x{:08X}", u32::from_le_bytes(*b"EXBP"));
    assert!(source.lines().any(|s| s.ends_with(&magic)), "{magic}");
}

#[test]
fn canvas_selection_covers_each_branch_but_drops_plain_borders() {
    let plain = CHART.replace("dashed", "solid").replace("dotted", "solid");
    for (source, selected) in [(CHART, true), (&plain, false)] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(exact_core_link::plan_uses_border_patterns(&plan), selected);
        #[cfg(all(exact_native, exact_android_canvas))]
        assert_eq!(
            exact_core_link::emit(&plan)
                .unwrap()
                .contains("exact_android_border_patterns"),
            selected
        );
        let session = boot(&plan);
        if selected && !cfg!(exact_android_border_patterns) {
            let reason = session.err().expect("pattern presenter omitted");
            assert!(reason.contains("exact_android_border_patterns"), "{reason}");
        } else {
            session.unwrap();
        }
    }
}

#[cfg(exact_android_border_patterns)]
#[test]
fn paint_only_pattern_edits_reach_the_same_chart_marker_and_retire_cleanly() {
    let mut session = boot(&contract::compile(CHART).unwrap()).unwrap();
    let mut scene = wire::Mirror::default();
    let mut marker = None;
    for expected in [
        Style::Dashed as u32,
        Style::Dotted as u32,
        0,
        Style::Dashed as u32,
    ] {
        if marker.is_some() {
            let button = scene.by_test_id("next").unwrap();
            assert!(session.press(scene.revision, button, scene.nodes[&button].generation, 1));
        }
        let delta = session.take_and_acknowledge_delta().unwrap();
        scene.apply(&delta);
        let id = scene.by_test_id("average").unwrap();
        assert_eq!(*marker.get_or_insert(id), id);
        let node = &scene.nodes[&id];
        assert_eq!(node.border_widths, [1., 0., 0., 0.]);
        assert_eq!(node.border_colors[0], 0xff174a99);
        assert_eq!(node.border_styles, expected);
        assert_eq!(node.border_radius_y, [0.; 4]);
        assert_eq!(delta.windows(4).any(|v| v == b"EXBP"), expected != 0);
    }
}

#[cfg(exact_android_border_patterns)]
#[test]
fn mixed_edges_keep_side_order_and_elliptical_radii() {
    let plan = contract::compile(
        r##"component App:
  view:
    view testId="box" width=180 height=90 border-radius="25%"
      border-width=4 border-top-style="solid" border-left-style="solid" border-color="#174a99"
      border-right-style="dotted" border-bottom-style="dashed"
"##,
    )
    .unwrap();
    let mut session = boot(&plan).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let node = &scene.nodes[&scene.by_test_id("box").unwrap()];
    assert_eq!(node.border_widths, [4.; 4]);
    assert_eq!(
        node.border_styles.to_le_bytes(),
        [0, Style::Dotted as u8, Style::Dashed as u8, 0]
    );
    assert_ne!(node.frame[2], node.frame[3]);
    assert_eq!(node.border_radius_y, [node.frame[3] / 4.; 4]);
}
