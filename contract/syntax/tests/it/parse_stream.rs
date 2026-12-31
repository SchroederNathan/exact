use contract_syntax::{parse, Step, StreamEvent};

#[test]
fn answer_fetch_parses_streamed_parts_and_error() {
    let source = r#"answer fetch "https://a.example.test/s" with 200 header "x-a" "1" parts [
  at 0 "one-",
  at 50 "two"
]
answer fetch "https://a.example.test/cut" with 200 parts [at 0 "head"] error at 25
test "stream":
  expect no requests
"#;
    let file = parse(source).unwrap();
    let Step::AnswerFetch {
        status,
        headers,
        body,
        parts,
        ..
    } = &file.launch[0]
    else {
        panic!("{:?}", file.launch);
    };
    assert_eq!(*status, 200);
    assert!(body.is_empty());
    assert!(headers.iter().any(|(k, v)| k == "x-a" && v == "1"));
    assert_eq!(
        parts.as_deref(),
        Some(
            &[
                (0, StreamEvent::Value("one-".into())),
                (50, StreamEvent::Value("two".into())),
            ][..]
        )
    );
    let Step::AnswerFetch { parts, .. } = &file.launch[1] else {
        panic!("{:?}", file.launch);
    };
    assert_eq!(
        parts.as_deref(),
        Some(
            &[
                (0, StreamEvent::Value("head".into())),
                (25, StreamEvent::Error),
            ][..]
        )
    );
    for bad in [
        "answer fetch \"https://a\" with 204 parts [at 0 \"x\"]",
        "answer fetch \"https://a\" with 200 parts [at 10 \"a\", at 5 \"b\"]",
        "answer fetch \"https://a\" with 200 parts [at 0 \"a\"] close at 10",
    ] {
        let source = format!("test \"t\":\n  {bad}\n");
        assert!(parse(&source).is_err(), "{bad}");
    }
}
