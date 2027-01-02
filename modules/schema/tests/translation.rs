use exact_module_schema::{digest::sha256_hex, local, Target};
use exact_plan::{builder::PlanBuilder, SourcesId};
use std::path::Path;

#[test]
fn translation_links_only_the_selected_calls_and_gates_preparation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let id = "local/@exact/translation";
    assert_eq!(local::provider_interface(id), "@exact/translation");
    let declaration =
        std::fs::read(root.join("modules/registry/declarations/translation.json")).unwrap();
    let digest = sha256_hex(&declaration);
    for target in [Target::Macos, Target::Ios] {
        for (name, slice) in [
            ("translationStatus", "status"),
            ("translate", "translate"),
            ("prepareTranslation", "prepare"),
            ("presentTranslation", "present"),
        ] {
            let app = tempfile::tempdir().unwrap();
            let build = |request: &str, toolchain: &Path, mixed: bool| {
                let mut builder = PlanBuilder::new(0, 0);
                builder.module(
                    SourcesId(0),
                    ("translation", id),
                    name,
                    true,
                    false,
                    request,
                    "",
                    "",
                );
                if mixed {
                    builder.module(
                        SourcesId(1),
                        ("translation", id),
                        "translate",
                        true,
                        false,
                        &format!("schema:translate:{digest}"),
                        "",
                        "",
                    );
                }
                local::apple_provider(
                    app.path(),
                    target,
                    builder.plan(),
                    id,
                    toolchain,
                    (
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                        || unreachable!(),
                    ),
                )
            };
            let load = |request: &str, path: &Path| build(request, path, false);
            let request = format!("schema:{slice}:{digest}");
            let expected = match (slice, target) {
                ("present", Target::Ios) => "17.4",
                ("present", Target::Macos) => "14.4",
                _ => "26.0",
            };
            if slice == "present" {
                let mixed = build(&request, &root, true).unwrap();
                assert_eq!(mixed.schema.operations.len(), 2);
                assert_eq!(
                    mixed
                        .schema
                        .default_provider(target)
                        .unwrap()
                        .targets
                        .iter()
                        .find(|t| t.target == target)
                        .unwrap()
                        .min_os
                        .as_deref(),
                    Some("26.0")
                );
                let manifest = app.path().join("app.json");
                let set_minimum = |os| {
                    let json = serde_json::json!({"host": {(target.as_str()): {"minimumOS": os}}});
                    std::fs::write(&manifest, json.to_string()).unwrap();
                };
                let refuse = || {
                    let failure = load(&request, &root).err().expect("minimum OS refusal");
                    assert!(failure.message.contains(expected));
                    assert!(failure
                        .message
                        .contains(&format!("host.{}.minimumOS", target.as_str())));
                };
                refuse();
                set_minimum(if target == Target::Ios {
                    "17.3"
                } else {
                    "14.3"
                });
                refuse();
                set_minimum(expected);
            }
            let missing = load(&request, &root.join("missing")).err().unwrap();
            assert!(
                missing.message.contains("@exact/translation")
                    && missing.message.contains(".swift")
            );
            let pkg = load(&request, &root).unwrap();
            for path in &pkg.sources {
                let name = path
                    .strip_prefix(root.join("modules/packages/translation"))
                    .unwrap();
                assert_eq!(
                    pkg.implementations[&format!("@exact/translation/{}", name.display())],
                    sha256_hex(&std::fs::read(path).unwrap())
                );
            }
            let [op] = pkg.schema.operations.as_slice() else {
                panic!("expected one call")
            };
            assert_eq!(op.name, name);
            assert_eq!(
                op.requires_user_activation,
                matches!(slice, "prepare" | "present")
            );
            assert_eq!(
                op.requires_foreground,
                matches!(slice, "prepare" | "present")
            );
            let support = pkg
                .schema
                .default_provider(target)
                .unwrap()
                .targets
                .iter()
                .find(|t| t.target == target)
                .unwrap();
            assert_eq!(support.min_os.as_deref(), Some(expected));
            assert_eq!(
                pkg.sources.iter().any(|p| p.ends_with("Pair.swift")),
                slice != "present"
            );
            assert_eq!(
                pkg.sources.iter().any(|p| p.ends_with("Present.swift")),
                slice == "present"
            );
            assert_eq!(
                pkg.sources.iter().any(|p| p.ends_with("Prepare.swift")),
                slice == "prepare"
            );
            assert!(load(&format!("schema:{slice}:stale"), &root).is_err());
            assert!(load(&format!("schema:other:{digest}"), &root).is_err());
        }
    }
}
