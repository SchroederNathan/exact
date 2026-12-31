//! The people, places, words and photos that a device answers with.
use super::*;

#[test]
fn contacts_answer_on_supported_hosts_without_a_permission() {
    let entry = include_str!("../../../../modules/packages/contacts/tests/invite/app.contract");
    let manifest = include_str!("../../../../modules/packages/contacts/tests/invite/app.json");
    let tests =
        include_bytes!("../../../../modules/packages/contacts/tests/invite/app.test.contract");
    let files = [
        ("app.json", manifest.as_bytes()),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    for op in [
        "exact check ios",
        "exact check android",
        "exact check web",
        "exact test",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    for host in ["macos", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let refusal = finding(&out, "[contract-module-target-unsupported]");
        assert!(refusal.is_some(), "{host}: {:?}", out.findings);
    }
    // `exact check` does not take tvOS.
    let app = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../modules/packages/contacts/tests/invite"
    );
    let errors = contract::preflight(std::path::Path::new(app), Some("tvos")).unwrap_err();
    assert!(
        errors.iter().any(|e| e.remedy.contains("selectContacts")),
        "{errors:?}"
    );
    let unknown = entry.replace(r#"["email"]"#, r#"["phone"]"#);
    let (out, _) = run(
        "exact check ios",
        &[files[0], ("app.contract", unknown.as_bytes())],
    );
    assert!(finding(&out, "[type-argument]").is_some());

    let with = |rest: &str| {
        let manifest = manifest.replace(r#"["@exact/contacts"]"#, rest);
        run(
            "exact check android",
            &[("app.json", manifest.as_bytes()), files[1]],
        )
        .0
    };
    let refuses = |out: &exact_op::Envelope| {
        let mut findings = out.findings.iter();
        findings.any(|f| format!("{f:?}").contains("needs no permission"))
    };
    let reads = r#""permissions": {"android.permission.READ_CONTACTS": "Invites friends."}"#;
    for asked in [
        r#""grants": ["contacts.pick"]"#,
        r#""grants": ["device.contacts"]"#,
        r#""apple": {"permissions": {"NSContactsUsageDescription": "Invites friends."}}"#,
        reads,
    ] {
        let out = with(&format!(r#"["@exact/contacts"], {asked}"#));
        assert!(refuses(&out), "{asked}: {:?}", out.findings);
    }
    // The app's own module can read the address book.
    let out = with(&format!(r#"["@exact/contacts", "local/book"], {reads}"#));
    assert!(!refuses(&out), "{:?}", out.findings);
}

#[test]
fn a_dictionary_check_follows_the_word_and_a_look_up_waits_for_a_press() {
    let entry = include_str!("../../../../modules/packages/dictionary/tests/reader/app.contract");
    let manifest = include_bytes!("../../../../modules/packages/dictionary/tests/reader/app.json");
    let tests =
        include_bytes!("../../../../modules/packages/dictionary/tests/reader/app.test.contract");
    let files = [
        ("app.json", &manifest[..]),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    for op in ["exact check ios", "exact check macos", "exact test"] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    let shown = entry.replace("= hasDefinition(", "= lookUp(");
    let (out, _) = run(
        "exact check ios",
        &[files[0], ("app.contract", shown.as_bytes())],
    );
    let refusal = finding(&out, "[contract-module-kind]").unwrap();
    assert!(refusal.message.contains("send m = lookUp"), "{refusal:?}");
    let sent = entry
        .replace(
            "resource known = hasDefinition(term=word) as",
            "mutation known as",
        )
        .replace(
            "    word = next\n",
            "    word = next\n    send known = hasDefinition(term=next)\n",
        );
    let (out, _) = run(
        "exact check ios",
        &[files[0], ("app.contract", sent.as_bytes())],
    );
    let refusal = finding(&out, "[contract-module-kind]").unwrap();
    assert!(
        refusal.message.contains("resource r = hasDefinition"),
        "{refusal:?}"
    );
}

#[test]
fn location_answers_on_supported_hosts() {
    let entry = include_bytes!("../../../../modules/packages/location/tests/nearby/app.contract");
    let manifest = include_bytes!("../../../../modules/packages/location/tests/nearby/app.json");
    let tests =
        include_bytes!("../../../../modules/packages/location/tests/nearby/app.test.contract");
    let files = [
        ("app.json", &manifest[..]),
        ("app.contract", &entry[..]),
        ("app.test.contract", &tests[..]),
    ];
    for op in [
        "exact check ios",
        "exact check android",
        "exact check web",
        "exact test",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    for host in ["macos", "linux"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let refusal = finding(&out, "[contract-module-target-unsupported]");
        assert!(refusal.is_some(), "{host}: {:?}", out.findings);
    }
    let silent = String::from_utf8_lossy(manifest).replace(
        "NSLocationWhenInUseUsageDescription",
        "NSCameraUsageDescription",
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.json", silent.as_bytes()), files[1]],
    );
    assert!(
        finding(&out, "[manifest-usage-description-missing]").is_some(),
        "{:?}",
        out.findings
    );
}

#[test]
fn a_photo_is_found_by_its_time_on_phones() {
    let entry = include_bytes!("../../../../modules/packages/photos/tests/find/app.contract");
    let manifest = include_bytes!("../../../../modules/packages/photos/tests/find/app.json");
    let tests = include_bytes!("../../../../modules/packages/photos/tests/find/app.test.contract");
    let files = [
        ("app.json", &manifest[..]),
        ("app.contract", &entry[..]),
        ("app.test.contract", &tests[..]),
    ];
    for op in ["exact check ios", "exact check android", "exact test"] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    for host in ["macos", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let refusal = finding(&out, "[contract-module-target-unsupported]");
        assert!(refusal.is_some(), "{host}: {:?}", out.findings);
    }
}

#[test]
fn age_range_checks_are_reads_and_only_a_press_can_request_sharing() {
    let entry = include_str!("../../../../modules/packages/age-range/tests/search/app.contract");
    let manifest = include_str!("../../../../modules/packages/age-range/tests/search/app.json");
    let tests =
        include_bytes!("../../../../modules/packages/age-range/tests/search/app.test.contract");
    let files = [
        ("app.json", manifest.as_bytes()),
        ("app.contract", entry.as_bytes()),
        ("app.test.contract", &tests[..]),
    ];
    for op in ["exact check ios", "exact test"] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    for host in ["macos", "android", "web", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert!(
            out.findings.iter().any(|f| {
                (f.id == "contract-module-target-unsupported"
                    || f.message.contains("[contract-module-target-unsupported]"))
                    && f.message.contains("@exact/age-range")
                    && f.message.contains("iOS")
            }),
            "{host}: {:?}",
            out.findings
        );
    }
    let missing = manifest.replace("\"device.age-range\"", "");
    let (out, _) = run(
        "exact check ios",
        &[("app.json", missing.as_bytes()), files[1]],
    );
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("device.age-range")),
        "{:?}",
        out.findings
    );
    let too_many = entry.replace("[13, 16, 18]", "[13, 16, 18, 21]");
    let (out, _) = run(
        "exact check ios",
        &[files[0], ("app.contract", too_many.as_bytes())],
    );
    assert!(finding(&out, "[contract-module-bound]").is_some());
    let read = entry.replace(
        "= isEligibleForAgeFeatures()",
        "= requestAgeRange(ageGates=[18])",
    );
    let (out, _) = run(
        "exact check ios",
        &[files[0], ("app.contract", read.as_bytes())],
    );
    assert!(
        finding(&out, "[contract-module-kind]").is_some(),
        "{:?}",
        out.findings
    );
}
