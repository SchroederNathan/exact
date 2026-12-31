use super::{native::raw, worker_session, Reply};
use exact_apple_session::app_modules::{exact_push_pending, exact_push_wake};
use exact_engine_api::{Engine, Event, Verdict};

#[test]
fn push_completion_tracks_its_send_while_queued_and_in_flight() {
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/notifications/tests/wake/app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let mut session = worker_session(&plan.encode());
    let mut wake = |body: &[u8]| {
        let (mut start, mut end) = (0, 0);
        unsafe {
            exact_push_wake(
                raw(&mut session),
                body.as_ptr(),
                body.len(),
                &mut start,
                &mut end,
            )
        }
        .then_some((start, end))
    };
    assert!(wake(br#"{"action":"","data":1}"#).is_none());
    assert!(wake(br#"{"data":"1"}"#).is_none());
    let first = wake(br#"{"action":"","data":"1"}"#).unwrap();
    let second = wake(br#"{"action":"approve","data":"2"}"#).unwrap();
    let pending =
        |session: &mut _, (start, end)| unsafe { exact_push_pending(raw(session), start, end) };
    assert!(pending(&mut session, first));
    assert!(
        pending(&mut session, second),
        "waiting behind the first POST"
    );
    for (id, bounds) in [(1, first), (2, second)] {
        let engine = &mut session.engine().unwrap().engine;
        let work = engine.take_work();
        assert_eq!(work.len(), 1);
        assert!(work[0].url.ends_with(&format!("/{id}")));
        assert!(pending(&mut session, bounds));
        let engine = &mut session.engine().unwrap().engine;
        let response = Reply::Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#""ok""#.to_vec(),
        };
        assert_eq!(
            engine.deliver(&work[0].capability, response),
            Verdict::Accepted
        );
        assert!(!pending(&mut session, bounds));
        if id == 1 {
            assert!(pending(&mut session, second));
            let engine = &mut session.engine().unwrap().engine;
            assert_eq!(
                engine.post(Event::Clock { by_ms: Some(1.) }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
        }
    }
}
