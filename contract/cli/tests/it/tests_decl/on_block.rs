//! `on macos` and its indented steps, inside a test and above the tests.

fn refused(src: &str) -> (u32, String) {
    let error = contract::tests(src).expect_err(src);
    (error.span.line, error.message)
}

#[test]
fn an_on_block_names_the_platforms_of_its_steps() {
    // Each platform has its own launch lines and names.
    let src = r#"on macos
  size 700x500
on web, ios
  size 390x844

test "a"
  on macos
    at "/mac"
  on web:
    at "/web"
    remember layout "box" as before
  tap "box"
  on web
    expect layout "box" width == layout before width
"#;
    let tests = contract::tests(src).unwrap();
    let json: serde_json::Value = serde_json::from_str(&contract::tests_json(&tests)).unwrap();
    assert_eq!(
        json[0]["steps"][2],
        serde_json::json!({"op": "on", "hosts": ["macos"], "line": 7, "steps": [
            {"op": "at", "value": "/mac", "line": 8}
        ]})
    );
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("app.contract");
    for (platform, kinds, skipped) in [
        ("macos", &["Size", "At", "Tap"][..], &[3, 9, 13][..]),
        (
            "web",
            &["Size", "At", "RememberLayout", "Tap", "ExpectLayout"],
            &[1, 7],
        ),
        ("linux", &["Tap"], &[1, 3, 7, 9, 13]),
    ] {
        let test = contract::app_tests(src, &entry, platform)
            .unwrap()
            .remove(0);
        let ran: Vec<_> = test.steps.iter().map(|s| s.kind()).collect();
        assert_eq!(ran, kinds, "{platform}");
        let left_out: Vec<_> = test.skipped.iter().map(|s| s.span().line).collect();
        assert_eq!(left_out, skipped, "{platform}");
    }
}

/// A test's own launch line for one platform replaces the shared one there alone.
#[test]
fn a_launch_line_for_one_platform_leaves_the_shared_line_on_the_others() {
    let src = "size 390x844\ntest \"a\"\n  on macos\n    size 700x500\n  tap \"b\"\n";
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("app.contract");
    for (platform, expected) in [("macos", vec![700.]), ("web", vec![390.])] {
        let test = contract::app_tests(src, &entry, platform)
            .unwrap()
            .remove(0);
        let widths = test.steps.iter().filter_map(|step| match step {
            contract_syntax::Step::Size { width, .. } => Some(*width),
            _ => None,
        });
        assert_eq!(widths.collect::<Vec<_>>(), expected, "{platform}");
    }
}

#[test]
fn an_on_block_that_cannot_run_is_refused_where_it_is_written() {
    let test = |steps: &str| format!("test \"a\"\n{steps}");
    for (src, line, says) in [
        (
            "test \"a\" on web, ios\n  on web, macos\n    tap \"b\"\n".into(),
            2,
            "this test does not run on macos",
        ),
        (test("  on mac\n    tap \"b\"\n"), 2, "expected a host"),
        (test("  on web, web\n    tap \"b\"\n"), 2, "named twice"),
        (test("  on web\n    on web\n      tap \"b\"\n"), 3, "do not nest"),
        (
            test("  perf\n    on web\n      tap \"b\"\n"),
            3,
            "around `perf`",
        ),
        // The order of the steps holds on the platform that runs them.
        (
            test("  tap \"b\"\n  on web\n    size 10x10\n"),
            4,
            "leads a test's steps",
        ),
        (
            test("  size 20x20\n  on web\n    size 10x10\n  tap \"b\"\n"),
            4,
            "launch line",
        ),
        (
            test("  on web\n    remember layout \"b\" as c\n  expect layout \"b\" width == layout c width\n"),
            4,
            "",
        ),
        (
            "size 20x20\non web\n  size 10x10\ntest \"a\"\n  tap \"b\"\n".into(),
            3,
            "launch line",
        ),
        (
            "on web\n  size 10x10\n  size 20x20\ntest \"a\"\n  tap \"b\"\n".into(),
            3,
            "launch line",
        ),
        (
            "on web\n  tap \"b\"\ntest \"a\"\n  tap \"b\"\n".into(),
            2,
            "launch lines only",
        ),
    ] {
        let (at, message) = refused(&src);
        assert_eq!(at, line, "{src}{message}");
        assert!(message.contains(says), "{src}{message}");
    }
}
