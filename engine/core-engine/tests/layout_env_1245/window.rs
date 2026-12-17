use super::*;
use exact_engine_api::{InsetViewport, WindowInsets};

fn insets(top: f32) -> SafeAreaInsets {
    SafeAreaInsets {
        top,
        ..Default::default()
    }
}

#[test]
fn window_content_and_display_do_not_follow_view_clearance() {
    let plan = compile(
        r#"
component App
  view
    column padding-top=100
      column height="var(--exact-window-content-safe-area-inset-top, 1px)" testId="content"
      column height="var(--exact-screen-safe-area-inset-top, 9px)" testId="screen"
      column height="env(safe-area-inset-top)" testId="view"
"#,
    );
    let viewport = sample_at(720., 620.).viewport();
    let mut engine = CoreEngine::new(&plan, 1, host(viewport)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    for (content, screen, view) in [
        (None, None, 12.),
        (Some(0.), Some(0.), 12.),
        (Some(58.5), Some(0.), 12.),
        (Some(58.5), Some(32.), 12.),
        (Some(58.5), Some(32.), 82.),
        (Some(58.5), None, 82.),
        (None, None, 0.),
    ] {
        let extra = WindowInsets {
            content: content.map(insets),
            screen: screen.map(insets),
        };
        assert_eq!(
            engine.resize_with_window_insets(viewport, insets(view), extra),
            Verdict::Accepted
        );
        sync_snapshot(&mut engine, &mut scene);
        for (name, expected) in [
            ("content", content.unwrap_or(1.)),
            ("screen", screen.unwrap_or(9.)),
            ("view", view),
        ] {
            assert_eq!(node_frame(&mut engine, &scene, name).3, expected, "{name}");
        }
        let pass = engine.viewport_layout_pass();
        let bad = WindowInsets {
            content: Some(insets(f32::NAN)),
            ..extra
        };
        assert_eq!(
            engine.resize_with_window_insets(viewport, insets(14.), bad),
            Verdict::AppRefused
        );
        assert_eq!(
            engine.resize_with_window_insets(viewport, insets(view), extra),
            Verdict::Idle
        );
        assert_eq!(engine.viewport_layout_pass(), pass);
        assert!(engine.take_revision().unwrap().is_none());
    }
}
