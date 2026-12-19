//! Exercise the wire consumed by the hybrid canvas and the session entry used by JNI.

#[cfg(all(exact_android_canvas, exact_native, exact_canvas_images))]
mod wire;

const APP: &str = r#"component App:
  state source = "assets/missing.png"
  state status = "pending"
  action loaded:
    status = "loaded"
  action failed(message: string):
    status = message
  action changePhoto:
    source = "assets/valid.png"
  view:
    column:
      image source width=48 height=48 load=loaded error=failed testId="photo"
      image "exact-vec:missing" width=24 height=24 load=loaded error=failed testId="reserved"
      image ":exact-vec:missing" width=24 height=24 testId="escaped"
      text status testId="status"
      button press=changePhoto testId="change":
        text "Change"
"#;

#[test]
fn only_image_handlers_select_android_image_events() {
    let hello = contract::compile_path(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract"),
    )
    .unwrap();
    assert!(!exact_core_link::plan_uses_images(&hello));
    for (app, expected) in [
        (hello, false),
        (
            contract::compile(&APP.replace("load=loaded error=failed ", "")).unwrap(),
            false,
        ),
        (
            contract::compile(&APP.replace("load=loaded ", "")).unwrap(),
            true,
        ),
        (
            contract::compile(&APP.replace("error=failed ", "")).unwrap(),
            true,
        ),
    ] {
        assert_eq!(exact_core_link::plan_uses_image_events(&app), expected);
    }
}

#[cfg(all(exact_android_canvas, exact_native, exact_canvas_images))]
#[test]
fn android_image_results_reach_only_the_displayed_source() {
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::{SafeAreaInsets, Viewport};
    use exact_scene::NativeEvent;
    use wire::Mirror;

    let plan = contract::compile(APP).unwrap();
    let admission = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
        .admit_on(
            exact_core_plan::AdmissionHost::AndroidCanvas,
            &plan,
            |_, _| {},
        )
        .unwrap();
    assert!(admission.missing.is_empty(), "{:?}", admission.missing);
    exact_core_link::emit_images(&plan).expect("Android product links");
    let mut session = Session::boot(
        &plan.encode(),
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    let apply = |session: &mut Session, scene: &mut Mirror| {
        scene.apply(&session.take_and_acknowledge_delta().expect("scene delta"));
    };
    apply(&mut session, &mut scene);
    let id = scene.by_test_id("photo").unwrap();
    let status = scene.by_test_id("status").unwrap();
    let change = scene.by_test_id("change").unwrap();
    let generation = scene.nodes[&id].generation;
    assert_eq!(scene.nodes[&id].image_url, "assets/missing.png");
    let url = |name| &scene.nodes[&scene.by_test_id(name).unwrap()].image_url;
    assert_eq!(url("reserved"), ":exact-vec:missing");
    assert_ne!(url("reserved"), url("escaped"));
    let send = |session: &mut Session, rev, gen, kind: NativeEvent| {
        session.native_event(rev, id, gen, kind as u32, String::new(), rev)
    };
    assert!(!send(
        &mut session,
        scene.revision,
        generation.wrapping_add(1),
        NativeEvent::ImageError
    ));
    assert!(send(
        &mut session,
        scene.revision,
        generation,
        NativeEvent::ImageError
    ));
    apply(&mut session, &mut scene);
    assert_eq!(scene.nodes[&status].text, "error");

    let old = scene.revision;
    assert!(session.press(old, change, scene.nodes[&change].generation, old));
    let delta = session.take_delta().expect("replacement delta").to_vec();
    scene.apply(&delta);
    assert!(!send(
        &mut session,
        scene.revision,
        generation,
        NativeEvent::ImageError
    ));
    assert!(session.acknowledge_in_flight());
    assert_eq!(scene.nodes[&id].generation, generation);
    assert_eq!(scene.nodes[&id].image_url, "assets/valid.png");
    assert!(!send(
        &mut session,
        old,
        generation,
        NativeEvent::ImageError
    ));
    assert!(send(
        &mut session,
        scene.revision,
        generation,
        NativeEvent::Load
    ));
    apply(&mut session, &mut scene);
    assert_eq!(scene.nodes[&status].text, "loaded");

    let kotlin = include_str!("../app/src/main/java/exact/android/images/ImageResults.kt");
    for (name, event) in [
        ("IMAGE_ERROR", NativeEvent::ImageError),
        ("IMAGE_LOAD", NativeEvent::Load),
    ] {
        assert!(kotlin.contains(&format!("const val {name} = {}\n", event as u32)));
    }
}

#[cfg(all(exact_android_canvas, exact_native, exact_canvas_images))]
mod delivery {
    use super::wire::Mirror;
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::{SafeAreaInsets, Viewport};
    use exact_scene::NativeEvent;

    struct App {
        session: Session,
        scene: Mirror,
    }

    impl App {
        fn open(source: &str) -> Self {
            let plan = contract::compile(source).unwrap().encode();
            let session = Session::boot(
                &plan,
                1,
                Viewport {
                    width: 393.,
                    height: 851.,
                    font: 16.,
                },
                SafeAreaInsets::default(),
                FixedMeasure,
            )
            .unwrap();
            let mut app = Self {
                session,
                scene: Mirror::default(),
            };
            app.publish();
            app
        }

        fn publish(&mut self) {
            while let Some(delta) = self.session.take_and_acknowledge_delta() {
                self.scene.apply(&delta);
            }
            assert_eq!(self.session.last_error(), "");
        }

        fn node(&self, name: &str) -> u32 {
            let ids = self.scene.any_by_test_id(name);
            assert_eq!(ids.len(), 1, "{name}: {ids:?}");
            ids[0]
        }

        fn text(&self, name: &str) -> &str {
            &self.scene.nodes[&self.node(name)].text
        }

        fn target(&self, id: u32) -> (u32, u32) {
            (id, self.scene.nodes[&id].generation)
        }
    }

    #[test]
    fn transparent_siblings_handle_the_same_missing_asset_independently() {
        let mut app = App::open(
            r#"component App:
  state left = 0
  state right = 0
  action leftFailed(message: string):
    left = left + 1
  action rightFailed(message: string):
    right = right + 1
  view:
    column:
      column opacity=0 testId="parent":
        image "assets/missing.png" width=40 height=40 error=leftFailed testId="left"
        image "assets/missing.png" width=40 height=40 error=rightFailed testId="right"
      text `Left ${left}` testId="leftCount"
      text `Right ${right}` testId="rightCount"
"#,
        );
        let parent = app.node("parent");
        let targets = ["left", "right"].map(|name| app.target(app.node(name)));
        assert_eq!(app.scene.nodes[&parent].opacity, Some(0.));
        assert_ne!(targets[0].0, targets[1].0);
        for (index, (id, generation)) in targets.into_iter().enumerate() {
            assert_eq!(app.scene.nodes[&id].parent, parent);
            assert_eq!(app.scene.nodes[&id].image_url, "assets/missing.png");
            assert!(app.session.native_event(
                app.scene.revision,
                id,
                generation,
                NativeEvent::ImageError as u32,
                String::new(),
                1
            ));
            app.publish();
            assert_eq!(app.text("leftCount"), "Left 1");
            assert_eq!(
                app.text("rightCount"),
                if index == 0 { "Right 0" } else { "Right 1" }
            );
        }
    }
}
