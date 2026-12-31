use super::*;

#[test]
fn resource_usage_links_for_its_field_or_reload() {
    for (field, ty) in [
        ("liquidGlassAvailable", "bool"),
        ("prefersReducedResourceUsage", "bool"),
        ("prefersReducedMotion", "bool"),
        ("orientationAngle", "number"),
        ("orientationType", "string"),
        ("width", "number"),
    ] {
        let plan = contract::compile(&format!(
            "type Media = {{ {field}: {ty} }}\ncomponent App:\n  resource m = exactViewport() as shape Media\n  view:\n    text `${{m.{field}}}`\n"
        )).unwrap();
        let turn = field.starts_with("orientation");
        let glass = field == "liquidGlassAvailable";
        if turn || glass || field == "width" {
            let mut product = Selected::of(&BuildAction::Link);
            product
                .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, true))
                .unwrap();
            for (prefix, scene) in [
                ("exact_origin_view_", "OriginStartup"),
                ("exact_account_view_", "AccountOriginStartup"),
            ] {
                let mut sources = Vec::new();
                let mut links = String::new();
                product
                    .link_screen_requests(prefix, &mut String::new(), &mut links, &mut sources)
                    .unwrap();
                let account = prefix == "exact_account_view_";
                let mut archive = product.config.clone();
                archive.piece = if account { "account-origin" } else { "origin" }.into();
                let flags = crate::build::origin_product::target_flags(&archive);
                assert_eq!(
                    flags.contains(&"exact_account_display"),
                    account && (turn || glass)
                );
                assert_eq!(
                    links.contains("exact_account_display"),
                    account && (turn || glass)
                );
                assert_eq!(
                    links.contains(&format!("typealias GeometryScene = {scene}")),
                    turn
                );
                assert_eq!(
                    sources
                        .iter()
                        .any(|p| p.ends_with("ScreenOrientation.swift")),
                    turn
                );
                assert_eq!(
                    sources.iter().any(|p| p.ends_with("Availability.swift")),
                    glass
                );
            }
            let embedded = || {
                crate::build::native_session::Host::default()
                    .viewport()
                    .fold_env()
                    .native_hints()
            };
            match embedded().emit(&plan) {
                Ok(_) => assert!(!turn && !glass, "{field}"),
                Err(error) => assert!(
                    (turn || glass) && error.to_string().contains(field),
                    "{error}"
                ),
            }
            if !glass {
                let bindings = embedded().screen_orientation().emit(&plan).unwrap();
                assert_eq!(bindings.required_cfgs.contains(&"exact_screen_turn"), turn);
                assert_eq!(bindings.swift.contains("func readsOpeningDisplay"), turn);
                for file in ["ScreenOrientation.swift", "SceneGeometry.swift"] {
                    assert_eq!(
                        bindings.required_sources.iter().any(|p| p.ends_with(file)),
                        turn && file == "ScreenOrientation.swift"
                    );
                }
            }
        }
        for reloadable in [false, true] {
            let mut hooks = crate::build::swift_hooks::SwiftHooks {
                window_host: true,
                viewport: true,
                owner: crate::build::swift_hooks::owner_policy(&plan),
                ..Default::default()
            };
            assert_eq!(hooks.owner.insets.opening_display, glass || turn);
            hooks.owner.reloadable = reloadable;
            let mut links = String::new();
            hooks.emit(&mut links);
            assert_eq!(
                links.contains("func readsOpeningDisplay"),
                reloadable || glass || turn
            );
            assert_eq!(links.contains("insets.opening_display"), reloadable);
        }
        for resident in [false, true] {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, resident, false))
                .unwrap();
            let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_screen_turn")),
                resident || turn
            );
            assert_eq!(
                args.iter()
                    .any(|arg| arg.contains("exact_glass_availability")),
                resident || glass
            );
            assert_eq!(crate::selection::fold_env(&plan), field != "width");
            let mut sources = Vec::new();
            let mut registry = String::new();
            own.link_screen_requests(
                "exact_session_",
                &mut String::new(),
                &mut registry,
                &mut sources,
            )
            .unwrap();
            assert_eq!(
                registry.contains(
                    "func resampleScreen(_ view: SessionView) {\n  view.scheduleViewportUpdate()"
                ),
                resident || turn
            );
            assert_eq!(
                sources
                    .iter()
                    .any(|p| p.ends_with("glass/Availability.swift")),
                resident || glass
            );
            for file in ["SceneGeometry.swift", "ScreenOrientation.swift"] {
                assert_eq!(sources.iter().any(|p| p.ends_with(file)), resident || turn);
            }
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_resource_usage")),
                resident || field == "prefersReducedResourceUsage"
            );
        }
    }
}
