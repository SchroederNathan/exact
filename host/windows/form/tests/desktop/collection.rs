use super::*;
use exact_windows::{Display, Held, Input};
use std::{fs, time::Duration};

#[cfg(not(windows))]
pub(super) fn folder_files(
    path: &Path,
) -> io::Result<(Vec<String>, impl Fn(&str) -> io::Result<fs::File>)> {
    let mut names = fs::read_dir(path)?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_| io::Error::other("invalid name"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let path = path.to_owned();
    names.sort();
    Ok((names, move |name: &str| {
        let file = path.join(name);
        if !fs::symlink_metadata(&file)?.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        fs::File::open(file)
    }))
}

fn scope(paths: Vec<PathBuf>, folder: bool) -> (Display<Selection>, Picked) {
    let (tx, picked) = mpsc::channel();
    let (wake, rx) = mpsc::channel();
    let plan = contract::compile(include_str!(
        "../../../../../apps/notes/document/search.contract"
    ))
    .unwrap();
    let mut view = Display::with_calls(
        plan,
        Selection {
            paths,
            folder,
            picked: tx,
        },
        (640, 480),
        96,
        move || {
            let _ = wake.send(());
        },
    )
    .unwrap();
    let show = |f, _| Ok(f);
    view.dispatch(Input::Expose, show).unwrap();
    while view.host.unanswered() > 0 {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        view.dispatch(Input::Tick, show).unwrap();
    }
    (view, picked.try_recv().unwrap())
}

fn search(paths: Vec<PathBuf>) -> (Display<Selection>, Vec<SelectedNote>) {
    let (view, picked) = scope(paths, false);
    let notes = picked.notes;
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

#[test]
fn seeded_notebook_counts_candidates_before_reading_only_direct_markdown_notes() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let open = || {
        let (view, picked) = scope(vec![root.to_owned()], true);
        (view, picked.notes)
    };
    fs::create_dir(root.join("Archive")).unwrap();
    fs::write(root.join("Archive/Other.md"), "Nested").unwrap();
    fs::write(root.join("Other.txt"), "Unrelated").unwrap();
    let (mut empty, notes) = open();
    assert!(notes.is_empty());
    assert_eq!(empty.host.text("scope").as_deref(), Some("Notes folder"));
    assert_eq!(empty.host.text("count").as_deref(), Some("0 notes on disk"));
    assert!(empty.host.find("skipped").is_none());
    let [down, up] = pointer(&empty, "choose-files");
    let show = |f, _| Ok(f);
    assert!(empty.dispatch(down, show).unwrap());
    assert!(!empty.dispatch(up, show).unwrap());
    assert_eq!(empty.host.root_string("accepted"), Some("files"));

    let (mut first, _) = open();
    let [down, up] = pointer(&first, "new-note");
    assert!(first.dispatch(down, show).unwrap());
    assert!(!first.dispatch(up, show).unwrap());
    assert_eq!(first.host.root_string("accepted"), Some("new"));

    for i in (1..=30).rev() {
        fs::write(
            root.join(format!("Río {i:02}.Md")),
            format!("\u{feff}# River {i:02}\r\nFerry"),
        )
        .unwrap();
    }
    let (mut another, _) = open();
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let targets = another.targets();
    let new = targets.capture(Input::Stroke("n", ctrl, false));
    let accepts = new.picker_acceptance();
    assert!(!another.deliver(new, show).unwrap());
    assert_eq!(another.host.root_string("accepted"), Some("new"));
    assert!(accepts("new"));
    assert!(!accepts("files") && !accepts("0:1"));
    for input in [
        Input::Stroke("n", ctrl, true),
        Input::Stroke("n", Held { alt: true, ..ctrl }, false),
        Input::Stroke(
            "n",
            Held {
                shift: true,
                ..ctrl
            },
            false,
        ),
        Input::Stroke("n", Held { meta: true, ..ctrl }, false),
        Input::Stroke("n", Held::default(), false),
        Input::Stroke("m", ctrl, false),
        Input::Stroke("Escape", Held::default(), false),
        Input::Close,
    ] {
        assert!(!targets.capture(input).picker_acceptance()("new"));
    }
    let (mut focused, _) = open();
    let field = focused.input_face().unwrap().0.field;
    let targets = focused.targets();
    let shortcut = || targets.field_shortcut(field, "n", ctrl, false).unwrap();
    assert!(focused.deliver(shortcut(), show).unwrap());
    assert_eq!(focused.host.root_string("accepted"), Some(""));
    assert!(targets.field_shortcut(field, "n", ctrl, true).is_none());
    assert!(targets.field_shortcut(field, "c", ctrl, false).is_none());
    focused
        .deliver(targets.field_focus(field, true), show)
        .unwrap();
    let new = shortcut();
    let accepts = new.picker_acceptance();
    assert!(!focused.deliver(new, show).unwrap());
    assert_eq!(focused.host.root_string("accepted"), Some("new"));
    assert!(accepts("new") && !accepts("0:1"));
    fs::write(root.join("Draft-early.md.pending"), "Partial").unwrap();
    fs::write(root.join("Draft-early.md.previous"), "Displaced").unwrap();
    fs::write(root.join("Large.md"), vec![b'x'; 16385]).unwrap();
    fs::write(root.join("Invalid.MD"), [0xff]).unwrap();
    let (mut view, notes) = open();
    assert_eq!(notes.len(), 30);
    assert!(view.host.find("choose-files").is_none());
    assert!(view.host.find("new-note").is_none());
    assert_eq!(view.host.text("skipped").as_deref(), Some("2 skipped"));
    assert_eq!(view.host.text("name-0").as_deref(), Some("Río 01.Md"));
    key(&mut view, "End");
    assert_eq!(view.host.text("name-29").as_deref(), Some("Río 30.Md"));
    let (note, caret) = resolve(notes, "29:2").unwrap();
    assert_eq!(note.text(), "# River 30\r\nFerry");
    assert_eq!(caret, 12);
    assert_eq!(note.path(), root.join("Río 30.Md"));

    fs::write(root.join("Another.md"), "Oversubscribed").unwrap();
    let (mut full, notes) = open();
    assert!(notes.is_empty());
    assert_eq!(full.host.text("name-0").as_deref(), Some("Another.md"));
    assert!(full.host.find("preview").is_none());
    let mut query = search_field(&full);
    query(&mut full, "Oversubscribed");
    assert!(full.host.find("open").is_none());
    assert!(full.host.find("row-0").is_none());
    query(&mut full, "RÍO 30");
    assert_eq!(full.host.text("name-0").as_deref(), Some("Río 30.Md"));
    assert!(full.host.find("preview").is_none());
    assert!(full.host.find("new-note").is_none());
    let choose = full.host.find("choose-files").unwrap();
    for _ in 0..3 {
        key(&mut full, "Tab");
        if full.host.focus() == Some(choose) {
            break;
        }
    }
    assert_eq!(full.host.focus(), Some(choose));
    assert!(!full
        .dispatch(Input::Stroke("Enter", Held::default(), false), show)
        .unwrap());
    assert_eq!(full.host.root_string("accepted"), Some("files"));
    let (batch, notes) = search(vec![root.join("Río 30.Md")]);
    assert_eq!(batch.host.text("scope").as_deref(), Some("Find in notes"));
    assert!(batch.host.find("choose-files").is_none());
    assert!(batch.host.find("new-note").is_none());
    assert_eq!(notes.len(), 1);
}

fn note_editor() -> exact_windows_form::Form {
    let source = include_str!("../../../../../apps/notes/document/app.contract");
    let plan = contract::compile(source).unwrap();
    exact_windows_form::FormPlan::decode(&plan.encode())
        .unwrap()
        .open((420, 446))
        .unwrap()
}

#[test]
fn seeded_names_only_open_the_current_child_after_a_fresh_choice() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    for i in 0..33 {
        fs::write(root.join(format!("Note {i:02}.md")), "Hidden").unwrap();
    }
    let (mut view, picked) = scope(vec![root.to_owned()], true);
    assert!(!picked.can_create && picked.notes.is_empty());
    let names = picked.names.unwrap();
    assert!(view
        .host
        .text("names-only")
        .unwrap()
        .contains("current file"));
    assert!(view.host.find("snippet-0").is_none());
    let (mut mouse, _) = scope(vec![root.to_owned()], true);
    click(&mut mouse, "row-5");
    let [down, up] = pointer(&mouse, "open");
    let show = |f, _| Ok(f);
    assert!(mouse.dispatch(down, show).unwrap());
    assert!(!mouse.dispatch(up, show).unwrap());
    assert_eq!(mouse.host.root_string("accepted"), Some("name:5"));
    for choice in [
        "0:1",
        "new",
        "name:33",
        "name:-1",
        "name:00",
        "name:+1",
        "name:../Other.md",
    ] {
        assert!(names.choose(choice).is_err(), "{choice}");
    }
    let [down, up] = pointer(&view, "open");
    view.dispatch(down, show).unwrap();
    key(&mut view, "End");
    assert!(view.dispatch(up, show).unwrap());
    assert_eq!(view.host.root_string("accepted"), Some(""));
    assert_eq!(view.host.text("name-32").as_deref(), Some("Note 32.md"));
    let last = root.join("Note 32.md");
    let journal = "New text\n".repeat(2048);
    fs::write(&last, format!("\u{feff}{journal}")).unwrap();
    assert!(SelectedNote::read(&last).is_err());
    assert!(!view
        .dispatch(Input::Stroke("Enter", Held::default(), false), show)
        .unwrap());
    let choice = view.host.root_string("accepted").unwrap();
    assert_eq!(choice, "name:32");
    let selected = names.choose(choice).unwrap();
    assert_eq!(selected.path(), last);
    assert_eq!(selected.text(), journal);
    let mut app = note_editor();
    app.bind_selected(&selected).unwrap();
    assert_eq!(&*app.stage().unwrap().fields[0].initial, journal);
    fs::remove_file(root.join("Note 00.md")).unwrap();
    assert!(names.choose("name:0").is_err());
    assert!(!root.join("Note 00.md.exact-lock").exists());
}

#[test]
fn seeded_name_open_counts_the_signature_against_the_document_limit() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Journal.md");
    let limit = exact_windows_form::DOCUMENT_BYTES as usize;
    let mut text = String::from("\u{feff}");
    text.push_str(&"x".repeat(limit - text.len()));
    fs::write(&path, &text).unwrap();
    let names = notebook(folder.path()).unwrap();
    assert_eq!(names.choose("name:0").unwrap().text().len(), limit - 3);
    text.push('!');
    fs::write(&path, text).unwrap();
    assert!(names.choose("name:0").is_err());
}

#[cfg(windows)]
#[test]
fn seeded_name_open_stays_with_the_folder_that_was_listed() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("Local");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("Note.md"), "Selected").unwrap();
    let names = notebook(&dir).unwrap();
    fs::rename(&dir, parent.path().join("Archive")).unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("Note.md"), "Replacement").unwrap();

    let note = names.choose("name:0").unwrap();
    assert_eq!(note.text(), "Selected");
    let mut app = note_editor();
    assert!(app.bind_selected(&note).is_err());
    assert!(!dir.join("Note.md.exact-lock").exists());
}

#[test]
fn seeded_name_limit_counts_each_row_and_never_accepts_a_prefix() {
    let mut names = vec!["x".repeat(124); 8192];
    assert!(fits(&names));
    names[0].push('a');
    assert!(!fits(&names));
    names[0].clear();
    names.push("Final.md".into());
    assert!(!fits(&names));
}

fn search_field(view: &Display<Selection>) -> impl FnMut(&mut Display<Selection>, &str) {
    let (face, shown) = view.input_face().unwrap();
    let mut field = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    move |view, text| {
        let edit = field.replace(0..field.units(), text).unwrap().unwrap();
        view.deliver(view.targets().edit(edit), |f, _| Ok(f))
            .unwrap();
    }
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
    let (x, y) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
    [Input::Down(x, y), Input::Up(x, y)]
}

fn key(view: &mut Display<Selection>, key: &'static str) {
    assert!(
        view.dispatch(Input::Stroke(key, Held::default(), false), |f, _| Ok(f))
            .unwrap(),
        "{key} closed the search"
    );
}

fn click(view: &mut Display<Selection>, name: &str) {
    for event in pointer(view, name) {
        assert!(view.dispatch(event, |f, _| Ok(f)).unwrap());
    }
}

#[test]
fn seeded_preview_needs_a_fresh_press_to_open_a_later_match() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Journey.md");
    let start = "# İstanbul 🌊\r\nFerry and FERRY\r\n";
    let before = format!(
        "{start}{}{}\r\n",
        "On the water\r\n".repeat(79),
        "Long paragraph ".repeat(200)
    );
    fs::write(&path, format!("\u{feff}{before}Last ferry")).unwrap();
    let (mut view, notes) = search(vec![path.clone()]);
    let show = |f, _| Ok(f);
    search_field(&view)(&mut view, "ferry");
    click(&mut view, "preview");
    assert_eq!(
        view.host.text("position").as_deref(),
        Some("1 of 3 · Line 2")
    );
    assert_eq!(view.host.text("source-0").as_deref(), Some("# İstanbul 🌊"));
    assert!(view.host.text("context").is_none());
    click(&mut view, "next");
    assert_eq!(
        view.host.text("position").as_deref(),
        Some("2 of 3 · Line 2")
    );
    let [down, up] = pointer(&view, "open");
    view.dispatch(down, show).unwrap();
    key(&mut view, "ArrowRight");
    assert!(view.dispatch(up, show).unwrap());
    assert_eq!(view.host.root_string("accepted"), Some(""));
    assert_eq!(
        view.host.text("position").as_deref(),
        Some("3 of 3 · Line 83")
    );
    assert_eq!(view.host.text("source-82").as_deref(), Some("Last ferry"));
    let frame = |name| {
        view.host
            .snapshot()
            .window_frame(view.host.find(name).unwrap())
            .unwrap()
    };
    let (_, top, _, height) = frame("reader");
    let (_, y, _, h) = frame("source-82");
    let offset = view.host.presented().unwrap().scrollers[0].offset;
    assert!(
        y >= top + offset && y + h <= top + offset + height,
        "line at {y} with height {h}, list at {top} with height {height}, scrolled {offset}"
    );
    key(&mut view, "ArrowRight");
    key(&mut view, "ArrowLeft");
    assert_eq!(
        view.host.text("position").as_deref(),
        Some("2 of 3 · Line 2")
    );
    key(&mut view, "ArrowRight");
    key(&mut view, "Escape");
    assert_eq!(view.host.focus(), view.host.find("open"));
    assert_eq!(view.host.text("line-0").as_deref(), Some("Line 83"));
    assert!(!folder.path().join("Journey.md.exact-lock").exists());
    assert!(!view
        .dispatch(Input::Stroke("Enter", Held::default(), false), show)
        .unwrap());
    let (note, caret) = resolve(notes, view.host.root_string("accepted").unwrap()).unwrap();
    assert_eq!(note.path(), path);
    assert_eq!(caret, before.encode_utf16().count());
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
    search_field(&view)(&mut view, "meet");
    key(&mut view, "End");
    assert_eq!(view.host.text("name-31").as_deref(), Some("Day 31.md"));
    assert_eq!(view.host.text("line-31").as_deref(), Some("Line 8189"));
    view.dispatch(Input::Resize((1280, 960), 192), show)
        .unwrap();
    view.dispatch(
        Input::Stroke(
            "r",
            Held {
                control: true,
                ..Held::default()
            },
            false,
        ),
        show,
    )
    .unwrap();
    assert_eq!(view.host.text("source-8188").as_deref(), Some("Meet 31"));
    key(&mut view, "Home");
    assert_eq!(view.host.text("source-0").as_deref(), Some("x"));
    key(&mut view, "PageDown");
    assert!(view
        .host
        .presented()
        .unwrap()
        .scrollers
        .iter()
        .any(|s| s.offset > 0.));
    key(&mut view, "Escape");
    assert!(view.host.find("reader").is_none());
    assert_eq!(view.host.focus(), view.host.find("open"));
    assert_eq!(view.host.text("name-31").as_deref(), Some("Day 31.md"));
    assert!(!view
        .dispatch(Input::Stroke("Escape", Held::default(), false), show)
        .unwrap());
    assert_eq!(view.host.root_string("accepted"), Some(""));
}

#[test]
fn seeded_preview_search_resets_when_the_query_changes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Journal.md");
    fs::write(&path, "x".repeat(16384)).unwrap();
    let (mut view, _) = search(vec![path]);
    let mut type_in = search_field(&view);
    type_in(&mut view, "x");
    click(&mut view, "preview");
    key(&mut view, "ArrowRight");
    assert_eq!(
        view.host.text("position").as_deref(),
        Some("2 of 16384 · Line 1")
    );
    type_in(&mut view, "journal");
    assert!(view.host.find("reader").is_none());
    assert_eq!(view.host.text("line-0").as_deref(), Some("File name"));
    click(&mut view, "preview");
    assert!(view.host.find("next").is_none());
    assert!(view.host.find("position").is_none());
    type_in(&mut view, "xxx");
    click(&mut view, "preview");
    assert_eq!(
        view.host.text("position").as_deref(),
        Some("1 of 5461 · Line 1")
    );
    type_in(&mut view, &"x".repeat(80));
    click(&mut view, "preview");
    key(&mut view, "ArrowRight");
    assert!(view.host.text("context").unwrap().starts_with("…xxx"));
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
    let mut type_in = search_field(&view);
    type_in(&mut view, "fErrY");
    assert_eq!(view.host.text("name-0").as_deref(), Some("Sea.md"));
    assert_eq!(view.host.text("line-0").as_deref(), Some("Line 2"));
    assert_eq!(view.host.text("snippet-0").as_deref(), Some("Ferry at 9"));
    assert!(view.host.find("row-1").is_none());
    let [down, up] = pointer(&view, "open");
    let show = |f, _| Ok(f);
    view.dispatch(down, show).unwrap();
    type_in(&mut view, "東京");
    assert!(view.dispatch(up, show).unwrap());
    assert_eq!(view.host.root_string("accepted"), Some(""));
    assert_eq!(view.host.text("name-0").as_deref(), Some("Map.MD"));
    type_in(&mut view, "missing");
    assert!(view.host.find("open").is_none());
    type_in(&mut view, "sea");
    assert_eq!(view.host.text("line-0").as_deref(), Some("File name"));
    let [down, up] = pointer(&view, "open");
    view.dispatch(down, show).unwrap();
    type_in(&mut view, "Ferry");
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
