use super::*;

fn cargo_artifact(name: &str, files: &[&str]) -> String {
    serde_json::json!({
        "reason": "compiler-artifact",
        "target": {"name": name},
        "filenames": files,
    })
    .to_string()
}

#[test]
fn the_archive_is_the_one_cargo_reports_for_the_session() {
    let messages = [
        cargo_artifact("exact_kernel", &["/t/libexact_kernel.rlib"]),
        "not a message".to_owned(),
        cargo_artifact("exact_apple_session", &["/t/libexact_apple_session.rlib"]),
        cargo_artifact("exact_apple_session", &["/t/libexact_apple_session.a"]),
    ]
    .join("\n");
    let archive = artifact_archive(&messages, "exact_apple_session").unwrap();
    assert_eq!(archive, Path::new("/t/libexact_apple_session.a"));
    assert_eq!(
        artifact_archive(
            &cargo_artifact("exact_kernel", &["/t/libexact_kernel.a"]),
            "exact_apple_session"
        ),
        None
    );
}

#[test]
fn cargo_archive_selection_keeps_message_order_and_the_first_static_library_per_row() {
    let messages = [
        cargo_artifact("exact_apple_session", &["one.rlib", "first.a", "unused.a"]),
        cargo_artifact("exact_apple_session", &["skip.d"]),
        cargo_artifact("exact_apple_session", &["last.a"]),
    ]
    .join("\n");
    assert_eq!(
        first_artifact_archive(&messages, "exact_apple_session").as_deref(),
        Some(Path::new("first.a"))
    );
    assert_eq!(
        artifact_archive(&messages, "exact_apple_session").as_deref(),
        Some(Path::new("last.a"))
    );
}
