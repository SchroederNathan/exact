//! Declared Age Range on iOS (LLP 1172.008.000).
use super::*;

pub const PACKAGE_ID: &str = "@exact/age-range";
pub(super) const CALLS: &[(&str, &[&str])] = &[
    ("eligibility", &["isEligibleForAgeFeatures"]),
    ("requirements", &["requiredRegulatoryFeatures"]),
    ("request", &["requestAgeRange"]),
];

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("../module.contract"), PACKAGE_ID).expect("age range interface");
    let mut schema = interface.schema;
    schema.doc = "Check age requirements and ask a person to share their age range.".into();
    native_targets(
        &mut schema,
        |target| (target == Target::Ios).then_some(("DeclaredAgeRange", None)),
        "Use @exact/age-range in a standalone iOS app. On this host, omit the age checks and request.",
    );
    for row in &mut schema.providers[0].targets {
        row.receipt_class = ReceiptClass::Attended;
    }
    let core = schema.slices.pop().unwrap();
    for &(slice, calls) in CALLS {
        let op = schema
            .operations
            .iter_mut()
            .find(|op| calls.contains(&op.name.as_str()))
            .unwrap();
        op.slice = slice.into();
        schema.slices.push(SliceDecl {
            name: slice.into(),
            link_unit: format!("exact_pkg_age_range_{slice}"),
            contributions: vec![BundleContribution::AdapterSources {
                target: Target::Ios,
                paths: vec![
                    "swift/Module.swift".into(),
                    format!("swift/{}.swift", codegen::pascal_slug(slice)),
                ],
            }],
            ..core.clone()
        });
    }
    schema
}
