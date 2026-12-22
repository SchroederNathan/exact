use super::*;
use exact_windows_editor::Document;

fn key(app: &mut Display<Table>, key: &'static str, shift: bool) {
    let held = Held {
        control: key == "f",
        shift,
        ..Held::default()
    };
    app.dispatch(Input::Stroke(key, held, false), |f, _| Ok(f))
        .unwrap();
}

#[test]
fn seeded_apply_chord_uses_the_focused_draft_once() {
    let (mut app, wake) = open_with_wake("4\t=A1*2");
    let targets = app.targets();
    let (face, shown) = app.input_face().unwrap();
    assert!(
        face.multiline && face.submit,
        "draft must accept Ctrl+Enter"
    );
    let field = face.field;
    let mut doc = Document::new(field, shown, "").unwrap();
    let show = |f, _| Ok(f);
    let apply = |app: &mut Display<Table>, revision| {
        app.deliver(targets.submit(field, shown, revision), show)
            .unwrap();
    };
    app.deliver(targets.field_focus(field, true), show).unwrap();
    assert_eq!(app.host.focus(), Some(field.node));
    apply(&mut app, 0);
    assert_eq!(
        app.host.text("value-B1").as_deref(),
        Some("8"),
        "do not clear A1"
    );
    for (at, text) in [(0, "=2"), (2, "+5")] {
        let edit = doc.replace(at..at, text).unwrap().unwrap();
        app.deliver(targets.edit(edit), show).unwrap();
    }
    apply(&mut app, 1);
    assert_eq!(app.host.field_text(field.node), "=2+5");
    assert_eq!(app.host.find("commit"), app.host.find("apply"));
    assert_eq!(
        app.host.text("value-B1").as_deref(),
        Some("8"),
        "stale draft"
    );
    let find = app.input_face_at(1).unwrap().0.field;
    app.deliver(targets.field_focus(find, true), show).unwrap();
    assert_eq!(app.host.focus(), Some(find.node));
    apply(&mut app, 2);
    assert_eq!(
        app.host.text("value-B1").as_deref(),
        Some("8"),
        "focus moved to Find"
    );
    app.deliver(targets.field_focus(field, true), show).unwrap();
    assert_eq!(app.host.focus(), Some(field.node));
    apply(&mut app, 2);
    apply(&mut app, 2);
    settle(&mut app, &wake);
    assert_eq!(app.host.text("value-B1").as_deref(), Some("14"));
    assert_eq!(app.host.focus(), app.host.find("selection"));
    click(&mut app, "undo");
    settle(&mut app, &wake);
    assert_eq!(app.host.text("value-B1").as_deref(), Some("8"));
    let ctrl = Held {
        control: true,
        ..Default::default()
    };
    app.dispatch(Input::Stroke("Enter", ctrl, false), show)
        .unwrap();
    settle(&mut app, &wake);
    assert_eq!(
        app.host.text("value-B1").as_deref(),
        Some("8"),
        "grid must not reapply"
    );
}

#[test]
fn seeded_apply_chord_leaves_clear_and_expansion_explicit() {
    for value in ["\n", "\t", "1\t2\n3", "7\t8\t9", "7\t\n3\t4\n"] {
        let (mut app, wake) = open_with_wake("1\t2\n3\t4");
        let (face, shown) = app.input_face().unwrap();
        let targets = app.targets();
        let mut doc = Document::new(face.field, shown, "").unwrap();
        let edit = doc.replace(0..0, value).unwrap().unwrap();
        let show = |f, _| Ok(f);
        app.deliver(targets.field_focus(face.field, true), show)
            .unwrap();
        app.deliver(targets.edit(edit), show).unwrap();
        app.deliver(targets.submit(face.field, shown, 1), show)
            .unwrap();
        settle(&mut app, &wake);
        assert_eq!(app.host.field_text(face.field.node), value);
        if value == "7\t\n3\t4\n" {
            assert_eq!(app.host.text("value-A1").as_deref(), Some("7"));
            assert!(app.host.find("B1").is_some());
            assert!(app.host.text("value-B1").is_none());
            click(&mut app, "undo");
            settle(&mut app, &wake);
        } else {
            assert_eq!(app.host.focus(), Some(face.field.node), "{value:?}");
        }
        assert_eq!(app.host.text("value-A1").as_deref(), Some("1"), "{value:?}");
        assert_eq!(app.host.text("value-B1").as_deref(), Some("2"));
    }
}

fn extend_to(app: &mut Display<Table>, address: &str) {
    let [down, Input::Up(x, y)] = pointer(app, address) else {
        unreachable!()
    };
    let held = Held {
        shift: true,
        ..Held::default()
    };
    for input in [down, Input::MouseUp(x, y, held)] {
        app.dispatch(input, |frame, _| Ok(frame)).unwrap();
    }
}

#[test]
fn seeded_shift_click_and_arrows_keep_the_same_corner_and_copy_in_reading_order() {
    let mut app = open("Tea\t3\t=B1*2\nCoffee\t\t=C1+1\nSum\t2\t=SUM(C1:C2)");
    let (copy, out) = mpsc::channel();
    app.host
        .on_copy(move |text| copy.send(text.to_owned()).unwrap());
    click(&mut app, "C2");
    extend_to(&mut app, "B1");
    assert_eq!(app.host.text("range").as_deref(), Some("B1:C2"));
    assert_eq!(app.host.text("address").as_deref(), Some("B1"));
    assert_eq!(app.host.focus(), app.host.find("selection"));
    click(&mut app, "copy");
    assert_eq!(out.try_recv().unwrap(), "3\t6\n\t7");
    extend_to(&mut app, "A3");
    assert_eq!(app.host.text("range").as_deref(), Some("A2:C3"));
    key(&mut app, "ArrowUp", true);
    assert_eq!(app.host.text("range").as_deref(), Some("A2:C2"));
    extend_to(&mut app, "C2");
    assert!(app.host.find("range").is_none());
    click(&mut app, "A1");
    extend_to(&mut app, "B3");
    assert_eq!(app.host.text("range").as_deref(), Some("A1:B3"));
    key(&mut app, "Escape", false);
    assert!(app.host.find("range").is_none());
    assert_eq!(app.host.text("address").as_deref(), Some("B3"));
}

#[test]
fn seeded_go_to_reveals_an_offscreen_range_without_redirecting_the_draft() {
    let mut app = open(&"1\t2\t3\t4\t5\t6\n".repeat(1024));
    let (draft, frame) = app.input_face().unwrap();
    let mut doc = Document::new(draft.field, frame, "").unwrap();
    let edit = doc.replace(0..0, "For A1").unwrap().unwrap();
    let show = |f, _| Ok(f);
    app.deliver(app.targets().edit(edit), show).unwrap();
    key(&mut app, "f", false);
    let (find, frame) = app.input_face_at(1).unwrap();
    let mut query = Document::new(find.field, frame, "").unwrap();
    let mut type_address = |app: &mut Display<Table>, value| {
        let edit = query.replace(0..query.units(), value).unwrap().unwrap();
        app.deliver(app.targets().edit(edit), show).unwrap();
    };
    for value in ["F0", "A01", "A1.5", "F1025", "A2:G2", ":F1", "A1:B2:C3"] {
        type_address(&mut app, value);
        click(&mut app, "go-to");
        assert_eq!(app.host.text("address").as_deref(), Some("A1"), "{value}");
    }
    type_address(&mut app, "B2");
    let [down, up] = pointer(&app, "go-to");
    app.dispatch(down, show).unwrap();
    type_address(&mut app, "f1022:F1023");
    app.dispatch(up, show).unwrap();
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    key(&mut app, "f", false);
    app.deliver(app.targets().field_tab(find.field, false), show)
        .unwrap();
    assert_eq!(app.host.focus(), app.host.find("go-to"));
    key(&mut app, "Enter", false);
    assert_eq!(app.host.text("range").as_deref(), Some("F1022:F1023"));
    assert!(app.host.find("F1023").is_some());
    assert!(app.host.find("apply").is_none());
    extend_to(&mut app, "E1021");
    assert_eq!(app.host.text("range").as_deref(), Some("E1021:F1022"));
    key(&mut app, "ArrowRight", true);
    key(&mut app, "ArrowDown", true);
    assert!(app.host.find("range").is_none());
    assert!(app.host.find("apply").is_none());
    key(&mut app, "Escape", false);
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    assert_eq!(app.host.field_text(draft.field.node), "For A1");
}

#[test]
fn seeded_go_to_keeps_cell_names_searchable_as_text() {
    let mut app =
        open("L2\t2\t3\t4\t5\t6\t7\t8\t9\t10\t11\t12\n1\t2\t3\t4\t5\t6\t7\t8\t9\t10\t11\t12");
    search(&mut app, "L2");
    at(&app, "A1", "1 of 1");
    click(&mut app, "go-to");
    at(&app, "L2", "Values");
    key(&mut app, "Escape", false);
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
}

fn search(app: &mut Display<Table>, text: &str) {
    key(app, "f", false);
    let (find, frame) = app.input_face_at(1).expect("independent Find input");
    assert_eq!(app.host.focus(), Some(find.field.node));
    let mut query = Document::new(find.field, frame, "").unwrap();
    let edit = query.replace(0..0, text).unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    assert_eq!(app.host.unanswered(), 0);
    app.deliver(app.targets().submit(find.field, frame, 1), |f, _| Ok(f))
        .unwrap();
}

fn at(app: &Display<Table>, cell: &str, count: &str) {
    assert_eq!(app.host.text("address").as_deref(), Some(cell));
    assert_eq!(app.host.text("matches").as_deref(), Some(count));
    let shown = app.host.presented().unwrap();
    let node = app.host.find(cell).unwrap();
    let rect = shown.controls.iter().find(|c| c.node == node).unwrap();
    assert_eq!(rect.rect.intersect(rect.clip), rect.rect);
    assert_eq!(app.host.focus(), app.host.find("selection"));
}

#[test]
fn seeded_tall_table_finds_a_total_beyond_three_digit_rows() {
    let mut text = "1\t2\t3\t4\t5\t6\n".repeat(1023);
    text.push_str("1\t2\t3\t4\t5\t=SUM(A1:A1024)");
    let mut app = open(&text);
    assert!(
        app.host.find("grid").is_some(),
        "{:?}",
        app.host.text("error")
    );
    search(&mut app, "1024");
    at(&app, "F1024", "1 of 1");
    assert_eq!(app.host.text("value-F1024").as_deref(), Some("1024"));
    assert!(app.host.find("row-1024").is_some());
    assert!(app.host.find("row-1").is_none());
    assert_eq!(export(&mut app), text);
}

#[test]
fn seeded_find_reveals_both_axes_wraps_and_returns_to_the_draft() {
    let mut rows = vec![vec![""; 12]; 512];
    rows[510][11] = "Joanna";
    rows[511][1] = "ANN";
    rows[511][5] = "Annette";
    let text = rows
        .iter()
        .map(|r| r.join("\t"))
        .collect::<Vec<_>>()
        .join("\n");
    let (mut app, wake) = open_with_wake(&text);
    let (draft, frame) = app.input_face().unwrap();
    let mut doc = Document::new(draft.field, frame, "").unwrap();
    let edit = doc.replace(0..0, "Keep 🦊").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    search(&mut app, "aNn");
    at(&app, "L511", "1 of 3");
    key(&mut app, "F3", true);
    at(&app, "F512", "3 of 3");
    click(&mut app, "next-match");
    at(&app, "L511", "1 of 3");
    key(&mut app, "F3", false);
    at(&app, "B512", "2 of 3");
    click(&mut app, "previous-match");
    at(&app, "L511", "1 of 3");
    assert!(app.host.find("apply").is_none());
    key(&mut app, "Escape", false);
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    assert_eq!(app.host.field_text(draft.field.node), "Keep 🦊");
    click(&mut app, "apply");
    settle(&mut app, &wake);
    assert_eq!(app.host.text("value-A1").as_deref(), Some("Keep 🦊"));
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    assert!(app.dispatch(Input::Close, |f, _| Ok(f)).unwrap());
    assert!(app.host.find("keep").is_some());
}

#[test]
fn seeded_miss_keeps_focus_and_does_not_dirty_the_sheet() {
    let mut app = open("Tea\tCoffee");
    search(&mut app, "juice");
    assert_eq!(app.host.text("matches").as_deref(), Some("No matches"));
    assert_eq!(app.host.focus(), app.host.find("find"));
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    assert!(!app.dispatch(Input::Close, |f, _| Ok(f)).unwrap());
}

#[test]
fn seeded_search_refreshes_after_recalculation_and_formula_view_changes() {
    let (mut app, wake) = open_with_wake("2\t=A1*3");
    search(&mut app, "6");
    at(&app, "B1", "1 of 1");
    key(&mut app, "Escape", false);
    key(&mut app, "F5", false);
    assert_eq!(app.host.text("matches").as_deref(), Some("Formulas"));
    key(&mut app, "F3", false);
    assert_eq!(app.host.text("matches").as_deref(), Some("No matches"));
    click(&mut app, "toggle");
    click(&mut app, "next-match");
    at(&app, "B1", "1 of 1");
    click(&mut app, "return-cell");
    let (face, frame) = app.input_face().unwrap();
    let mut draft = Document::new(face.field, frame, "").unwrap();
    let edit = draft.replace(0..0, "4").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    click(&mut app, "apply");
    assert_eq!(app.host.text("matches").as_deref(), Some("Values"));
    settle(&mut app, &wake);
    key(&mut app, "F3", false);
    assert_eq!(app.host.text("matches").as_deref(), Some("No matches"));
    click(&mut app, "undo");
    settle(&mut app, &wake);
    click(&mut app, "next-match");
    at(&app, "B1", "1 of 1");
    key(&mut app, "ArrowLeft", false);
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    assert_eq!(app.host.text("matches").as_deref(), Some("1 match"));
}

#[test]
fn seeded_find_from_the_draft_and_escape_from_a_miss() {
    let mut app = open("Tea\tCake");
    let targets = app.targets();
    let (draft, shown) = app.input_face().unwrap();
    let find = app.input_face_at(1).unwrap().0;
    let show = |f, _| Ok(f);
    let mut doc = Document::new(draft.field, shown, "").unwrap();
    app.deliver(targets.field_focus(draft.field, true), show)
        .unwrap();
    let edit = doc.replace(0..0, "Keep me").unwrap().unwrap();
    app.deliver(targets.edit(edit), show).unwrap();
    let ctrl = Held {
        control: true,
        ..Default::default()
    };
    let plain = Held::default();
    for (key, held) in [
        ("f", plain),
        ("c", ctrl),
        ("Escape", ctrl),
        ("F3", ctrl),
        ("f", Held { alt: true, ..ctrl }),
        ("f", Held { meta: true, ..ctrl }),
        (
            "f",
            Held {
                shift: true,
                ..ctrl
            },
        ),
    ] {
        assert!(targets
            .field_shortcut(draft.field, key, held, false)
            .is_none());
    }
    assert!(targets
        .field_shortcut(draft.field, "f", ctrl, true)
        .is_none());
    let delayed = targets
        .field_shortcut(draft.field, "Escape", plain, false)
        .unwrap();
    app.deliver(
        targets
            .field_shortcut(draft.field, "f", ctrl, false)
            .unwrap(),
        show,
    )
    .unwrap();
    app.deliver(delayed, show).unwrap();
    assert_eq!(app.host.focus(), Some(find.field.node));
    let mut query = Document::new(find.field, shown, "").unwrap();
    let edit = query.replace(0..0, "cup").unwrap().unwrap();
    app.deliver(targets.edit(edit), show).unwrap();
    app.deliver(targets.submit(find.field, shown, 1), show)
        .unwrap();
    assert_eq!(app.host.focus(), Some(find.field.node));
    app.deliver(
        targets
            .field_shortcut(find.field, "Escape", plain, false)
            .unwrap(),
        show,
    )
    .unwrap();
    assert_eq!(app.host.focus(), app.host.find("selection"));
    assert_eq!(app.host.field_text(draft.field.node), "Keep me");
    assert_eq!(app.host.field_text(find.field.node), "cup");
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));

    app.deliver(targets.field_focus(find.field, true), show)
        .unwrap();
    let edit = query.replace(0..3, "a").unwrap().unwrap();
    app.deliver(targets.edit(edit), show).unwrap();
    let shift = Held {
        shift: true,
        ..plain
    };
    app.deliver(targets.find_again(find.field, shown, 2, true), show)
        .unwrap();
    assert_eq!(app.host.focus(), Some(find.field.node));
    assert_eq!(app.host.text("address").as_deref(), Some("A1"));
    let previous = targets
        .field_shortcut(find.field, "F3", shift, false)
        .unwrap();
    app.deliver(previous, show).unwrap();
    at(&app, "B1", "2 of 2");
    app.deliver(targets.field_focus(draft.field, true), show)
        .unwrap();
    let next = targets
        .field_shortcut(draft.field, "F3", plain, false)
        .unwrap();
    app.deliver(next, show).unwrap();
    at(&app, "A1", "1 of 2");
}
