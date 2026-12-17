#[test]
fn projects_listeners_and_delivers_to_the_shown_generation() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let plan = contract::compile(
        r#"component App:
  state distance = 0
  state speed = 0
  action drag(dx: number, dy: number):
    distance = distance + dx - dy
  action settle(vx: number, vy: number):
    speed = vx - vy
  action restore:
    distance = 0
  view:
    column pan=drag panrelease=settle pancancel=restore touch-action="pan-y" height=80:
      text `Pan ${distance} at ${speed}`
"#,
    )
    .unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let delta = session.take_and_acknowledge_delta().unwrap();
    let start = delta.windows(4).position(|w| w == b"MOTN").unwrap();
    let word = |i| u32::from_le_bytes(delta[start + i..start + i + 4].try_into().unwrap());
    assert_eq!(word(4), 1);
    let node = word(8);
    assert_eq!(word(20), 3 | 4 | 8 | 16);
    let revision = session.snapshot().header.revision;
    let generation = session.snapshot().item(node).unwrap().node.generation;
    assert!(!session.native_event(revision, node, generation + 1, 29, "100,0".into(), 0));
    assert!(session.take_delta().is_none());

    let expect = |delta: &[u8], text: &str| {
        assert!(
            delta.windows(text.len()).any(|s| s == text.as_bytes()),
            "missing {text}"
        );
    };
    assert!(session.native_event(revision, node, generation, 29, "23,2".into(), 1));
    expect(
        &session.take_and_acknowledge_delta().unwrap(),
        "Pan 21 at 0",
    );

    // ACTION_UP posts the final movement and velocity against the same displayed revision.
    let revision = session.snapshot().header.revision;
    assert!(session.native_event(revision, node, generation, 29, "-1.5,3".into(), 2));
    expect(session.take_delta().unwrap(), "Pan 16.5 at 0");
    assert!(session.native_event(revision, node, generation, 16, "470,-30".into(), 2));
    assert!(session.acknowledge_in_flight());
    expect(
        &session.take_and_acknowledge_delta().unwrap(),
        "Pan 16.5 at 500",
    );

    let revision = session.snapshot().header.revision;
    assert!(session.native_event(revision, node, generation, 29, "5,0".into(), 3));
    assert!(session.native_event(revision, node, generation, 37, String::new(), 4));
    expect(
        &session.take_and_acknowledge_delta().unwrap(),
        "Pan 0 at 500",
    );
}
