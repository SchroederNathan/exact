//! On-device translation on Apple hosts (LLP 1172.008.000 §3.7).
use super::*;

pub const PACKAGE_ID: &str = "@exact/translation";
pub(super) const CALLS: &[(&str, &[&str])] = &[
    ("present", &["presentTranslation"]),
    ("status", &["translationStatus"]),
    ("prepare", &["prepareTranslation"]),
    ("translate", &["translate"]),
];

pub(super) fn panel_only(schema: &ModuleSchema) -> bool {
    schema.package_id == PACKAGE_ID && schema.slices.len() == 1 && schema.slice("present").is_some()
}

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("../module.contract"), PACKAGE_ID).expect("translation interface");
    let mut schema = interface.schema;
    schema.doc = "Show the system translation panel, check language pairs, prepare downloads and translate offline.".into();
    apple_only(
        &mut schema,
        ("Translation", Some("26.0")),
        "Use @exact/translation on iOS or macOS. On this host, show the original text.",
    );
    let apple = [Target::Ios, Target::Macos];
    let core = schema.slices.pop().unwrap();
    for op in &mut schema.operations {
        let &(slice, _) = CALLS
            .iter()
            .find(|(_, names)| names.contains(&op.name.as_str()))
            .unwrap();
        op.slice = slice.into();
        let source = format!("swift/{}.swift", codegen::pascal_slug(slice));
        let mut paths = vec!["swift/Module.swift".into(), source];
        if slice != "present" {
            paths.push("swift/Pair.swift".into());
        }
        schema.slices.push(SliceDecl {
            name: slice.into(),
            link_unit: format!("exact_pkg_translation_{slice}"),
            contributions: apple
                .into_iter()
                .map(|target| BundleContribution::AdapterSources {
                    target,
                    paths: paths.clone(),
                })
                .collect(),
            ..core.clone()
        });
    }
    schema
}
