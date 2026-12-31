use super::*;

#[test]
fn an_absolute_scroll_keeps_the_clip_when_new_rows_are_shorter() {
    let (mut engine, node) = boot(&short_row());
    scroll_and_take(&mut engine, node, ScrollMotion::Offset(2990.));
    let window = engine.probe_window_position(node).unwrap();
    assert_eq!((window.offset, window.maximum), (2980., 2980.));
}

/// A desktop host reports the reader's own scrolling. Rows above that turn out taller than their
/// estimate leave the row under the reader where it is.
#[test]
fn a_reported_scroll_keeps_the_row_under_the_reader() {
    let source = VIRTUAL_LIST
        .replace("row width=", "row testId=`item-${i}` width=")
        .replace("height=40\n", "height=(i == 38 ? 70 : 40)\n");
    for (reported, moved) in [(true, 30.), (false, 0.)] {
        let (mut engine, node) = boot(&source);
        let position = ScrollPosition {
            offset: 1610.,
            maximum: 3000.,
        };
        engine.post(Event::Scroll {
            node,
            motion: ScrollMotion::Offset(position.offset),
            position: reported.then_some(position),
        });
        assert_eq!(engine.run(), Verdict::Accepted);
        let window = engine.probe_window_position(node).unwrap();
        assert_eq!(window.offset, 1610. + moved, "reported: {reported}");
    }
}

// The unmeasured prefix can move the apparent end. Check the row
// against the viewport, where that prefix cancels out.
#[test]
fn absolute_jump_and_reverse_moves() {
    for (short, tall) in [(73, 78), (67, 78), (40, 78), (69, 70), (60, 63)] {
        let height = format!("(i == {short} ? 20 : i == {tall} ? 60 : 40)");
        let src = VIRTUAL_LIST
            .replace("row width=", "row testId=`item-${i}` width=")
            .replace("height=40\n", &format!("height={height}\n"));
        let (mut engine, list, initial) = boot_revision(&src, Column::Web);
        let mut snapshot = exact_scene::Snapshot::default();
        snapshot.apply(&initial).unwrap();
        let mut heights = [40.; 80];
        heights[short] = 20.;
        heights[tall] = 60.;
        let mut prefix = [0.; 81];
        for (i, height) in heights.into_iter().enumerate() {
            prefix[i + 1] = prefix[i] + height;
        }
        let end = prefix[80] - 200.;
        for (motion, want) in [
            (ScrollMotion::Offset(4000.), end),
            (ScrollMotion::By(-115.), end - 115.),
            (ScrollMotion::By(-115.), end - 230.),
        ] {
            let row = prefix.partition_point(|&x| x <= want) - 1;
            if let Some(rev) = scroll_and_take(&mut engine, list.node, motion) {
                snapshot.apply(&rev).unwrap();
            }
            let pos = engine.probe_window_position(list.node).unwrap();
            let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
                test_id: format!("item-{row}"),
            }) else {
                panic!("missing {row}")
            };
            let actual = f64::from(
                snapshot.window_frame(id).unwrap().1 - snapshot.window_frame(list.node).unwrap().1,
            ) - pos.offset;
            assert_eq!(
                actual,
                prefix[row] - want,
                "rows {short} and {tall}, offset {want}, expected row {row}"
            );
        }
    }
}

fn short_row() -> String {
    VIRTUAL_LIST.replace("height=40\n", "height=(i == 73 ? 20 : 40)\n")
}

fn listening(on_scroll: &str) -> String {
    short_row()
        .replace(
            "  view",
            r#"  state log = ""
  action moved(x: number, y: number, e: ScrollEvent)
    log = `${log} ${y}/${e.scrollHeight}`
  action done
    log = `${log} end`
  view"#,
        )
        .replace("  action done", &format!("{on_scroll}  action done"))
        .replace("list id=", "list scroll=moved scrollend=done id=")
        + "      text log testId=\"log\" height=0\n"
}

#[test]
fn a_listener_sees_the_landing_once_before_the_reverse_moves() {
    let source = listening("").replace(" scrollend=done", "");
    let (mut engine, list) = boot(&source);
    for motion in [
        ScrollMotion::Offset(2990.),
        ScrollMotion::Offset(2980.),
        ScrollMotion::By(-115.),
        ScrollMotion::By(-115.),
    ] {
        scroll_and_take(&mut engine, list, motion);
    }
    assert_eq!(
        text_of(&mut engine, "log"),
        " 2980/3180 2865/3180 2750/3180"
    );
    assert_eq!(engine.probe_window_position(list).unwrap().offset, 2750.);
}

#[test]
fn a_completion_listener_alone_keeps_the_destination() {
    let source = listening("").replace(" scroll=moved", "");
    let (mut engine, list) = boot(&source);
    scroll_and_take(&mut engine, list, ScrollMotion::Offset(2990.));
    assert_eq!(engine.probe_window_position(list).unwrap().offset, 2980.);
    if !cfg!(exact_native) {
        assert_eq!(text_of(&mut engine, "log"), " end");
    }
}

#[test]
fn a_host_without_placement_reaches_the_measured_end() {
    let (mut engine, list) = boot_report(&short_row());
    assert_eq!(
        report(&mut engine, list, "2990/3000", exact_scene::Phase::Changed),
        Verdict::Accepted
    );
    let window = engine.probe_window_position(list.node).unwrap();
    assert_eq!((window.offset, window.maximum), (2980., 2980.));
}

#[test]
fn a_jump_during_a_scroll_reports_only_the_measured_landing() {
    use exact_scene::Phase::{Changed, Completed};
    for (start, jump, landed, expected) in [
        (
            "40/3000",
            "2990/3000",
            "2980/2980",
            " 40/3200 2980/3180 end",
        ),
        (
            "40/3000",
            "3000/3000",
            "2980/2980",
            " 40/3200 2980/3180 end",
        ),
        // The host already reports part of the reduction.
        (
            "40/2995",
            "2990/2995",
            "2980/2980",
            " 40/3195 2980/3180 end",
        ),
        // The host reserves another 84 points below the rows.
        (
            "40/3084",
            "3074/3084",
            "3064/3064",
            " 40/3284 3064/3264 end",
        ),
    ] {
        let (mut engine, mut list) = boot_report(&listening(""));
        #[cfg(exact_native)]
        engine.set_list_placement(true, 0.5);
        engine.set_scroll_interactive(true);
        for at in [start, jump, jump] {
            assert_eq!(report(&mut engine, list, at, Changed), Verdict::Accepted);
        }
        let h = engine.take_revision().unwrap().unwrap().header;
        assert_eq!(report(&mut engine, list, jump, Changed), Verdict::Accepted);
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
        list.revision = h.revision;
        engine.set_scroll_interactive(false);
        assert_eq!(
            report(&mut engine, list, landed, Completed),
            Verdict::Accepted
        );
        assert_eq!(text_of(&mut engine, "log"), expected);
    }
}

#[test]
fn a_scroll_command_can_shorten_the_list_at_the_landing() {
    let source = listening("    if rows.length == 80\n      rows = range(60)\n")
        .replace(" scrollend=done", "");
    let (mut engine, node) = boot(&source);
    scroll_and_take(&mut engine, node, ScrollMotion::Offset(2990.));
    assert_eq!(engine.list_rows(node).unwrap().count, 60);
    assert_eq!(text_of(&mut engine, "log"), " 2980/3180");
    scroll_and_take(&mut engine, node, ScrollMotion::Offset(2200.));
    assert_eq!(text_of(&mut engine, "log"), " 2980/3180 2200/2400");
}

#[test]
fn a_scroll_handler_can_change_the_rows_at_the_landing() {
    use exact_scene::Phase::{Changed, Completed};
    for (count, jump, landing, applied, movement) in [
        (60, "2990/3000", " 2980/3180", "2200/2200", " 2200/2400"),
        (60, "3074/3084", " 3064/3264", "2284/2284", " 2284/2484"),
        (90, "2990/3000", " 2980/3180", "2980/3380", ""),
    ] {
        let source = listening(&format!(
            "    if rows.length == 80\n      rows = range({count})\n"
        ));
        let (mut engine, mut list) = boot_report(&source);
        assert_eq!(report(&mut engine, list, jump, Changed), Verdict::Accepted);
        let h = engine.take_revision().unwrap().unwrap().header;
        // The host can repeat the old clip until it applies the edit.
        assert_eq!(report(&mut engine, list, jump, Changed), Verdict::Accepted);
        assert_eq!(text_of(&mut engine, "log"), landing);
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
        list.revision = h.revision;
        assert_eq!(engine.list_rows(list.node).unwrap().count, count);
        for phase in [Changed, Completed] {
            assert_eq!(report(&mut engine, list, applied, phase), Verdict::Accepted);
        }
        assert_eq!(
            text_of(&mut engine, "log"),
            format!("{landing}{movement} end")
        );
    }
}

#[cfg(all(
    exact_native,
    any(exact_host_appkit, exact_list_reveals, target_os = "ios")
))]
#[test]
fn a_scroll_handler_can_move_again_from_the_landing() {
    use exact_core_engine::HostCommand;
    let source = listening("    if y == 2980\n      scrollBy(\"messages\", 0, -115)\n");
    let column = if cfg!(exact_host_appkit) {
        Column::Mac
    } else {
        Column::Ios
    };
    for ranged in [false, true] {
        let (mut engine, list, _) = boot_revision(&source, column);
        let ack = if ranged {
            assert_eq!(
                report(&mut engine, list, "2990/3000", exact_scene::Phase::Changed),
                Verdict::Accepted
            );
            let h = engine.take_revision().unwrap().unwrap().header;
            let ack = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
            ack
        } else {
            let h = scroll_and_take(&mut engine, list.node, ScrollMotion::Offset(2990.))
                .unwrap()
                .header;
            Acknowledgement::new(h.session, h.revision, h.generation)
        };
        let commands = engine.take_acknowledged_host_commands(ack);
        let [HostCommand::ScrollBy(node, [_, delta])] = commands.as_slice() else {
            panic!("expected one scroll command, got {commands:?}");
        };
        assert_eq!((*node, f32::from_bits(*delta)), (list.node, -115.));
        scroll_and_take(
            &mut engine,
            *node,
            ScrollMotion::By(f32::from_bits(*delta).into()),
        );
        assert_eq!(text_of(&mut engine, "log"), " 2980/3180 2865/3180");
    }
}
