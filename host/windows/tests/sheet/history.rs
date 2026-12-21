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
