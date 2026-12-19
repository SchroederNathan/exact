use super::*;

#[test]
fn worker_orders_shown_inputs_by_admission() {
    unsafe extern "C" fn zero() -> f64 {
        0.
    }
    let plan = contract::compile(
        r#"component App
  state disabled = false
  state sent = 0
  action expire
    disabled = true
  action send
    sent = sent + 1
  task alarm mount
    after(5, expire)
  view
    column
      button "Send" press=send disabled=disabled
      input submit=send disabled=disabled aria-label="Send"
      text `sent:${sent} disabled:${disabled}`
"#,
    )
    .unwrap()
    .encode();
    for (press, submit, sent) in [
        (Some(4.), None, 1),
        (Some(5.), None, 0),
        (Some(6.), None, 0),
        (None, Some(4.), 1),
        (None, Some(5.), 0),
        (None, Some(6.), 0),
        (Some(3.), Some(4.), 2),
        (Some(3.), Some(5.), 1),
    ] {
        // Install the host clock before the first sample, then hold the worker
        // inside its publication wake until every input has entered the mailbox.
        let (start, wait) = std::sync::mpsc::channel();
        let bytes = plan.clone();
        let mut session = WorkerSession::start(
            move |_| {
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                let engine = core_engine(
                    &bytes,
                    1,
                    Box::new(crate::tests::Measured),
                    Viewport {
                        width: 390.,
                        height: 700.,
                        font: 17.,
                    },
                )?;
                // AppKit registers the field receivers in WorkerSession::start.
                #[cfg(not(exact_host_appkit))]
                let engine = mac::install_inputs(engine, &Default::default())?;
                Ok(engine)
            },
            true,
            700.,
        );
        let raw = ptr::from_mut(&mut session).cast();
        let wake = unsafe { attach_wake(raw) };
        let held = wake.count.lock().unwrap();
        assert!(unsafe { exact_worker_live_clock(raw, zero) });
        start.send(()).unwrap();
        let first = session.take_waiting_ms(5000).expect("first publication");
        let shown = session.shown().unwrap();
        let target = |flag| {
            let n = first.nodes.iter().find(|n| n.flags & flag != 0).unwrap();
            Target::new(first.header.revision, n.node, n.generation)
        };
        let clock = session.clock.clone();
        let advance = |ms| clock.lock().unwrap().last_ms = ms;
        let mut queued = false;
        assert!(unsafe { exact_worker_acknowledge(raw, &receipt(&first)) });
        if let Some(at) = press {
            advance(at);
            let button = target(exact_scene::flag::PRESSABLE);
            assert!(unsafe { exact_worker_press(raw, &button, &shown, &mut queued) } && queued);
        }
        if let Some(at) = submit {
            advance(at);
            let field = target(exact_scene::flag::FIELDSUBMIT);
            assert!(unsafe { exact_worker_submit(raw, &field, &shown, &mut queued) } && queued);
        }
        advance(10.);
        drop(held);

        let turns = session.worker.as_ref().unwrap().turns(0).unwrap();
        let revision = session.drain_mailbox().unwrap();
        assert!(session.error.is_empty(), "{}", session.error);
        let at = submit.or(press).unwrap();
        let expected = format!("sent:{sent} disabled:{}", at >= 5.);
        assert!(
            revision_texts(&revision).contains(&expected),
            "press {press:?}, Return {submit:?}: expected {expected}"
        );
        // The first turn can advance the floor past the next input's cutoff.
        let arrival = turns.last().unwrap().arrival.unwrap();
        let floor = if press.is_some() && submit.is_some() {
            10.
        } else {
            at
        };
        assert_eq!((arrival.ms(), arrival.observed_ms()), (floor, Some(10.)));
        let arm = session.meta.0.lock().unwrap().armed_deadline;
        assert_eq!(arm.map(|a| a.time.at_ms), (at < 5.).then_some(5.));
        if let Some(arm) = arm {
            assert!(unsafe { exact_worker_acknowledge(raw, &receipt(&revision)) });
            assert!(unsafe { exact_worker_wake(raw, &arm, 10., &mut queued) } && queued);
            session.worker.as_ref().unwrap().turns(0).unwrap();
            let expired = session.drain_mailbox().unwrap();
            assert!(revision_texts(&expired).contains(&format!("sent:{sent} disabled:true")));
            assert!(session.meta.0.lock().unwrap().armed_deadline.is_none());
        }
    }
}

#[cfg(exact_native)]
#[test]
fn worker_keeps_the_issuing_field_revision_through_reveal() {
    let plan = contract::compile(crate::tests::REVEAL_FIELD)
        .unwrap()
        .encode();
    let mut engine = core_engine(
        &plan,
        1,
        Box::new(crate::tests::Measured),
        Viewport {
            width: 390.,
            height: 700.,
            font: 17.,
        },
    )
    .unwrap();
    engine.install_field_policy();
    engine.set_captured_mode(true, true);
    engine.open("/").unwrap();
    let first = engine.take_revision().unwrap().unwrap();
    let shown = engine.shown_identity();
    assert_eq!(engine.acknowledge(receipt(&first)), Verdict::Accepted);
    let field = first
        .nodes
        .iter()
        .find(|n| n.kind == exact_scene::Kind::Field as u32)
        .unwrap();
    let button = first
        .nodes
        .iter()
        .find(|n| n.flags & exact_scene::flag::PRESSABLE != 0)
        .unwrap();
    let mut worker = WorkerCore {
        loaded: Loaded::with_turn_count(engine, Faults::default(), BODY_CEILING, |e| {
            e.next_turn_index() as usize
        }),
        meta: Default::default(),
        fixtures_rx: Default::default(),
        clock: Arc::new(Mutex::new(SharedClock::new())),
        pending_signals: Default::default(),
        pending_shown: Default::default(),
        pending_kept_seed: Default::default(),
        #[cfg(exact_host_appkit)]
        requests: Default::default(),
        recovery: mac::Recovery::Ready,
        deadline_changed: false,
        #[cfg(exact_mac_modules)]
        modules: Default::default(),
        live_scroll_nodes: Default::default(),
        live_exchanges: Default::default(),
    };
    let post = |worker: &mut WorkerCore, generation, input| {
        worker.pending_shown.lock().unwrap().push_back(shown);
        let event = Event::Shown {
            revision: first.header.revision,
            generation,
            input: Box::new(input),
        };
        assert_eq!(worker.post_worker(event, None).unwrap(), Verdict::Queued);
    };
    post(
        &mut worker,
        button.generation,
        Event::Press { node: button.node },
    );
    assert_eq!(worker.run(), Verdict::Accepted);
    let next = worker.loaded.engine.take_revision().unwrap().unwrap();
    post(
        &mut worker,
        field.generation,
        Event::Text {
            node: field.node,
            text: "delayed-edit".into(),
        },
    );
    assert_eq!(worker.acknowledge(receipt(&next)), Verdict::Accepted);
    assert_eq!(worker.run(), Verdict::Accepted);
    let engine = &worker.loaded.engine;
    let turn = engine.latest_turn().unwrap();
    let Cause::Event(Event::Shown { input, .. }) = &turn.cause else {
        panic!("expected shown edit")
    };
    assert!(matches!(input.as_ref(), Event::Text { text, .. } if text.is_empty()));
    assert!(!turn.writes[0].value.contains("delayed-edit"));
    assert_eq!(
        engine.state(&["draft".into()]).unwrap(),
        [r#""delayed-edit""#]
    );
}
