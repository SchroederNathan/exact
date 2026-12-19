use super::*;

#[test]
fn link_drag_actions_require_a_source_offer() {
    let source = r#"
component App:
  state phase = ""
  action record(name: string):
    phase = phase + name
  view:
    column:
      link href="/detail" draggable=true dataTransfer=DataTransfer(text="Peak") dragstart=record("start") dragend=record("end") testId="card":
        text "Peak"
      text phase testId="phase"
"#;
    #[cfg(exact_native)]
    {
        use exact_scene::{DragOffer, NativeEvent, Target};
        for attr in [
            "",
            r#"disabled=(phase == "start")"#,
            r#"inert=(phase == "start")"#,
        ] {
            let app = source.replace("draggable=true", &format!("draggable=true {attr}"));
            let (mut h, _) = host(&contract::compile(&app).unwrap());
            let id = h.node("card");
            let generation = h.scene.item(id).unwrap().node.generation;
            let offer = h.scene.row::<DragOffer>(id).unwrap().0;
            assert_eq!((offer.drag_start, offer.drag_end), (1, 1));
            for (kind, phase) in [
                (NativeEvent::DragStart, "start"),
                (NativeEvent::DragEnd, "startend"),
            ] {
                let revision = h.scene.header.revision;
                assert_eq!(generation, h.scene.item(id).unwrap().node.generation);
                let identity = h.engine.shown_identity();
                let post = |h: &mut Host, generation| {
                    let event = Event::Native {
                        target: Target::new(revision, id, generation),
                        kind,
                        request: 0,
                        value: String::new(),
                    };
                    h.engine.post_shown(identity, revision, generation, event)
                };
                assert_eq!(post(&mut h, generation + 1), Verdict::Queued);
                assert_eq!(h.engine.run(), Verdict::Dropped);
                assert_eq!(post(&mut h, generation), Verdict::Queued);
                assert_eq!(h.engine.run(), Verdict::Accepted);
                h.apply(&Op::Present);
                assert!(
                    h.scene
                        .all_reading_order()
                        .into_iter()
                        .filter_map(|n| h.scene.row::<exact_scene::Text>(n))
                        .any(|(_, s)| s == phase),
                    "{phase}"
                );
            }
        }
        for (without, flags) in [
            ("dragstart=record(\"start\")", (0, 1)),
            ("dragend=record(\"end\")", (1, 0)),
        ] {
            let (mut h, _) = host(&contract::compile(&source.replace(without, "")).unwrap());
            let id = h.node("card");
            let offer = h.scene.row::<DragOffer>(id).unwrap().0;
            assert_eq!((offer.drag_start, offer.drag_end), flags);
        }
    }
    contract::compile(source).unwrap();
    for invalid in [
        source.replace(
            "draggable=true dataTransfer=DataTransfer(text=\"Peak\") ",
            "",
        ),
        source.replace("dragstart=record(\"start\")", "dragstart=record"),
        source.replace("dragend=record(\"end\")", "dragend=record"),
        source.replace("link href=\"/detail\"", "view"),
    ] {
        assert!(contract::compile(&invalid).is_err(), "{invalid}");
    }
}
