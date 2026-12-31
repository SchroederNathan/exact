//! `line-height="-exact-gap(4px)"`: where it can stand and what a target without it says.
use contract::{compile, compile_path_ported_for_target};

fn app(style: &str) -> String {
    format!(
        "style Open:\n  line-height=\"-exact-gap(4px)\"\ncomponent App:\n  state room = 4\n  state open = true\n  action more:\n    room = room + 1\n    open = !open\n  view:\n    column {style}:\n      text \"山\\n川\\n海\" font=\"-exact-body\"\n      button \"More\" press=more\n"
    )
}

const GAPS: [&str; 6] = [
    r#"line-height="calc(1lh + 4px)""#,
    r#"line-height="-exact-gap(4px)""#,
    r#"line-height="-Exact-Gap( 2.5px )""#,
    r#"line-height=`-exact-gap(${room}px)`"#,
    r#"line-height=(open ? "-exact-gap(4px)" : 1.5)"#,
    "class=Open",
];

#[test]
fn supported_hosts_open_the_lines_and_the_others_say_what_to_write() {
    let files = crate::diagnostics::App::new();
    for (index, style) in GAPS.into_iter().enumerate() {
        let source = app(style);
        let path = files.write(&format!("app{index}.contract"), &source);
        for target in ["ios", "macos", "android", "windows"] {
            let compiled = compile_path_ported_for_target(&path, target);
            let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
                panic!("{style} for {target}: {:?}", compiled.err());
            };
            let (links, host) = contract::target_links(target, &plan);
            let missing = links.admit_on(host, &plan, |_, _| {}).unwrap().missing;
            assert!(missing.is_empty(), "{style} for {target}: {missing:?}");
        }
        for target in ["web", "linux"] {
            let errors = compile_path_ported_for_target(&path, target).err();
            let errors = errors.unwrap_or_else(|| panic!("{style} for {target}"));
            assert_eq!(errors.len(), 1, "{style} for {target}: {errors:?}");
            let said = &errors[0];
            assert!(said.message.contains("`line-height=1.5`"), "{said}");
            assert!(said.span.line > 0, "{style}");
        }
        // A terminal has no line height at all.
        let error = contract::compile_terminal(&source).unwrap_err();
        assert_eq!(error.id, "terminal-refused", "{error}");
    }
}

#[test]
fn a_gap_is_a_length_in_pixels_that_is_not_negative() {
    for value in [
        "-exact-gap(-4px)",
        "-exact-gap(1em)",
        "-exact-gap(4)",
        "-exact-gap()",
    ] {
        assert!(
            compile(&app(&format!("line-height=\"{value}\""))).is_err(),
            "{value}"
        );
    }
    assert!(compile(&app(r#"width="-exact-gap(4px)""#)).is_err());
}

/// A target that refuses the value looks for it in the plan's words, not behind a token's name.
#[test]
fn a_token_cannot_hold_a_gap() {
    let themed = |token: &str| {
        format!(
            "theme:\n  room=\"{token}\"\ncomponent App:\n  view:\n    text \"One\" line-height=\"room\"\n"
        )
    };
    compile(&themed("24px")).unwrap();
    assert!(compile(&themed("-exact-gap(4px)")).is_err());
}

#[test]
fn font_leading_is_an_apple_line_height() {
    let files = crate::diagnostics::App::new();
    for (index, height) in [
        r#""-exact-tight""#,
        r#""-Exact-Loose""#,
        r#"(open ? "-exact-tight" : "normal")"#,
    ]
    .into_iter()
    .enumerate()
    {
        let source = format!("component App:\n  state open = true\n  view:\n    text \"A short note\" font=\"-exact-footnote\" line-height={height} user-select=\"text\"\n");
        let path = files.write(&format!("leading{index}.contract"), &source);
        for target in ["ios", "macos"] {
            let result = compile_path_ported_for_target(&path, target);
            let Ok(contract::PortCompiled::Ordinary(plan, _)) = result else {
                panic!("{height} for {target}: {:?}", result.err());
            };
            let (links, host) = contract::target_links(target, &plan);
            assert!(links
                .admit_on(host, &plan, |_, _| {})
                .unwrap()
                .missing
                .is_empty());
        }
        for target in ["web", "android", "windows", "linux"] {
            let errors = compile_path_ported_for_target(&path, target).err().unwrap();
            assert!(
                errors.iter().any(|e| e.span.line == 4
                    && e.message.contains("-exact-tight")
                    && e.message.contains("line-height=1.5")),
                "{target}: {errors:?}"
            );
        }
        let error = contract::compile_terminal(&source).unwrap_err();
        assert!(error.to_string().contains("-exact-tight"), "{error}");
    }
    assert!(compile(&app(r#"width="-exact-tight""#)).is_err());
}
