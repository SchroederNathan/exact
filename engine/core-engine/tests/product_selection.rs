//! A selected native product with an input handler but no selection receiver.
#![cfg(all(exact_native, exact_core_product, not(exact_selection_events)))]

use exact_core_engine::{CoreEngine, HostInputs};
use exact_engine_api::{
    Acknowledgement, Engine, Event, Metrics, StyledPlatform, Verdict, Viewport,
};
use exact_scene::{NativeEvent, Snapshot, Target};

#[test]
fn unselected_editor_events_do_not_reach_the_input_handler() {
    struct Measure;
    impl StyledPlatform for Measure {
        fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
            Metrics::new(10., 16., 12.)
        }
    }
    let plan = contract::compile(include_str!(
        "../../core-link/tests/fixtures/products/field.contract"
    ))
    .unwrap();
    let inputs = HostInputs {
        viewport: Viewport {
            width: 320.,
            height: 640.,
            font: 16.,
        },
        platform: Box::new(Measure),
        column: exact_core_plan::StyleColumn::Web,
    };
    let links = include!("../../core-link/tests/fixtures/products/field.expr");
    let mut engine = CoreEngine::selected(plan, 1, inputs, links).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let revision = engine.take_revision().unwrap().unwrap();
    let h = revision.header;
    scene.apply(&revision).unwrap();
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    let field = scene.tables().roots[0];
    let target = Target::new(
        h.revision,
        field,
        scene.item(field).unwrap().node.generation,
    );
    for kind in [NativeEvent::RangeReplacement, NativeEvent::SelectionChange] {
        let event = Event::Native {
            target,
            kind,
            request: 1,
            value: "0 1 none change\nx".into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Dropped, "{kind:?}");
        assert!(engine.take_revision().unwrap().is_none());
    }
}
