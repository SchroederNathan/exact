//! A kept failure can arrive on any entry that runs an engine turn.
use super::*;

#[test]
fn a_kept_refusal_reaches_the_writer_on_the_entry_that_adopts_it() {
    use exact_collection_door::Collections;
    use exact_engine_api::{Reply, ShownInputs};
    use std::time::Instant;

    let app = clock_fixture(
        r#"type Note = { id: string, title: string }
source buy() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
collection notes: Note key id origin:
  order (id)
component App:
  state reason = ""
  state handled = 0
  mutation bought as shape string
    keep 5m
    on failed(e):
      reason = e.code
      handled = handled + 1
      write notes.put(Note(id="one", title=e.code))
  action buy:
    send bought = buy()
  view:
    column:
      image "https://shop.example/cover" testId="cover"
      button "Buy" press=buy testId="buy"
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
"#,
    );
    for entry in [
        "restart",
        "post",
        "http",
        "shown",
        "pump",
        "image",
        "publication",
        "window",
    ] {
        let (raw, dir, wakes) = mounted_with_wakes(&app);
        let view = unsafe { &mut *raw.cast::<Presentation>() };
        view.started
            .app()
            .set_kept_folder(dir.path().join("orders"));
        let end = Instant::now() + Duration::from_secs(10);
        let wait = || {
            wakes
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("{entry} waiting for the worker: {e}"));
        };
        extern "C" fn now() -> f64 {
            50_000.
        }
        unsafe {
            assert!(exact_origin_view_live_clock(raw, now));
            open(raw, true);
        }
        let view = unsafe { &mut *raw.cast::<Presentation>() };
        while view.started.engine.0.collection_opening() {
            wait();
            view.pump();
        }
        let revision = unsafe { Box::from_raw(exact_origin_view_take(raw).cast::<Revision>()) };
        let button = unsafe { target(raw, &revision, "buy") };
        let mut size = {
            let cover = unsafe { target(raw, &revision, "cover") };
            exact_image_api::ImageSize {
                session: revision.header.session,
                revision: cover.revision,
                node: cover.node,
                generation: cover.generation,
                width: 40.,
                height: 20.,
                source: "https://shop.example/cover".into(),
            }
        };
        let view = unsafe { &mut *raw.cast::<Presentation>() };
        assert!(view.post_input(button, Event::Press { node: button.node }));
        assert!(view.run_engine());
        let engine = &mut view.started.engine.0;
        let work = loop {
            if let Some(work) = engine.take_work().pop() {
                break work;
            }
            wait();
        };
        let refusal = Reply::Response {
            status: 400,
            headers: vec![],
            body: vec![],
        };
        engine.deliver(&work.capability, refusal);
        if matches!(entry, "restart" | "publication") {
            let folder = dir.path().join("orders");
            let saved = || {
                std::fs::read_dir(&folder).unwrap().find_map(|file| {
                    let path = file.unwrap().path();
                    let record = exact_kept::decode(&std::fs::read_to_string(&path).ok()?)?;
                    (path == folder.join(&record.id)).then_some(record)
                })
            };
            while saved().unwrap().phase != exact_kept::Phase::Failed {
                wait();
            }
            assert!(!saved().unwrap().seen);
            if entry == "publication" {
                use exact_collection_door::{CollectionReply, OriginWindow};
                // Only a collection answer can run the handler before the session ends.
                loop {
                    engine.read_again();
                    let read = engine.take_collection_work().pop().unwrap();
                    let rows = OriginWindow {
                        head: Default::default(),
                        rows: vec![],
                    };
                    assert_eq!(
                        engine
                            .deliver_collection(&read.capability, CollectionReply::Read(Ok(rows))),
                        Verdict::Accepted
                    );
                    if engine.slot("handled") == Some(&Value::Number(1.)) {
                        break;
                    }
                    wait();
                }
                view.post_released();
            }
            unsafe { exact_origin_view_free(raw) };
            let (raw, wakes) = mount_in(&app, dir.path(), 2);
            let view = unsafe { &mut *raw.cast::<Presentation>() };
            if entry == "restart" {
                view.started.app().set_kept_folder(&folder);
            }
            unsafe {
                assert!(exact_origin_view_live_clock(raw, now));
                open(raw, true);
            }
            let view = unsafe { &mut *raw.cast::<Presentation>() };
            let wake = || {
                wakes
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                    .unwrap()
            };
            if entry == "publication" {
                // Read the database without replaying any saved outcome.
                while view.started.engine.0.collection_opening() {
                    wake();
                    view.pump();
                }
                let rows = view.runner_slot("notes").unwrap();
                assert!(
                    matches!(rows, Value::List(rows) if matches!(rows.as_slice(), [Value::Record(fields)] if fields[1] == Value::str("error"))),
                    "lost edit on restart: {rows:?}"
                );
                unsafe { exact_origin_view_free(raw) };
                continue;
            }
            // Let the storage wake win, withholding the writer's first read.
            let engine = &mut view.started.engine.0;
            engine.take_shared_settings();
            while engine.engine().kept_storage_waits() {
                wake();
                engine.take_shared_settings();
            }
            assert!(engine.take_work().is_empty());
            assert!(engine.pop_window_intent().is_none());
            assert!(engine.collection_opening());
            assert_eq!(engine.slot("handled"), Some(&Value::Number(0.)));
            assert!(!saved().unwrap().seen);
            loop {
                view.pump();
                let engine = &view.started.engine.0;
                if let Some(Value::List(rows)) = engine.slot("notes") {
                    if !rows.is_empty() && engine.unsaved() == 0 && saved().is_none() {
                        assert_eq!(engine.slot("handled"), Some(&Value::Number(1.)));
                        assert!(
                            matches!(rows.as_slice(), [Value::Record(fields)] if fields[1] == Value::str("error"))
                        );
                        break;
                    }
                }
                wake();
            }
            unsafe { exact_origin_view_free(raw) };
            continue;
        }
        let poll = || unsafe {
            windows::exact_origin_view_take_window_intent(
                raw,
                &mut ptr::null(),
                &mut 0,
                &mut ptr::null(),
                &mut 0,
                &mut false,
                &mut 0,
            );
        };
        let identity = engine.shown_identity();
        loop {
            wait();
            let view = unsafe { &mut *raw.cast::<Presentation>() };
            match entry {
                "post" => assert!(view.post_navigation(Event::Clock { by_ms: Some(0.) })),
                "http" => {
                    view.call(|engine| Ok(engine.take_work())).unwrap();
                }
                "image" => {
                    size.width += 1.;
                    assert!(view.image_sizes(std::slice::from_ref(&size)));
                }
                "window" => poll(),
                "shown" => {
                    let engine = &mut view.started.engine.0;
                    let before = engine.next_turn_index();
                    assert_eq!(
                        engine.post_shown(
                            identity,
                            button.revision,
                            button.generation,
                            Event::Press { node: button.node }
                        ),
                        Verdict::Queued
                    );
                    assert_eq!(before, engine.next_turn_index());
                    view.run_engine();
                }
                _ => view.pump(),
            }
            let view = unsafe { &mut *raw.cast::<Presentation>() };
            let engine = &mut view.started.engine.0;
            if engine.slot("reason") == Some(&Value::str("error")) {
                assert_eq!(engine.unsaved(), 1, "{entry} lost the refusal");
                if matches!(entry, "window" | "image") {
                    assert_eq!(engine.turns(0).len(), 1, "{entry} keeps only the last turn");
                }
                assert!(
                    engine.take_collection_work().is_empty(),
                    "{entry} left the edit unposted"
                );
                if entry == "window" {
                    engine.read_again();
                    poll();
                    let view = unsafe { &mut *raw.cast::<Presentation>() };
                    let engine = &mut view.started.engine.0;
                    assert_eq!(
                        engine.take_collection_work().len(),
                        1,
                        "idle poll posted work"
                    );
                }
                break;
            }
        }
        unsafe { exact_origin_view_free(raw) };
    }
}
