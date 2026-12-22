use super::*;

#[test]
fn seeded_if_checks_syntax_before_reads_and_compares_unrounded_numbers() {
    let nested = format!("{}1{}", "IF(0,0,".repeat(25), ")".repeat(25));
    let huge = "9".repeat(170);
    let app = open(&format!(
        "={nested}\t=IF(A1,0,2+)\t{huge}\t=IF(C1*C1>0,1,0)\t=IF(1,3,C1*C1)\n\
         =0.1+0.2\t=IF(A2=0.3,1,0)\t=IF(1,1,{nested})\t=IF(2<>1,4,9)\t=IF(3>=3,5,0)"
    ));
    for (address, expected) in [
        ("A1", "#DEPTH!"),
        ("B1", "#ERROR!"),
        ("D1", "#NUM!"),
        ("E1", "3"),
        ("A2", "0.3"),
        ("B2", "0"),
        ("C2", "#DEPTH!"),
        ("D2", "4"),
        ("E2", "5"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn seeded_if_recalculates_the_order_and_total_on_edit_and_undo() {
    let source = include_str!("../../../../apps/sheet/Restock.tsv").trim_end();
    let (mut app, rx) = open_with_wake(source);
    let check = |app: &Display<Table>, order, total| {
        assert_eq!(app.host.text("value-E2").as_deref(), Some(order));
        assert_eq!(app.host.text("value-F6").as_deref(), Some(total));
    };
    check(&app, "6", "52");
    click(&mut app, "B2");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let change = draft.replace(0..0, "14").unwrap().unwrap();
    app.deliver(app.targets().edit(change), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "apply");
    settle(&mut app, &rx);
    check(&app, "0", "28");
    let saved = export(&mut app);
    assert_eq!(saved, source.replacen("Pencils\t6", "Pencils\t14", 1));
    check(&open(&saved), "0", "28");
    click(&mut app, "undo");
    settle(&mut app, &rx);
    check(&app, "6", "52");
}

#[test]
fn seeded_if_fill_translates_both_branches_without_spending_reads_on_skipped_ranges() {
    let mut table = String::from("1\t=IF(A1<$A$1,SUM(A1:A$512),a1)");
    for n in 2..=512 {
        table.push_str(&format!("\n{n}"));
    }
    let (mut app, rx) = open_with_wake(&table);
    click(&mut app, "B1");
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    app.dispatch(Input::Stroke("End", shift, false), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "fill-down");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-B512").as_deref(), Some("512"));
    assert!(export(&mut app).ends_with("512\t=IF(A512<$A$1,SUM(A512:A$512),a512)"));

    let (mut app, rx) = open_with_wake("2\t=if(0,Z1,A1)\t");
    click(&mut app, "B1");
    app.dispatch(Input::Stroke("ArrowRight", shift, false), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "fill-right");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-C1").as_deref(), Some("2"));
    assert!(export(&mut app).ends_with("=if(0,AA1,B1)"));
}

#[test]
fn seeded_if_only_reads_the_selected_branch_but_parses_both() {
    let app = open(concat!(
        "5\t0\tlabel\t=IF(A1>B1,7,1/B1)\t=IF(B1,C1,8)\t=IF(1,F1,0)\n",
        "=IF(A1<=5,2*3,A2)\t=IF(1<>1,F1,9)\t=IF(2>=3,0,F1)\t=IF(1,2,3+)\t=IF(0,1)\t=IF(1,0,2,3)\n",
        "=IF(0,AVERAGE(C1:C1),4)\t=IF(1,8,SUM(B3:B3))\t=IF(1,5,Z99)\t=IF(C1,1,2)\t=IF(1<2<3,1,0)\t=IF(1,1/0,0)\n",
        "=if( 1+2*2 = A1 , IF(0,42,-3),0)+8\t=IF(-1,2,3)\t=IF(1,1,IF(0,1/0,C4))\t=IF(0,1,AA1)\t=IF(2<=1,1,0)\t=IF(F1,2,3)"
    ));
    for (address, expected) in [
        ("D1", "7"),
        ("E1", "8"),
        ("F1", "#CYCLE!"),
        ("A2", "6"),
        ("B2", "9"),
        ("C2", "#CYCLE!"),
        ("D2", "#ERROR!"),
        ("E2", "#ERROR!"),
        ("F2", "#ERROR!"),
        ("A3", "4"),
        ("B3", "8"),
        ("C3", "5"),
        ("D3", "#VALUE!"),
        ("E3", "#ERROR!"),
        ("F3", "#DIV/0!"),
        ("A4", "5"),
        ("B4", "2"),
        ("C4", "1"),
        ("D4", "#REF!"),
        ("E4", "0"),
        ("F4", "#CYCLE!"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}
