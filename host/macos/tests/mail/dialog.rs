use super::exercise_list_fixture;

#[test]
#[ignore = "checks native sheet allocations without a router"]
fn dialog_insets() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "DialogInsets",
            include_str!("dialog-insets.contract"),
            include_str!("DialogInsets.swift"),
        );
    }
}

#[test]
#[ignore = "checks fitted route heights and nested detents in AppKit windows"]
fn route_heights() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "RouteHeights",
            include_str!("route-heights.contract"),
            include_str!("RouteHeights.swift"),
        );
    }
}

#[test]
#[ignore = "edits a name and confirms an archive preference in native AppKit alerts"]
fn rename_alert() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Rename",
            include_str!("rename.contract"),
            include_str!("Rename.swift"),
        );
    }
}

#[test]
#[ignore = "retires a queued prompt before AppKit presents its sheet"]
fn rename_retirement() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "RenameRetirement",
            include_str!("rename.contract"),
            include_str!("RenameRetirement.swift"),
        );
    }
}

#[test]
#[ignore = "opens two AppKit windows and records the element each suggests to VoiceOver"]
fn default_focus() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "DefaultFocus",
            include_str!("default-focus.contract"),
            include_str!("DefaultFocusWindow.swift"),
        );
    }
}

#[test]
#[ignore = "reads the names that Voice Control takes for a button in an AppKit window"]
fn input_labels() {
    exercise_list_fixture(
        false,
        "InputLabels",
        include_str!("../../../../apple/tool/tests/accessibility/input-labels.contract"),
        include_str!("InputLabelsWindow.swift"),
    );
}

#[test]
#[ignore = "asks the focused control and its AppKit window to cancel selection"]
fn accessibility_cancel() {
    exercise_list_fixture(
        false,
        "Cancel",
        include_str!("cancel.contract"),
        include_str!("CancelWindow.swift"),
    );
}

#[test]
#[ignore = "reads the value of a button beside its name in an AppKit window"]
fn button_value() {
    exercise_list_fixture(
        false,
        "ButtonValue",
        include_str!("../../../../apple/tool/tests/accessibility/button-value.contract"),
        include_str!("ButtonValueWindow.swift"),
    );
}

#[test]
#[ignore = "reads merged summaries in an AppKit window as their background and count change"]
fn merged_names() {
    exercise_list_fixture(
        false,
        "MergedNames",
        include_str!("merged-names.contract"),
        include_str!("MergedNamesWindow.swift"),
    );
}

#[test]
#[ignore = "runs an element's actions in an AppKit window while their button changes"]
fn access_actions() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "AccessActions",
            include_str!("access-actions.contract"),
            include_str!("AccessActionsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "reads the speech and the details of elements in an AppKit window as they change"]
fn spoken_details() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "SpokenDetails",
            include_str!("spoken-details.contract"),
            include_str!("SpokenDetailsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "adjusts the app's own spinbutton in an AppKit window as VoiceOver does"]
fn own_spinbutton() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "OwnSpinbutton",
            include_str!("spinbutton.contract"),
            include_str!("SpinbuttonWindow.swift"),
        );
    }
}

#[test]
#[ignore = "adjusts sliders in an AppKit window and reads their text as VoiceOver does"]
fn slider_text() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "SliderText",
            include_str!("slider-text.contract"),
            include_str!("SliderTextWindow.swift"),
        );
    }
}

#[test]
#[ignore = "joins an element's actions and hides those of buttons that no window shows"]
fn access_shown() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "AccessShown",
            include_str!("access-shown.contract"),
            include_str!("AccessShownWindow.swift"),
        );
    }
}

#[test]
#[ignore = "opens a real AppKit window"]
fn flip_transitions() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Flip",
            include_str!("flip.contract"),
            include_str!("FlipWindow.swift"),
        );
    }
}

#[test]
#[ignore = "replaces a page in an AppKit window and reads its reused views"]
fn recycled_transforms() {
    // An app without a virtualized list keeps its engine on the main thread.
    exercise_list_fixture(
        false,
        "RecycledTransforms",
        include_str!("recycled-transforms.contract"),
        include_str!("RecycledTransformsWindow.swift"),
    );
}

#[test]
#[ignore = "drags a card in an AppKit window"]
fn tilt_card() {
    exercise_list_fixture(
        false,
        "Tilt",
        include_str!("tilt.contract"),
        include_str!("TiltWindow.swift"),
    );
}

#[test]
#[ignore = "unfolds a row in the list of an AppKit window"]
fn unfolded_row() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "UnfoldedRow",
            include_str!("unfolded-row.contract"),
            include_str!("UnfoldedRowWindow.swift"),
        );
    }
}

#[test]
#[ignore = "holds buttons in an AppKit window and records their look and cues"]
fn press_look() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "PressLook",
            include_str!("press-look.contract"),
            concat!(
                include_str!("PressRecorder.swift"),
                include_str!("PressLook.swift")
            ),
        );
    }
}

#[test]
#[ignore = "reads headings and descriptions from an AppKit window as an assistive app does"]
fn headings_and_descriptions() {
    let contract = include_str!("headings.contract");
    // Without a named text, the app has no code that sets or clears the value of one.
    let unnamed = contract.replace(" aria-label=\"Nine hours\"", "");
    for (worker, contract) in [(false, contract), (true, &unnamed)] {
        exercise_list_fixture(
            worker,
            "Headings",
            contract,
            include_str!("HeadingsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "samples the panel in an offscreen AppKit window"]
fn dialog_backdrop() {
    exercise_list_fixture(
        false,
        "DialogBackdrop",
        include_str!("../../../../apple/tool/tests/alerts/backdrop.contract"),
        include_str!("DialogBackdrop.swift"),
    );
}

#[test]
#[ignore = "sends keys to the editor in a route sheet and to its presenter on return"]
fn sheet_return() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "SheetReturn",
            include_str!("sheet-return.contract"),
            include_str!("SheetReturn.swift"),
        );
    }
}

#[test]
#[ignore = "opens one dialog as a sheet and as a popover under an inert parent"]
fn modal_popover() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ModalPopover",
            include_str!("../../../../apple/tool/tests/dialog_access/modal-popover.contract"),
            include_str!("ModalPopover.swift"),
        );
    }
}

#[test]
#[ignore = "searches the same VoiceOver rotor across a list update in an AppKit window"]
fn list_rotor() {
    let mut rows: Vec<_> = (1..=2000).map(|n| n.to_string()).collect();
    for (index, label) in [(0, "A"), (1, "B"), (1499, "C"), (1999, "D")] {
        rows[index] = label.into();
    }
    let source = include_str!("../../../../apps/apple-list/a-rotor.contract")
        .replace(
            r#"rows: string[4] = ["A", "B", "C", "D"]"#,
            &format!("rows: string[2000] = {rows:?}"),
        )
        .replace(
            "text `Presses ${presses}`",
            r#"text `Presses ${presses}` testId="count""#,
        );
    let source = source
        + r#"      button "Open" commandfor="cover" command="show-modal" testId="open"
      dialog id="cover" aria-label="Cover" width=280 height=180:
        button "Done" commandfor="cover" command="close" testId="done"
      list height=80 -exact-rotor=Rotor(name="Groups", keys=["First", "Last"]):
        for item in ["First", "Last"] key=item:
          column role="group" aria-label="Answer":
            button item press=choose testId=item
            button "More" press=choose testId=(item + "More")
"#;
    exercise_list_fixture(false, "Rotor", &source, include_str!("RotorWindow.swift"));
}

#[test]
#[ignore = "checks the commands and events of a dialog opened two ways in AppKit"]
fn panel_commands() {
    let mut source =
        include_str!("../../../../apple/tool/tests/alerts/panel-commands.contract").to_owned();
    for worker in [false, true] {
        // The worker serves windows with a virtual list or a workspace.
        if worker {
            source.push_str(
                r#"      list virtualized=true estimated-item-height=20 width=200 height=40:
        for item in ["One", "Two"] key=item:
          text item height=20
"#,
            );
        }
        exercise_list_fixture(
            worker,
            "PanelCommands",
            &source,
            include_str!("PanelCommands.swift"),
        );
    }
}

#[test]
#[ignore = "seeks unmounted answers in an AppKit window"]
fn list_rotor_seeks_unmounted_rows() {
    let source = include_str!("../../../../apple/tool/tests/accessibility/a-rotor-window.contract")
        .replace("string[4] = [\"C\"", "string[5] = [\"Answer 900\", \"C\"")
        .replace(
            "testId=row",
            "testId=row aria-hidden=(row == \"Answer 900\" || row == \"Answer 1999\")",
        )
        .replace(
            "count ${rows.length}`",
            "count ${rows.length}` testId=\"count\"",
        )
        .replace("text edit", "text edit testId=\"edit\"");
    for worker in [false, true] {
        exercise_list_fixture(worker, "FarRotor", &source, include_str!("FarRotor.swift"));
    }
}

#[test]
#[ignore = "asks a running AppKit window to close and its app to quit"]
fn beforeunload_reviews_close_and_quit() {
    exercise_list_fixture(
        false,
        "Unload",
        include_str!("unload.contract"),
        include_str!("UnloadWindow.swift"),
    );
}

#[test]
#[ignore = "asks a kept AppKit window to close and its app to quit"]
fn beforeunload_kept_window() {
    exercise_list_fixture(
        false,
        "UnloadKept",
        &include_str!("unload.contract").replace("    cancelClose()\n", ""),
        include_str!("UnloadWindow.swift"),
    );
}

#[test]
#[ignore = "saves over HTTP while AppKit waits for a quit reply"]
fn beforeunload_kept_http() {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(&stream).lines();
        assert_eq!(lines.next().unwrap().unwrap(), "POST /edited HTTP/1.1");
        while !lines.next().unwrap().unwrap().is_empty() {}
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Type: application/json\r\n\r\ntrue").unwrap();
    });
    let contract = include_str!("unload.contract")
        .replace(
            "component App:",
            &format!(
                r#"source write(value: string) -> bool:
  url "http://{address}/{{value}}"
  method "POST"

component App:
  mutation saved as shape bool then stay
  action upload:
    send saved = write(draft)"#
            ),
        )
        .replace(
            "      if leaving:",
            "      if leaving:\n        button \"Upload\" testId=\"upload\" press=upload",
        );
    exercise_list_fixture(
        false,
        "UnloadHTTP",
        &contract,
        include_str!("UnloadWindow.swift"),
    );
    server.join().unwrap();
}
