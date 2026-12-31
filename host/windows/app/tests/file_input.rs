//! Drive the painted page and replace only the system dialog (LLP 1069.002).
#![cfg(feature = "standard")]
mod support;
use exact_linux::folder::{Refused, MAX_FILES};
use exact_windows::{files::Files, tree::Kind, Display, Held, Input};
use exact_windows_api::App;
use exact_windows_app::Standard;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};
use support::*;

const PAGE: &str = r#"component Import:
  state photos = true
  state log = ""
  state paths = ""
  action toggle:
    photos = !photos
  action received(files: Picked[]):
    log = log + " input " + files.map(f => f.name).join("+")
  action picked(files: Picked[]):
    log = log + " change " + files.map(f => f.name + ":" + f.type + ":" + f.size.toString() + ":" + f.relativePath).join("+")
    paths = files.map(f => f.path).join("|")
  action cancelled:
    log = log + " cancel"
  action failed(message: string):
    log = log + " " + message
  view:
    column:
      input type="file" accept=(photos ? "image/*" : ".csv, text/csv") multiple input=received change=picked cancel=cancelled error=failed aria-label="Choose files" testId="files"
      button "Switch kind" press=toggle testId="switch"
      text log testId="log"
      text paths testId="paths"
"#;

fn answer(
    files: &mut Files,
    page: &mut Display<Standard>,
    choose: impl FnOnce(&str, &[(&str, &str)], bool) -> std::io::Result<Vec<PathBuf>>,
) {
    let dialog = files
        .take(&mut page.host)
        .expect("the press opened a picker")
        .unwrap();
    let (tx, rx) = mpsc::channel();
    dialog.show(choose, move || tx.send(()).unwrap());
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        files.finish(&mut page.host).unwrap(),
        None,
        "unexpected alert"
    );
    show(page);
}

#[test]
fn file_button_reads_each_filter_and_delivers_one_selection_or_cancel() {
    let mut page = open(PAGE);
    let mut files = Files::default();
    let watch = page.targets().watch();
    show(&mut page);
    let description = || {
        watch
            .tree()
            .items
            .iter()
            .find(|e| e.name == "Choose files" && e.kind == Kind::Button)
            .unwrap()
            .description
            .clone()
    };
    assert_eq!(description(), "");
    click(&mut page, "files");
    answer(&mut files, &mut page, |title, filters, multiple| {
        assert_eq!(title, "Choose files");
        assert!(multiple);
        assert_eq!(filters[0].0, "Matching files");
        let pictures: Vec<_> = filters[0].1.split(';').collect();
        assert!(pictures.contains(&"*.jpg") && pictures.contains(&"*.png"));
        assert!(!pictures.contains(&"*.csv"));
        assert_eq!(filters[1], ("All files", "*.*"));
        Ok(vec![])
    });
    assert_eq!(page.host.text("log").unwrap(), " cancel");

    click(&mut page, "switch");
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("été.csv");
    let second = root.path().join("two.CSV");
    std::fs::write(&first, "abc").unwrap();
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, filters, _| {
        assert_eq!(filters, [("Matching files", "*.csv"), ("All files", "*.*")]);
        Ok(vec![first.clone(), second.clone()])
    });
    assert_eq!(page.host.text("log").unwrap(), " cancel copy-failed");
    std::fs::write(&second, "xyz12").unwrap();
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![first, second]));
    let log =
        " cancel copy-failed input été.csv+two.CSV change été.csv:text/csv:3:+two.CSV:text/csv:5:";
    assert_eq!(page.host.text("log").unwrap(), log);
    let paths = page.host.text("paths").unwrap();
    let (a, b) = paths.split_once('|').unwrap();
    assert_ne!(a, b);
    assert!([a, b].iter().all(|p| p.starts_with("app:/tmp/picked/")));
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![]));
    assert_eq!(page.host.text("log").unwrap(), format!("{log} cancel"));
    assert_eq!(page.host.text("paths").unwrap(), paths);
    assert_eq!(description(), "2 files selected");
    assert_eq!(
        page.host.field_text(page.host.find("files").unwrap()),
        "2 files selected"
    );
}

#[test]
fn a_file_chosen_after_replacement_never_reaches_the_new_button() {
    let source = PAGE
        .replace(
            "      input type=\"file\"",
            "      if photos:\n        input type=\"file\"",
        )
        .replace(" multiple input=", " input=");
    let mut page = open(&source);
    let mut files = Files::default();
    for key in ["Tab", "Enter"] {
        send(&mut page, Input::Stroke(key, Held::default(), false));
    }
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    click(&mut page, "files");
    assert!(files.take(&mut page.host).unwrap().is_err());
    click(&mut page, "switch");
    assert!(page.host.find("files").is_none());
    click(&mut page, "switch");
    assert!(page.host.find("files").is_some());
    let (tx, rx) = mpsc::channel();
    dialog.show(
        |_, _, multiple| {
            assert!(!multiple);
            Ok(vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
            ])
        },
        move || tx.send(()).unwrap(),
    );
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(files.finish(&mut page.host).unwrap(), None);
    assert_eq!(page.host.root_string("log"), Some(""));
}

#[test]
fn a_single_file_button_reports_an_unhandled_failure_and_keeps_its_title() {
    let mut page = open(
        r#"component App:
  view:
    column:
      input type="file" aria-label="Import" aria-describedby="hint" testId="files"
      text "Plain text" id="hint"
"#,
    );
    let mut files = Files::default();
    let root = tempfile::tempdir().unwrap();
    let watch = page.targets().watch();
    let path = root.path().join("note.txt");
    std::fs::write(&path, "one").unwrap();
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, filters, multiple| {
        assert_eq!(filters, [("All files", "*.*")]);
        assert!(!multiple);
        Ok(vec![path.clone()])
    });
    click(&mut page, "files");
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    dialog.show(|_, _, _| Ok(vec![path.clone(), path]), || {});
    assert_eq!(
        files.finish(&mut page.host).unwrap(),
        Some(Refused::Unreadable)
    );
    assert_eq!(files.finish(&mut page.host).unwrap(), None);
    let tree = watch.tree();
    let button = tree.items.iter().find(|e| e.name == "Import").unwrap();
    assert_eq!(button.description, "note.txt Plain text");
    assert_eq!(
        page.host.field_text(page.host.find("files").unwrap()),
        "note.txt"
    );
}

#[test]
fn a_file_button_takes_its_shortcut_and_keeps_enter_and_space_when_focused() {
    let mut page = open(
        r#"component App:
  state wrong = false
  action other:
    wrong = true
  view:
    column:
      input type="file" aria-label="Open" aria-keyshortcuts="F6" testId="files"
      button "Other" aria-keyshortcuts="Enter Space" press=other
"#,
    );
    let node = page.host.find("files").unwrap();
    let opened = ["F6", "Tab", "Enter", " "].map(|key| {
        send(&mut page, Input::Stroke(key, Held::default(), false));
        page.host.take_opened()
    });
    assert_eq!(opened, [Some(node), None, Some(node), Some(node)]);
}

#[test]
fn a_replacement_does_not_inherit_the_file_name() {
    let mut page = open(
        r#"component App:
  state name = "First"
  action swap:
    name = "Second"
  view:
    column:
      input type="file" id=name aria-label=name testId="files"
      button "Replace" press=swap testId="swap"
"#,
    );
    let watch = page.targets().watch();
    show(&mut page);
    let node = page.host.find("files").unwrap();
    let mut files = Files::default();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![path]));
    assert_eq!(page.host.field_text(node), "Cargo.toml");
    click(&mut page, "files");
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    click(&mut page, "swap");
    dialog.show(|_, _, _| Err(std::io::ErrorKind::NotFound.into()), || {});
    assert!(
        files.finish(&mut page.host).unwrap().is_none(),
        "the previous button's error must be silent"
    );
    assert_eq!(page.host.find("files"), Some(node));
    assert_eq!(page.host.find("Second"), Some(node));
    assert_eq!(page.host.field_text(node), "");
    let tree = watch.tree();
    assert_eq!(
        tree.items
            .iter()
            .find(|e| e.name == "Second")
            .unwrap()
            .description,
        ""
    );
}

#[test]
fn a_folder_button_hands_over_the_matching_files_with_their_paths() {
    let mut page = open(&PAGE.replace(" multiple input=received", " webkitdirectory=true"));
    let mut files = Files::default();
    let root = tempfile::tempdir().unwrap();
    let album = root.path().join("album");
    std::fs::create_dir_all(album.join("2026/empty")).unwrap();
    for (name, bytes) in [("z.JPG", "12"), ("2026/a.png", "345"), ("notes.csv", "x")] {
        std::fs::write(album.join(name), bytes).unwrap();
    }
    let node = page.host.find("files").unwrap();
    let mut log = String::new();
    let mut choose = |page: &mut Display<Standard>, folder: PathBuf, expected: &str| {
        click(page, "files");
        answer(&mut files, page, |title, filters, multiple| {
            assert_eq!((title, filters, multiple), ("Choose files", &[][..], false));
            Ok(vec![folder])
        });
        log += expected;
        assert_eq!(page.host.text("log").unwrap(), log);
    };
    let pictures = " change a.png:image/png:3:album/2026/a.png+z.JPG:image/jpeg:2:album/z.JPG";
    choose(&mut page, album.clone(), pictures);
    assert_eq!(page.host.field_text(node), "album");
    choose(&mut page, album.join("2026/empty"), " change ");
    assert_eq!(page.host.root_string("paths"), Some(""));
    assert_eq!(page.host.field_text(node), "empty");

    // Neither failure changes the selection.
    let many = root.path().join("many");
    std::fs::create_dir(&many).unwrap();
    for i in 0..=MAX_FILES {
        std::fs::File::create(many.join(format!("{i}.png"))).unwrap();
    }
    choose(&mut page, many.clone(), " too-many-files");
    let drive = album.ancestors().last().unwrap().to_owned();
    choose(&mut page, drive, " copy-failed");
    assert_eq!(page.host.field_text(node), "empty");

    // Without a listener the window says why.
    let source = PAGE.replace(" multiple", " webkitdirectory=true");
    let mut page = open(&source.replace(" error=failed", ""));
    click(&mut page, "files");
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    let (tx, rx) = mpsc::channel();
    dialog.show(|_, _, _| Ok(vec![many]), move || tx.send(()).unwrap());
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        files.finish(&mut page.host).unwrap(),
        Some(Refused::TooMany)
    );
}

#[test]
fn a_button_with_an_empty_label_says_what_it_takes() {
    let face = |label: &str, folder: bool| {
        let page = open(&format!(
            r#"component App:
  state label = "{label}"
  view:
    input type="file" webkitdirectory={folder} aria-label=label testId="files"
"#
        ));
        colours(&page, bounds(&page, "files"))
    };
    assert_eq!(face("", false), face("Choose file", false));
    assert_eq!(face("", true), face("Choose folder", true));
}

#[cfg(unix)]
#[test]
fn a_folder_leaves_out_a_file_that_the_person_may_not_read() {
    use std::os::unix::fs::PermissionsExt;
    let mut page = open(&PAGE.replace(" multiple", " webkitdirectory=true"));
    let root = tempfile::tempdir().unwrap();
    let album = root.path().join("album");
    std::fs::create_dir(&album).unwrap();
    for name in ["a.png", "b.png"] {
        std::fs::write(album.join(name), "1").unwrap();
    }
    let locked = std::fs::Permissions::from_mode(0);
    std::fs::set_permissions(album.join("a.png"), locked).unwrap();
    click(&mut page, "files");
    answer(&mut Files::default(), &mut page, |_, _, _| Ok(vec![album]));
    assert_eq!(
        page.host.text("log").unwrap(),
        " input b.png change b.png:image/png:1:album/b.png"
    );
}

/// An Import button for a hidden input, and what leaves the window.
const IMPORT: &str = r#"component Import:
  state off = false
  state log = ""
  action choose:
    showPicker("docs")
  action twice:
    showPicker("docs")
    showPicker("other")
  action disable:
    off = !off
  action received(files: Picked[]):
    copyText("input")
  action failed(message: string):
    log = log + " " + message
    copyText(message)
  action picked(files: Picked[]):
    log = log + files.map(f => f.name).join("+")
    copyText(files.map(f => f.name).join("+"))
    openURL("https://chosen.example/")
  action cancelled:
    log = log + " cancel"
    copyText("cancelled")
  view:
    column:
      button "Import" press=choose aria-keyshortcuts="F6" testId="import"
      button "Twice" press=twice testId="twice"
      button "Disable" press=disable testId="disable"
      input id="docs" type="file" accept=".csv" disabled=off change=picked cancel=cancelled error=failed display="none" aria-label="Document"
      input id="other" type="file" input=received change=picked aria-label="Other"
"#;

fn import() -> (Display<Standard>, Rc<RefCell<Vec<String>>>) {
    let app = App {
        grants: vec!["clipboard.write".into()],
        ..App::default()
    };
    let plan = contract::compile(IMPORT).unwrap();
    let mut page = launch(Path::new("."), app, plan, None, || {});
    let said = Rc::new(RefCell::new(Vec::new()));
    let (copied, opened) = (said.clone(), said.clone());
    page.host
        .on_copy(move |text| copied.borrow_mut().push(format!("copy {text}")));
    page.host
        .on_browse(move |url| opened.borrow_mut().push(format!("open {url}")));
    show(&mut page);
    (page, said)
}

#[test]
fn a_chosen_file_counts_as_a_press_and_cancel_does_not() {
    let (mut page, said) = import();
    let mut files = Files::default();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    click(&mut page, "other");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![path.clone()]));
    assert_eq!(
        said.take(),
        [
            "copy input",
            "copy Cargo.toml",
            "open https://chosen.example/"
        ]
    );
    click(&mut page, "import");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![]));
    assert_eq!(page.host.root_string("log"), Some("Cargo.toml cancel"));
    assert!(said.borrow().is_empty());

    click(&mut page, "import");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![path.join("gone")]));
    assert_eq!(said.take(), ["copy copy-failed"]);
    click(&mut page, "import");
    answer(&mut files, &mut page, |_, _, _| {
        Err(std::io::Error::other("dialog failed"))
    });
    assert_eq!(
        page.host.root_string("log"),
        Some("Cargo.toml cancel copy-failed copy-failed")
    );
    assert_eq!(said.take(), Vec::<String>::new());
}

#[test]
fn show_picker_opens_the_dialog_of_the_input_that_it_names() {
    let (mut page, _) = import();
    let mut files = Files::default();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("one.csv");
    std::fs::write(&path, "1").unwrap();
    click(&mut page, "import");
    answer(&mut files, &mut page, |title, filters, multiple| {
        assert_eq!((title, multiple), ("Document", false));
        assert_eq!(filters, [("Matching files", "*.csv"), ("All files", "*.*")]);
        Ok(vec![path])
    });
    assert_eq!(page.host.root_string("log"), Some("one.csv"));

    let previous = page.host.find("twice").unwrap();
    page.host.set_focus(Some(previous));
    send(&mut page, Input::Stroke("F6", Held::default(), false));
    answer(&mut files, &mut page, |_, _, _| Ok(vec![]));
    assert_eq!(page.host.focus(), Some(previous), "a shortcut keeps focus");
    // One press opens one dialog.
    click(&mut page, "twice");
    answer(&mut files, &mut page, |title, _, _| {
        assert_eq!(title, "Document");
        Ok(vec![])
    });
    show(&mut page);
    assert!(files.take(&mut page.host).is_none());

    click(&mut page, "disable");
    click(&mut page, "import");
    assert!(files.take(&mut page.host).is_none());
}

#[test]
fn a_menu_choice_opens_the_dialog() {
    let mut page = open(
        r#"component App:
  action choose:
    showPicker("docs")
  view:
    column:
      button "More" popovertarget="more" testId="open"
      column id="more" popover="auto" role="menu":
        button "Import" press=choose popovertarget="more" popovertargetaction="hide"
      input id="docs" type="file" display="none" aria-label="Document"
"#,
    );
    show(&mut page);
    click(&mut page, "open");
    let menu = page.popover().expect("an open menu").menu;
    let import = menu.rows[0].as_ref().unwrap();
    let picked = Some((import.node, import.generation));
    page.host.close_menu(menu.serial, picked).unwrap();
    show(&mut page);
    answer(&mut Files::default(), &mut page, |_, _, _| Ok(vec![]));
}

const KEYS: &str = r##"component App:
  action hear(k: string):
    showPicker(k == "c" ? "tint" : k == "k" ? "kind" : "docs")
  view:
    column keydown=hear:
      input id="docs" type="file" display="none" aria-label="Document"
      input id="tint" type="color" value="#336699" aria-label="Tint"
      select id="kind" value="tea" aria-label="Kind" testId="kind":
        option "Tea" value="tea"
        option "Rice" value="rice"
"##;

#[test]
fn a_key_opens_a_file_a_colour_or_a_list() {
    let mut page = open(KEYS);
    show(&mut page);
    let mut files = Files::default();
    send(&mut page, Input::Stroke("Escape", Held::NONE, false));
    assert_eq!(page.host.take_opened(), None);
    for repeats in [false, true] {
        send(&mut page, Input::Typed('o', Held::NONE, repeats));
        answer(&mut files, &mut page, |title, _, _| {
            assert_eq!(title, "Document");
            Ok(vec![])
        });
    }
    send(&mut page, Input::Typed('c', Held::NONE, false));
    let (_, colour) = page.host.take_colour().expect("the colour dialog");
    assert_eq!(colour, "#336699");
    send(&mut page, Input::Typed('k', Held::NONE, false));
    let kind = page.host.find("kind");
    assert_eq!(page.host.take_opened(), kind);
}

/// `visibility` keeps the place of the input, and its dialog needs none.
#[test]
fn a_button_opens_a_file_input_that_its_visibility_hides() {
    for (around, own) in [("hidden", ""), ("visible", "visibility=\"hidden\"")] {
        let mut page = open(&format!(
            r#"component App:
  state names = ""
  action choose:
    showPicker("docs")
  action received(files: Picked[]):
    names = files.map(f => f.name).join("+")
  view:
    column:
      button "Import" press=choose testId="import"
      column visibility="{around}":
        input id="docs" type="file" change=received {own} aria-label="Document"
      text names testId="names"
"#
        ));
        click(&mut page, "import");
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        answer(&mut Files::default(), &mut page, |_, _, _| Ok(vec![path]));
        assert_eq!(page.host.text("names").unwrap(), "Cargo.toml", "{own}");
    }
}

/// The window obeys the last of these commands, wherever `showPicker` stands among them.
#[test]
fn the_commands_beside_a_picker_keep_their_order() {
    let commands = ["focus()", "hideWindow()"];
    for (last, shows) in [(1, false), (0, true)] {
        for at in 0..3 {
            let mut lines = vec![commands[1 - last], commands[last]];
            lines.insert(at, "showPicker(\"docs\")");
            let mut page = open(&format!(
                r#"component App:
  action choose:
    {}
  view:
    column:
      button -exact-menu="status" aria-label="Icon" press=choose:
        image "symbol:star"
      button "Import" testId="import" press=choose
      input id="docs" type="file" display="none" aria-label="Document"
"#,
                lines.join("\n    ")
            ));
            page.host.take_window();
            click(&mut page, "import");
            assert_eq!(page.host.take_window(), Some(shows), "{lines:?}");
            assert!(page.host.take_file().is_some(), "{lines:?}");
        }
    }
}

#[test]
fn an_action_that_changes_the_page_opens_a_picker_too() {
    let mut page = open(
        r#"component App:
  state asked = 0
  action ask(from: string):
    asked = asked + 1
    showPicker("docs")
  view:
    column keydown=ask:
      button "Import" press=ask("press") testId="import"
      text `${asked}`
      input id="docs" type="file" display="none" aria-label="Document"
"#,
    );
    click(&mut page, "import");
    assert!(page.host.take_file().is_some());
    send(&mut page, Input::Typed('o', Held::NONE, false));
    assert!(page.host.take_file().is_some());
}

/// A key lets a later command open files. Another picker needs the key's own action.
#[test]
fn a_timer_after_a_key_opens_a_file_alone() {
    for (id, opens) in [("docs", true), ("tint", false)] {
        let mut page = open(&format!(
            r##"component App:
  state step = "idle"
  task wait when step == "asked":
    after(20, late)
  action ask(k: string):
    step = "asked"
  action late:
    step = "late"
    showPicker("{id}")
  view:
    column keydown=ask:
      input id="docs" type="file" display="none" aria-label="Document" testId="docs"
      input id="tint" type="color" value="#336699" aria-label="Tint" testId="tint"
      if step == "late":
        text "Late" testId="late"
"##
        ));
        let clock = Rc::new(Cell::new(0.));
        let lent = clock.clone();
        page.host.lend_clock(Box::new(move || lent.get())).unwrap();
        show(&mut page);
        send(&mut page, Input::Typed('o', Held::NONE, false));
        clock.set(100.);
        page.host.wake(100.).unwrap();
        show(&mut page);
        assert!(page.host.find("late").is_some(), "the timer ran");
        let node = page.host.find(id).filter(|_| opens);
        assert_eq!(page.host.take_opened(), node, "{id}");
    }
}
