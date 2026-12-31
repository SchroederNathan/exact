//! Duo Lab's data comes from its `app.rs`, which runs on the phone.
use super::*;

#[test]
fn duo_lab_keeps_its_sources_and_viewports_live() {
    let dir = root().join("apps/duo-lab");
    let source = dir.join("app.contract");
    let (plan, map) = origin::compile(&source, origin::Target::Standalone(&dir, false), |errors| {
        contract::format_compile_errors(&errors).into()
    })
    .unwrap();
    // Native code can read the device without Exact, so no answer is fixed on the build machine.
    assert!(exact_core_plan::app_sources(&plan).contains(&"items".to_owned()));
    assert!(plan
        .resources
        .iter()
        .any(|r| plan.str(r.source) == "exactViewport"));
    for source in ["exactGeometry", "exactNativeChain"] {
        let reading = plan
            .resources
            .iter()
            .find(|r| plan.str(r.source) == source)
            .unwrap();
        assert_eq!(reading.initial.len, 0, "{source}");
        assert_eq!(reading.initial_args.len, 0, "{source}");
    }
    assert!(app_bytecode::resolve(&dir, &plan, &map, false, false)
        .unwrap()
        .is_none());
}

#[test]
fn ios_refuses_a_source_that_two_files_answer() {
    let dir = root().join("apps/duo-lab");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&dir.join("app.contract"), "ios").unwrap()
    else {
        panic!("expected ordinary Duo Lab plan");
    };
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("duo-lab");
    resident::copy(&dir, &app).unwrap();
    let app = app.as_path();
    fs::write(
        app.join("app.ts"),
        "export function items() { return []; }\n",
    )
    .unwrap();
    let manifest = contract::Manifest::read(app).unwrap();
    let err = app_code::check_ios(app, &plan, &manifest, false, false).unwrap_err();
    assert!(err.contains("items"), "{err}");
}

#[test]
fn duo_lab_validates_arrangement_menus_when_the_guard_can_select_them() {
    let dir = root().join("apps/duo-lab");
    let contract::PortCompiled::Ordinary(live, _) =
        contract::compile_path_ported_for_target(&dir.join("app.contract"), "ios").unwrap()
    else {
        panic!("expected ordinary Duo Lab plan");
    };
    crate::admit::admit_ios_plan(&live, &dir, false).unwrap();
    let mut broken = live.clone();
    let groups = live
        .nodes
        .iter()
        .filter(|n| {
            n.bindings.iter().any(|i| {
                let b = live.binding(i);
                b.kind == exact_plan::BindingKind::Style
                    && b.id == exact_schema::StyleId::PositionArea as u16
            })
        })
        .map(|n| {
            n.bindings
                .iter()
                .find(|&i| {
                    let b = live.binding(i);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_schema::PropId::Id as u16
                })
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(groups.len(), 4);
    broken.bindings.to_mut()[groups[0].0 as usize].expr = live.binding(groups[1]).expr;
    let errors = crate::admit::admit_ios_plan(&broken, &dir, false).unwrap_err();
    for expected in ["position-area", "menuitemradio", "popover"] {
        assert!(
            errors.iter().any(|e| e.message.contains(expected)),
            "{expected}"
        );
    }
    // The same malformed target in a provably inactive arm is harmless.
    let group = live
        .nodes
        .iter()
        .find(|n| n.bindings.iter().any(|i| i == groups[0]))
        .unwrap();
    let region = live.region(live.arm(group.arm.unwrap()).region);
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(broken);
    let ty = builder.primitive(exact_plan::TypeKind::Bool);
    let body = builder.constant(&exact_plan::Value::Bool(false));
    let guard = builder.derive("#app-data-guard-false", ty, body);
    let mut asm = exact_plan::asm::Asm::new();
    asm.load_derive(guard);
    let code = builder.code(asm);
    let mut inactive = builder.finish().unwrap();
    for row in &mut inactive.regions {
        if live.code(row.subject) == live.code(region.subject) {
            row.subject = code;
        }
    }
    inactive.validate().unwrap();
    crate::admit::admit_ios_plan(&inactive, &dir, false).unwrap();
}
