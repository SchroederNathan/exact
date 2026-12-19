use super::{finding, finding_sites, run};

#[test]
fn android_check_admits_dialog_detents_and_refuses_non_dialog_targets() {
    let valid = br#"component App:
  state compact = false
  view:
    column:
      dialog id="sheet" closedby="any" navigationDetent=(compact ? "240" : "medium large") navigationGrabber=(compact ? "visible" : "auto"):
        text "Sheet"
"#;
    let (ok, _) = run(
        "exact check android app.contract",
        &[("app.contract", valid)],
    );
    assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);

    let non_dialog = br#"component App:
  view:
    column navigationDetent="medium large" navigationGrabber="hidden":
      text "Not a dialog"
"#;
    let (bad, _) = run(
        "exact check android app.contract",
        &[("app.contract", non_dialog)],
    );
    assert_ne!(bad.exit_code, 0, "{:?}", bad.findings);
    for key in ["prop.navigationDetent", "prop.navigationGrabber"] {
        assert!(
            finding(&bad, key).is_some(),
            "missing {key}: {:?}",
            bad.findings
        );
    }
}

#[test]
fn check_and_build_distinguish_owned_motion_from_unplayed_timings() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column:
      button "Flip" press=flip
      view translate=(on ? "240px 0px" : "0px 0px") transition="translate 3000ms linear"
      view opacity=(on ? 0.1 : 1) transition="opacity 3000ms linear"
      view border-width=3 border-style="dashed" border-color="#ffffff"
      view scale=1.25 transition="scale 150ms ease"
      view transition="scale 150ms ease, opacity 1s linear"
      view border-top-style=(on ? "dotted" : "solid") border-top-color="#ffffff"
      view border="1px solid #ffffff"
      view border-left="1px dashed #ffffff"
"##;
    let files = [("app.contract", source.as_bytes())];
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let (out, _) = run(command, &files);
        assert_eq!(out.exit_code, 1, "{command}");
        let check = |key, lines: &[usize], attr, fix: &str| {
            let sites = finding_sites(&out, key);
            assert_eq!(
                sites.iter().map(|s| s.1).collect::<Vec<_>>(),
                lines,
                "{key}"
            );
            let issue = finding(&out, key).unwrap();
            let range = issue.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], attr);
            assert!(issue.expected.as_deref().unwrap().contains(fix));
        };
        assert!(finding(&out, "host.android.transition.translate").is_none());
        check(
            "host.android.transition.opacity",
            &[12],
            "transition",
            "opacity",
        );
        assert!(finding(&out, "host.android.border-pattern").is_none());
    }
    let (ios, _) = run("exact check ios", &files);
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
}

#[test]
fn android_check_and_build_accept_patterned_edges() {
    let source = br##"component App:
  state on = false
  view:
    column width=232 height=88:
      view position="absolute" left=0 right=0 height=0 border-top-style="dashed" border-top-width=1 border-top-color="#ffffff" opacity=0.45
      view border-radius=6 border-width=2 border-style=(on ? "dotted" : "solid") border-color="#ffffff"
      view border-left="1px dashed #ffffff"
"##;
    let app = br#"{"app":{"id":"org.exact.borders","name":"Borders"}}"#;
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let (out, _) = run(command, &[("app.contract", source), ("app.json", app)]);
        assert_eq!(out.exit_code, 0, "{command} {:?}", out.findings);
    }
}

#[test]
fn immediate_changes_and_canvas_timings_pass() {
    let source = br##"component App:
  state on = false
  view:
    column:
      view translate=(on ? "240px 0px" : "0px 0px") opacity=(on ? 0.1 : 1)
      view translate=(on ? "240px 0px" : "0px 0px") opacity=(on ? 0.1 : 1)
        transition=(on ? "translate 250ms ease, opacity 1s linear" : "none")
      view scale=1.25 transition="scale 150ms ease" -exact-layout-transition="200ms linear"
      view transition="opacity 1s, opacity 0s, translate 0s"
      view transition="none" border-style=(on ? "solid" : "none") border-color="#ffffff"
"##;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn android_open_url_admits_only_the_standalone_call_without_a_reply() {
    let check = |args: &str, manifest: &[u8]| {
        let source = format!(
            "component App:\n  action go:\n    openURL({args})\n  view:\n    button id=\"status\" press=go:\n      text \"Settings\"\n"
        );
        run(
            "exact check android",
            &[("app.contract", source.as_bytes()), ("app.json", manifest)],
        )
        .0
    };
    let app = br#"{"app":{"id":"org.exact.settings","name":"Settings"}}"#;
    let open = check("\"app-settings:\"", app);
    assert_eq!(open.verdict, super::Verdict::Pass, "{:?}", open.findings);
    let reply = check("\"https://example.com\", \"status\"", app);
    assert!(
        finding(&reply, "command.openURL.reply")
            .and_then(|d| d.expected.as_deref())
            .is_some_and(|hint| hint.contains("Call openURL(url)")),
        "{:?}",
        reply.findings
    );
    let world = check(
        "\"app-settings:\"",
        br#"{"app":{"id":"org.exact.game","name":"Game"},"worlds":{"world":"game"}}"#,
    );
    assert!(
        finding(&world, "command.openURL").is_some(),
        "{:?}",
        world.findings
    );
}

#[test]
fn check_accepts_initial_end_only_on_the_standalone_host() {
    let source =
        include_bytes!("../../../android/hybrid/tests/fixtures/list-placement/app.contract");
    let (checked, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(checked.exit_code, 0, "{:?}", checked.findings);
    let origin = include_str!("../../../contract/corpus/origin-collection.contract")
        .replace("virtualized=true", "virtualized=true scroll-start=\"end\"");
    let (refused, _) = run(
        "exact check android",
        &[("app.contract", origin.as_bytes())],
    );
    assert!(
        refused.exit_code != 0
            && refused
                .findings
                .iter()
                .any(|d| d.message.contains("lower-collection-port")),
        "{:?}",
        refused.findings
    );
}
