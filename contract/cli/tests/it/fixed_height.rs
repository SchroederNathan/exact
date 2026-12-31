//! `lower-fixed-height`: one warning for buttons whose plain `height` cuts a title that grows.

/// The place and message of each warning for an app with this view.
fn warned(view: &str, host: Option<&str>) -> Vec<(u32, String)> {
    let source = format!(
        "style Tall:\n  height=46\nstyle Roomy:\n  min-height=46\ncomponent App:\n  state n = 1\n  action go:\n    n = 2\n  view:\n    column:\n{view}"
    );
    let path = std::path::Path::new("app.contract");
    let report = contract::CompileSession::new().check_path_source_for_target(path, &source, host);
    assert!(report.ok, "{view}: {:?}", report.diagnostics);
    let found = report.diagnostics.into_iter().map(|d| d.error);
    found
        .filter(|e| e.id == "lower-fixed-height")
        .map(|e| (e.span.line, e.message))
        .collect()
}

#[test]
fn a_fixed_height_around_a_title_that_grows_is_named_once() {
    let one = "      button \"Save\" height=46 press=go\n";
    for host in [None, Some("web"), Some("ios"), Some("android")] {
        let [(11, message)] = &warned(one, host)[..] else {
            panic!("{host:?} needs one warning");
        };
        assert!(message.contains("`min-height=46`"), "{message}");
    }
    for view in [
        "      button \"Save\" class=Tall press=go\n",
        "      button height=40 press=go:\n        text \"Save\" font-size=\"max(15px, 1rem)\"\n",
        "      button height=40 press=go:\n        image \"symbol:add\"\n        text `${n} letters`\n",
    ] {
        assert_eq!(warned(view, None).len(), 1, "{view}");
    }
    let many = one.repeat(3);
    let [(11, message)] = &warned(&many, None)[..] else {
        panic!("three buttons need one warning, at the first");
    };
    assert!(message.starts_with("3 buttons"), "{message}");
}

#[test]
fn a_height_that_fits_is_quiet() {
    for view in [
        // An icon, drawn or written.
        "      button aria-label=\"Add\" width=44 height=44 press=go:\n        image \"symbol:add\"\n",
        "      button \"×\" aria-label=\"Close\" width=44 height=44 press=go\n",
        "      button (n == 1 ? \"Ann\" : \"Bo\") width=44 height=44 press=go\n",
        // A button for a key alone.
        "      button \"Stop\" height=1 press=go\n",
        // A title that keeps its size.
        "      button \"Save\" height=46 font-size=15 press=go\n",
        "      button height=46 press=go:\n        text \"Save\" font-size=\"15px\"\n",
        // Room to grow, or a choice.
        "      button \"Save\" class=Roomy press=go\n",
        "      button \"Save\" height=\"3rem\" press=go\n",
        "      button \"Save\" height=\"46px\" press=go\n",
        "      button \"Save\" height=120 press=go\n",
        "      box height=46:\n        text \"Save\"\n",
    ] {
        assert_eq!(warned(view, None), [], "{view}");
    }
    let one = "      button \"Save\" height=46 press=go\n";
    assert_eq!(warned(one, Some("macos")), [], "text keeps one size there");
}
