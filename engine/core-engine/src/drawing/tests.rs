use super::*;
use exact_engine_api::{Calls, Draws, Engine, Event, Metrics, Reply, StyledPlatform, Viewport};

struct Fixed;
impl StyledPlatform for Fixed {
    fn measure(&self, _r: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(40.0, 16.0, 12.0)
    }
}

#[test]
fn take_cancelled_settles_canvas_resource_and_wakes_draws() {
    let source = "\
type Reading = {
  value: number,
}
component App
  state k = 1
  resource r = readData(k) as shape Reading else empty()
  action bump
    k = k + 1
  view
    column width=200 height=200
      button \"Bump\" press=bump testId=\"bump\"
      canvas surface=chart(r.value) width=120 height=80
";
    let plan = contract::compile(source).unwrap();
    let core = CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: Viewport {
                width: 200.0,
                height: 200.0,
                font: 16.0,
            },
            platform: Box::new(Fixed),
            column: exact_core_plan::StyleColumn::Web,
        },
    )
    .unwrap();
    let mut session = exact_engine_api::DrawSession::new(1);
    let mut engine = CoreDrawing::new(core, session.advance(), &["chart"], 1.0).unwrap();
    engine.open("/").unwrap();
    let pub1 = engine
        .take_canvas_revision()
        .unwrap()
        .expect("initial canvas revision");
    assert_eq!(
        engine.acknowledge_canvas(&pub1.acknowledgement),
        Verdict::Accepted
    );

    // First call is issued: Canvas draw waits on resource `r` (pending == 1).
    let calls1 = engine.take_calls();
    assert_eq!(calls1.len(), 1);
    assert!(
        engine.take_draws().unwrap().is_empty(),
        "canvas must wait while resource `r` has an in-flight call"
    );

    // Change resource argument `k` to cancel the first call and issue a replacement.
    let Answered::Node(Some(btn)) = engine
        .sync(Question::Find {
            test_id: "bump".into(),
        })
        .unwrap()
    else {
        panic!("missing bump button");
    };
    assert_eq!(engine.post(Event::Press { node: btn }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let cancelled = engine.take_cancelled();
    assert_eq!(cancelled.len(), 1, "previous ticket must be cancelled");
    let calls2 = engine.take_calls();
    assert_eq!(calls2.len(), 1, "replacement call must be issued");
    assert!(
        engine.take_draws().unwrap().is_empty(),
        "canvas waits for the replacement call"
    );

    // Deliver only the replacement call (cancelled ticket needs no reply).
    assert_eq!(
        engine.deliver(
            &calls2[0].capability,
            Reply::Called(Ok(exact_plan::Value::record(vec![
                exact_plan::Value::Number(42.0)
            ])
            .to_bytes()))
        ),
        Verdict::Accepted
    );
    let draws = engine.take_draws().unwrap();
    assert_eq!(
        draws.len(),
        1,
        "cancelled ticket must not wedge Canvas draws once replacement settles"
    );
    // Deliver draw list so a drawing-only revision publishes, then refuse it and trigger a
    // simultaneous core scene change before taking the next canvas revision.
    assert_eq!(
        engine.deliver(
            &draws[0].capability,
            Reply::Drawn(Ok(exact_engine_api::DrawList {
                lists: Vec::new(),
                wants_frame: false,
            }))
        ),
        Verdict::Accepted
    );
    let pub_draw = engine
        .take_canvas_revision()
        .unwrap()
        .expect("drawing-only revision");
    assert!(engine.drawing_only());
    let identity = &pub_draw.drawings[0].identity;
    let mounted = pub1
        .scene
        .nodes
        .iter()
        .find(|n| n.node == identity.node)
        .unwrap();
    assert_eq!(identity.generation, mounted.generation);
    assert!(mounted.y > 0.);
    let content = pub_draw.drawings[0].content;
    assert_eq!((content.x, content.y), (0., 0.));
    assert_eq!(
        (content.width, content.height),
        (mounted.width, mounted.height)
    );
    assert_eq!(
        engine.refuse_canvas(&pub_draw.acknowledgement),
        Verdict::Accepted
    );
    // Now trigger a core scene change while `self.whole == true`.
    assert_eq!(engine.post(Event::Press { node: btn }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let pub_whole = engine
        .take_canvas_revision()
        .unwrap()
        .expect("whole resync revision after refuse_canvas + core scene change");
    assert_eq!(
        pub_whole.scene.header.whole, 1,
        "refused drawing-only revision + core scene change must publish a whole revision"
    );
    assert_eq!(
        engine.acknowledge_canvas(&pub_whole.acknowledgement),
        Verdict::Accepted
    );
}
