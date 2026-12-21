use super::*;
use exact_windows::{Display, Held, Input};
use std::{sync::mpsc, time::Duration};

fn listing(
    names: &[String],
) -> (
    tempfile::TempDir,
    Display<DirectoryCalls>,
    mpsc::Receiver<String>,
) {
    let temp = tempfile::tempdir().unwrap();
    for name in names {
        fs::write(temp.path().join(name), "").unwrap();
    }
    let (wake, wait) = mpsc::channel();
    let calls = Folder::open(temp.path()).unwrap().worker().unwrap();
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, move || {
        let _ = wake.send(());
    })
    .unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    while app.host.unanswered() > 0 {
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    }
    let (copy, receive) = mpsc::channel();
    app.host
        .on_copy(move |value| copy.send(value.to_owned()).unwrap());
    (temp, app, receive)
}

fn key(app: &mut Display<DirectoryCalls>, name: &'static str, held: Held) {
    app.dispatch(Input::Stroke(name, held, false), |frame, _| Ok(frame))
        .unwrap();
}

#[test]
fn seeded_range_copy_refuses_an_oversize_selection_without_truncating() {
    let names: Vec<_> = (0..PAGE)
        .map(|i| format!("{i:03}-{}", "x".repeat(166)))
        .collect();
    let (_root, mut app, receive) = listing(&names);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    key(&mut app, "a", ctrl);
    key(&mut app, "c", ctrl);
    press(&mut app, "copy-range");
    assert!(receive.try_recv().is_err());
    key(
        &mut app,
        "ArrowUp",
        Held {
            shift: true,
            ..Held::default()
        },
    );
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[..PAGE - 1].join("\n"));
}

#[test]
fn seeded_range_copy_tracks_the_filtered_page_and_rejects_a_stale_selection() {
    let names: Vec<_> = (0..=PAGE).map(|i| format!("星 {i:03}.md")).collect();
    let (_root, mut app, receive) = listing(&names);
    let show = |frame, _| Ok(frame);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    key(&mut app, "End", Held::default());
    key(&mut app, "ArrowUp", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(
        receive.try_recv().unwrap(),
        names[PAGE - 2..PAGE].join("\n")
    );
    let stale = app.targets().capture(Input::Stroke("c", ctrl, false));
    let button = app.host.find("copy-range").unwrap();
    let rect = app
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|control| control.node == button)
        .unwrap()
        .rect;
    let (x, y) = (rect.x + 8, rect.y + 8);
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "Home", shift);
    app.dispatch(Input::Up(x, y), show).unwrap();
    app.deliver(stale, show).unwrap();
    assert!(receive.try_recv().is_err());
    assert!(app.host.presented().unwrap().controls.len() < PAGE);
    assert_eq!(
        app.host.text("range-count").as_deref(),
        Some("128 selected on this page")
    );
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[..PAGE].join("\n"));
    key(&mut app, "Escape", Held::default());
    key(&mut app, "c", ctrl);
    assert!(receive.try_recv().is_err());
    key(&mut app, "a", ctrl);
    press(&mut app, "copy-range");
    assert_eq!(receive.try_recv().unwrap(), names[..PAGE].join("\n"));

    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    for filter in [" 01", "", " 01"] {
        let edit = draft.replace(0..draft.units(), filter).unwrap().unwrap();
        app.deliver(app.targets().edit(edit), show).unwrap();
        assert!(app.host.find("range-count").is_none());
        key(&mut app, "c", ctrl);
        assert!(receive.try_recv().is_err());
    }
    key(&mut app, "Home", Held::default());
    key(&mut app, "End", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[10..20].join("\n"));
    key(&mut app, "ArrowUp", Held::default());
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[18]);
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "ArrowUp", shift);
    assert!(app.host.find("range-count").is_none());
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[18]);
}
