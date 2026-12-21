use super::*;

#[test]
fn seeded_overlapping_fills_keep_the_last_source_at_the_edit_limit() {
    let mut edits = Vec::new();
    for n in 1..=64 {
        edits.push(format!(
            r#"Edit(row=0, column=0, text="{n}", fill="", height=1, width=1)"#
        ));
        edits.push(
            r#"Edit(row=0, column=0, text="", fill="down", height=512, width=12)"#.to_owned(),
        );
    }
    let app = include_str!("../../../../apps/sheet/app.contract")
        .replace(
            "state revisions: Edit[] = []",
            &format!("state revisions: Edit[] = [{}]", edits.join(",")),
        )
        .replace("state applied = 0", "state applied = 128");
    let input = Source {
        text: format!("0\t=A1*2{}\n{}", "\t".repeat(10), "1\n".repeat(511)),
        csv: false,
    };
    let (mut app, rx) = start(contract::compile(&app).unwrap(), input);
    assert_eq!(app.host.text("value-B2").as_deref(), Some("128"));
    assert!(export(&mut app).ends_with(&format!("64\t=A512*2{}", "\t".repeat(10))));
    click(&mut app, "undo");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-B2").as_deref(), Some("126"));
}

#[test]
fn seeded_a_covering_fill_in_the_other_direction_needs_the_previous_edge() {
    let (mut app, rx) = open_with_wake("1\t2\t3\n4\t5\t6");
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    app.dispatch(Input::Stroke("a", ctrl, false), |f, _| Ok(f))
        .unwrap();
    for id in ["fill-down", "fill-right"] {
        click(&mut app, id);
        settle(&mut app, &rx);
    }
    assert_eq!(export(&mut app), "1\t1\t1\n1\t1\t1");
    click(&mut app, "undo");
    settle(&mut app, &rx);
    assert_eq!(export(&mut app), "1\t2\t3\n1\t2\t3");
}

#[test]
fn seeded_sum_writes_one_live_formula_only_after_an_explicit_range() {
    let source = "2\t=A1*3\t\n8\t1\t4\n\t5\t=C4\n0\t0\t";
    let (mut app, rx) = open_with_wake(source);
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    let select = |app: &mut Display<Table>, cell, key| {
        click(app, cell);
        app.dispatch(Input::Stroke(key, shift, false), |f, _| Ok(f))
            .unwrap();
    };
    select(&mut app, "A2", "ArrowUp");
    click(&mut app, "sum");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("address").as_deref(), Some("A3"));
    assert_eq!(app.host.text("result").as_deref(), Some("10"));
    assert_eq!(app.host.focus(), app.host.find("selection"));
    assert!(export(&mut app).contains("\n=SUM(A1:A2)\t"));
    select(&mut app, "A1", "ArrowDown");
    assert!(app.host.find("sum").is_none());
    click(&mut app, "undo");
    settle(&mut app, &rx);
    assert_eq!(export(&mut app), source);
    select(&mut app, "A1", "ArrowRight");
    click(&mut app, "sum");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("expression").as_deref(), Some("=SUM(A1:B1)"));
    assert_eq!(app.host.text("result").as_deref(), Some("8"));
    click(&mut app, "A1");
    click(&mut app, "clear-cells");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-C1").as_deref(), Some("0"));
    select(&mut app, "C2", "ArrowDown");
    click(&mut app, "sum");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("result").as_deref(), Some("#CYCLE!"));
}

#[test]
fn seeded_sum_does_not_redirect_a_pending_paste() {
    let (mut app, _) = open_with_wake("2\t3\t");
    app.dispatch(
        Input::Stroke(
            "ArrowRight",
            Held {
                shift: true,
                ..Held::default()
            },
            false,
        ),
        |f, _| Ok(f),
    )
    .unwrap();
    let stale = pointer(&app, "sum").map(|input| app.targets().capture(input));
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "4\t5").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    assert!(app.host.find("sum").is_none());
    for message in stale {
        app.deliver(message, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(app.host.text("range").as_deref(), Some("A1:B1"));
    assert_eq!(app.host.field_text(face.field.node), "4\t5");
    assert_eq!(app.host.title(), Some("Sheet"));
}
