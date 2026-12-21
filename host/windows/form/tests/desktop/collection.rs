use super::*;
use exact_windows::{Display, Held, Input};
use std::{fs, time::Duration};

fn search(paths: Vec<PathBuf>) -> (Display<Selection>, Vec<SelectedNote>) {
    let (tx, picked) = mpsc::channel();
    let (wake, rx) = mpsc::channel();
    let plan = contract::compile(include_str!(
        "../../../../../apps/notes/document/search.contract"
    ))
    .unwrap();
    let mut view = Display::with_calls(plan, Selection(paths, tx), (640, 480), 96, move || {
        let _ = wake.send(());
    })
    .unwrap();
    let show = |f, _| Ok(f);
    view.dispatch(Input::Expose, show).unwrap();
    while view.host.unanswered() > 0 {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        view.dispatch(Input::Tick, show).unwrap();
    }
    let notes = picked.try_recv().unwrap();
    assert!(
        view.host.find("row-0").is_some(),
        "show a result for each of {} notes, count {:?}, skipped {:?}, failure {:?}",
        notes.len(),
        view.host.text("count"),
        view.host.text("skipped"),
        view.host.text("failure")
    );
    (view, notes)
}

fn pointer(view: &Display<Selection>, name: &str) -> [Input; 2] {
    let node = view
        .host
        .find(name)
        .unwrap_or_else(|| panic!("missing {name}"));
    let rect = view
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|b| b.node == node)
        .unwrap()
        .rect;
    let (x, y) = (rect.x + 6, rect.y + 6);
    [Input::Down(x, y), Input::Up(x, y)]
}

#[test]
fn seeded_note_search_reaches_the_last_line_at_the_selection_limit() {
    let folder = tempfile::tempdir().unwrap();
    let paths = (0..32)
        .map(|i| {
            let path = folder.path().join(format!("Day {i}.md"));
            let text = format!("{}Meet {i:02}", "x\n".repeat(8188));
            fs::write(&path, text).unwrap();
            path
        })
        .collect();
    let (mut view, notes) = search(paths);
    assert_eq!(notes.len(), 32);
    let show = |f, _| Ok(f);
    let (face, shown) = view.input_face().unwrap();
    let mut field = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = field.replace(0..0, "meet").unwrap().unwrap();
    view.deliver(view.targets().edit(edit), show).unwrap();
    view.dispatch(Input::Stroke("End", Held::default(), false), show)
        .unwrap();
    assert_eq!(view.host.text("name-31").as_deref(), Some("Day 31.md"));
    assert_eq!(view.host.text("line-31").as_deref(), Some("Line 8189"));
    assert!(!view
        .dispatch(Input::Stroke("Escape", Held::default(), false), show)
        .unwrap());
    assert_eq!(view.host.root_string("accepted"), Some(""));
}

#[test]
fn seeded_note_search_matches_the_disk_snapshot_and_returns_only_an_explicit_choice() {
    let folder = tempfile::tempdir().unwrap();
    let files = [
        "Other.md",
        "Sea.md",
        "Map.MD",
        "Large.md",
        "Report.txt",
        "Null.md",
    ];
    let paths = files.map(|name| folder.path().join(name));
    for (p, data) in paths.iter().zip([
        "Café",
        "\u{feff}# Travel 🌊\r\nFerry at 9",
        "東京",
        &"x".repeat(16385),
        "Ferry",
        "a\0b",
    ]) {
        fs::write(p, data).unwrap();
    }
    let (mut view, notes) = search(paths.to_vec());
    assert_eq!(notes.len(), 3);
    assert_eq!(view.host.text("skipped").as_deref(), Some("3 skipped"));
    fs::write(&paths[1], "Later").unwrap();
    let (face, shown) = view.input_face().unwrap();
    let mut field = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let mut type_in = |view: &mut Display<Selection>, old: usize, text: &str| {
        let edit = field.replace(0..old, text).unwrap().unwrap();
        view.deliver(view.targets().edit(edit), |f, _| Ok(f))
            .unwrap();
    };
    type_in(&mut view, 0, "fErrY");
    assert_eq!(view.host.text("name-0").as_deref(), Some("Sea.md"));
    assert_eq!(view.host.text("line-0").as_deref(), Some("Line 2"));
    assert_eq!(view.host.text("snippet-0").as_deref(), Some("Ferry at 9"));
    assert!(view.host.find("row-1").is_none());
    let [down, up] = pointer(&view, "open");
    let show = |f, _| Ok(f);
    view.dispatch(down, show).unwrap();
    type_in(&mut view, 5, "東京");
    assert!(view.dispatch(up, show).unwrap());
    assert_eq!(view.host.root_string("accepted"), Some(""));
    assert_eq!(view.host.text("name-0").as_deref(), Some("Map.MD"));
    type_in(&mut view, 2, "missing");
    assert!(view.host.find("open").is_none());
    type_in(&mut view, 7, "sea");
    assert_eq!(view.host.text("line-0").as_deref(), Some("File name"));
    let [down, up] = pointer(&view, "open");
    view.dispatch(down, show).unwrap();
    type_in(&mut view, 3, "Ferry");
    assert!(
        view.dispatch(up, show).unwrap(),
        "recheck changed targets in the same document"
    );
    for event in pointer(&view, "row-0") {
        assert!(view.dispatch(event, show).unwrap());
    }
    assert!(!view
        .dispatch(Input::Stroke("Enter", Held::default(), false), show)
        .unwrap());
    assert_eq!(view.host.root_string("accepted"), Some("1:2"));
    let (chosen, caret) = resolve(notes, view.host.root_string("accepted").unwrap()).unwrap();
    assert_eq!(chosen.path(), paths[1]);
    assert_eq!(caret, "# Travel 🌊\r\n".encode_utf16().count());
    assert!(!folder.path().join("Sea.md.exact-lock").exists());
}
