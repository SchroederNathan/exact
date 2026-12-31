use super::*;
use sha2::{Digest, Sha256};

pub fn offline_signing() -> [String; 2] {
    let config = br#"{"domain":"example.app","channel":"stable","origin":"https://example.org","target":"ios-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
    let manifest = br#"{"target":"ios-arm64","runtime_abi":1,"plan_format":7,"grants":[],"linked_capabilities":[],"schema":{"min_read":1,"max_read":1,"writes":1},"assets":{}}"#;
    let dir = Scratch::new(&[("config.json", config), ("next/manifest.json", manifest)]);
    let invoke = |line: &str| {
        let args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        let out = exact_cli::run(&args, &dir.0);
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        let verb = out.verb.clone().unwrap();
        let op = exact_cli::operation(&verb).unwrap();
        for (schema, value) in [
            (exact_cli::schema::input(op), out.receipt.input.clone()),
            (
                exact_cli::schema::output(op),
                serde_json::to_value(&out).unwrap(),
            ),
        ] {
            let errors = validate(&schema, &value);
            assert!(errors.is_empty(), "{errors:?}");
        }
        verb
    };
    let keys = invoke("keys config.json --out private");
    let root = dir.0.join("private/root.pk8");
    std::fs::remove_file(root).unwrap();
    let digest = format!("{:x}", Sha256::digest(manifest));
    let command = format!("sign next/manifest.json --keys private/release --bootstrap private/delivery.json --sha256 {digest} --sequence 1 --commit release-1");
    let sign = invoke(&command);
    let update = dir.0.join("next/update.json");
    let bytes = std::fs::read(&update).unwrap();
    let signed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(signed["manifest"], std::str::from_utf8(manifest).unwrap());
    std::fs::remove_file(update).unwrap();
    let replay = exact_cli::run(
        &command
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>(),
        &dir.0,
    );
    assert_eq!(replay.findings[0].id, "sign.refused");
    assert!(!dir.0.join("next/update.json").exists());
    invoke("keys config.json --out static --signed-head");
    assert!(!dir.0.join("static/release/timestamp.pk8").exists());
    invoke(&command.replace("private/", "static/"));
    let bytes = std::fs::read(dir.0.join("next/update.json")).unwrap();
    let update: exact_delivery::host::SignedUpdateMetadata =
        serde_json::from_slice(&bytes).unwrap();
    assert!(update.timestamp.is_none());
    let (_, head) = exact_trust::parse_targets(update.targets.as_bytes()).unwrap();
    assert_eq!(
        head.expires_at - head.issued_at,
        exact_trust::DEFAULT_SIGNED_HEAD_MAX_AGE
    );
    let mut host = exact_delivery::host::HostSession::launch_bootstrap_assets_json(
        &std::fs::read(dir.0.join("static/delivery.json")).unwrap(),
        dir.0.join("store"),
        dir.0.clone(),
        b"{}",
        exact_delivery::PriorTermination::Unknown,
    )
    .unwrap();
    assert_eq!(
        host.stage_metadata_json(&bytes, head.issued_at + 2 * 86_400)
            .unwrap()
            .0
            .sequence,
        1
    );
    assert!(host.stage_metadata_json(&bytes, head.expires_at).is_err());
    [keys, sign]
}
