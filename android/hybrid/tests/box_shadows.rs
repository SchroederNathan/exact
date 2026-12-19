use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};

#[cfg(all(exact_native, exact_android_shadows))]
mod wire;

const BADGE: &str = r##"component App:
  state stage = 0
  action advance:
    stage = stage + 1
  view:
    column:
      button "Next" testId="next" press=advance
      view testId="chip" width=80 height=44 border-radius=18 overflow="hidden"
        box-shadow=(stage == 0 ? "0 1px 3px light-dark(#0000000A, #0000004D)" : (stage == 1 ? "2px 4px 5px -1px #428AFF80, inset 0 1px 2px #FFFFFF" : "none"))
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
fn android_selects_shadow_paint_only_for_active_styles() {
    let flat = BADGE.split("box-shadow=").next().unwrap().to_owned() + "box-shadow=\"none\"\n";
    for (source, linked) in [(flat.as_str(), false), (BADGE, true)] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(exact_core_link::plan_uses_box_shadow(&plan), linked);
        #[cfg(all(exact_native, exact_android_canvas))]
        assert_eq!(
            exact_core_link::emit(&plan)
                .unwrap()
                .contains("exact_android_shadows"),
            linked
        );
        let session = boot(&plan);
        if linked && !cfg!(all(exact_native, exact_android_shadows)) {
            let message = session.err().expect("shadow presenter missing");
            assert!(message.contains("exact_android_shadows"), "{message}");
        } else {
            session.unwrap();
        }
    }
}

#[cfg(all(exact_native, exact_android_shadows))]
#[test]
fn paint_only_changes_replace_ordered_shadows_then_clear_the_same_box() {
    let mut app = boot(&contract::compile(BADGE).unwrap()).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&app.take_and_acknowledge_delta().unwrap());
    let id = scene.by_test_id("chip").unwrap();
    let button = scene.by_test_id("next").unwrap();
    let gen = scene.nodes[&id].generation;
    let (dark, first) = scene.nodes[&id].shadow.as_ref().unwrap();
    assert!(!*dark);
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].offset_y, first[0].blur), (1., 3.));
    assert_eq!((first[0].light_rgba, first[0].dark_rgba), (10, 77));
    assert!(app.set_dark(true));
    scene.apply(&app.take_and_acknowledge_delta().unwrap());
    assert!(scene.nodes[&id].shadow.as_ref().unwrap().0);
    for layers in [2, 0] {
        assert!(app.press(scene.revision, button, scene.nodes[&button].generation, 1));
        let bytes = app.take_and_acknowledge_delta().unwrap();
        scene.apply(&bytes);
        assert_eq!(scene.by_test_id("chip"), Some(id));
        assert_eq!(scene.nodes[&id].generation, gen);
        let shadow = scene.nodes[&id].shadow.as_ref();
        if layers == 0 {
            assert!(shadow.is_none());
            assert!(!bytes.windows(4).any(|v| v == b"EXSH"));
        } else {
            let (_, rows) = shadow.unwrap();
            assert_eq!(rows.len(), layers);
            assert!(!rows[0].inset && rows[1].inset);
            assert_eq!(rows[0].spread, -1.);
            assert_eq!(rows[0].light_rgba, 0x428aff80);
        }
    }
}
