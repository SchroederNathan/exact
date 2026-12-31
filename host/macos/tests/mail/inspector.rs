use super::exercise_list_fixture;

pub(super) fn exercise_inspector(worker: bool) {
    // A hierarchy reader selects a different resize path from a plain window.
    let source = include_str!("inspector.contract");
    let plain = source
        .lines()
        .filter(|line| {
            !line.contains("exactNativeChain(")
                && !line.contains("exactGeometry(")
                && !line.contains("firstTop(chain)")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let padded = source.replace(
        r#"list id="info-list" padding-bottom=(spacing == 2 ? 84 : 0)"#,
        r#"list id="info-list" padding-bottom="min(20px, var(--exact-safe-area-inset-bottom, 0px))""#,
    );
    for (contract, chain, pays) in [
        (source, true, false),
        (plain.as_str(), false, false),
        (padded.as_str(), true, true),
    ] {
        let window = include_str!("InspectorWindow.swift");
        exercise_list_fixture(
            worker,
            "Inspector",
            contract,
            &format!("private let checksWidths = false\nprivate let checksChain = {chain}\nprivate let padded = {pays}\n{window}"),
        );
    }
}

#[test]
#[ignore = "moves an AppKit inspector divider and reopens the route"]
fn inspector_column_widths() {
    let source = include_str!("inspector.contract")
        .replace(r#"home "/":"#, r#"home "/" split width=220 minWidth=460:"#)
        .replace(r#" navigationSplit="split""#, "")
        .replace(
            r#"info "/detail/info" detents"#,
            r#"info "/detail/info" inspector width=320 minPane=260 maxPane=420 detents"#,
        );
    let window = include_str!("InspectorWindow.swift");
    exercise_list_fixture(
        false,
        "Inspector",
        &source,
        &format!("private let checksWidths = true\nprivate let checksChain = true\nprivate let padded = false\n{window}"),
    );
}
