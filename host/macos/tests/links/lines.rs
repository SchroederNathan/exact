use super::parity_source;

#[test]
fn appkit_font_leading() {
    check_line_mutations(
        "checkFontLeading()",
        &[(
            "let loose = bits & 0x8000 != 0",
            "let loose = false",
            "leading at",
        )],
    );
}

#[test]
fn appkit_editors_raise_only_the_lines_with_taller_glyphs() {
    check_line_mutations(
        "checkEditorLines()",
        &[
            (
                "available: growsWithText",
                "available: growsWithText || minSize.height <= 0",
                "fixed editor raised at zero",
            ),
            (
                "resizeLinesToViewport()\n        enclosingScrollView",
                "enclosingScrollView",
                "growing mode kept fixed limit",
            ),
            (
                "fixed == nil && (grows || authored == nil)",
                "fixed == nil",
                "fixed editor overrode authored height",
            ),
            (
                "guard box != own else { continue }",
                "guard box != own, row.length == text.length else { continue }",
                "wrapped editor of",
            ),
            (
                "CTTypesetterSuggestLineBreak(typesetter, start, width) : text.length",
                "text.length : text.length",
                "wrapped editor of",
            ),
            (
                "box.above + box.below <= available",
                "true",
                "fixed editor raised at zero",
            ),
            (
                " - 2 * textContainerInset.height",
                "",
                "fixed editor ignored padding",
            ),
        ],
    );
}

fn check_line_mutations(check: &str, mutations: &[(&str, &str, &str)]) {
    let (source, flags) = parity_source(check);
    let run = |source: &str| {
        let tmp = tempfile::tempdir().unwrap();
        let (main, bin) = (tmp.path().join("main.swift"), tmp.path().join("main"));
        std::fs::write(&main, source).unwrap();
        let mut compile = std::process::Command::new("xcrun");
        compile.arg("swiftc").arg(&main).arg("-o").arg(&bin);
        assert!(compile.args(&flags).status().unwrap().success());
        let output = std::process::Command::new(&bin).output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), errors)
    };
    let (passed, errors) = run(&source);
    assert!(passed, "{errors}");
    for &(find, replace, expected) in mutations {
        assert_eq!(source.matches(find).count(), 1, "{find}");
        let (passed, errors) = run(&source.replace(find, replace));
        assert!(!passed && errors.contains(expected), "{find}: {errors}");
    }
}
