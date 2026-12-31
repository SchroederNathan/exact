use super::*;

#[test]
fn seeded_intersection_follows_the_uikit_plan() {
    let source = r#"component App:
  state last = -1
  action seen(i: number, e: IntersectionObserverEntry):
    if e.isIntersecting:
      last = i
  action sized(width: number, height: number):
    last = width
  action clipped(truncated: bool):
    last = truncated ? 1 : 0
  view:
    scroll height=200:
      for i in range(40) key=i:
        text `Row ${i}` height=44 intersect=seen(i)
"#;
    let dir = tempfile::tempdir().unwrap();
    for (binding, listens) in [
        (" intersect=seen(i)", true),
        (" resize=sized", true),
        (" truncationchange=clipped", true),
        ("", false),
    ] {
        let plan = contract::compile(&source.replace(" intersect=seen(i)", binding)).unwrap();
        let [selected, collection] = [false, true].map(|origin| {
            crate::admit::admit_ios_plan(&plan, dir.path(), origin).unwrap();
            let mut selected = Selected::of(&BuildAction::Link);
            selected
                .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, origin))
                .unwrap();
            assert_eq!(selected.config.geometry_observers, listens);
            selected
        });
        // An app with a collection keeps the archive of its collection.
        assert_eq!([selected.is_core(), collection.is_core()], [listens, false]);
        // Scrolling moves an element without a change of its size.
        assert_eq!(
            crate::selection::reports(&plan),
            binding.contains("intersect")
        );
        let inputs = CapturedInputs::for_plan(&plan, false, true, false, false).unwrap();
        assert_eq!(inputs.shown, listens);
        let mut swift = String::new();
        selected.link_intersections(&mut swift, false);
        assert_eq!(swift.contains("final class GeometryObservers"), listens);
        assert_eq!(swift.contains("EXACT_GEOMETRY_INTERSECT"), listens);
        let mut header = String::new();
        inputs.emit(
            &mut header,
            &mut swift,
            LinkSelection {
                worker: true,
                native: selected.native_inputs(true, true),
                ..Default::default()
            },
        );
        assert_eq!(header.contains("bool exact_worker_native("), listens);
        assert_eq!(
            swift.contains("let exact_session_native = exact_worker_native"),
            listens
        );
        let archive =
            selected.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter()
                .any(|arg| arg.contains("exact_geometry_observers")),
            listens
        );
        let mut shared = Selected::of(&BuildAction::LinkOwn(Own::DynamicCore));
        assert_eq!(
            shared
                .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
                .is_err(),
            listens
        );
    }
}

#[test]
fn shared_canvas_and_game_hosts_refuse_intersect_at_check_and_build() {
    for canvas in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let element = if canvas {
            fs::create_dir(root.join("data")).unwrap();
            fs::write(root.join("data/Cargo.toml"), "").unwrap();
            "canvas"
        } else {
            fs::write(root.join("app.json"), r#"{"app":{"id":"dev.exact.rows","name":"Rows"},"worlds":{"world":"exact-game-vector-swarm"}}"#).unwrap();
            "column"
        };
        let plan = contract::compile(&format!(
            "component App:\n  state inside = false\n  action see(e: IntersectionObserverEntry):\n    inside = e.isIntersecting\n  view:\n    {element} intersect=see\n"
        )).unwrap();
        let errors = crate::admit::admit_ios_plan(&plan, root, false).unwrap_err();
        let message = errors
            .iter()
            .find(|e| e.key.as_deref() == Some("handlers.event.intersect"))
            .unwrap();
        assert!(message.message.contains("standalone UIKit"));
        let manifest = if canvas {
            serde_json::Value::Null
        } else {
            serde_json::json!({"worlds": {"world": "exact-game-vector-swarm"}})
        };
        let mut selected = Selected::of(&BuildAction::Link);
        selected.set_worlds(!canvas);
        let failure = selected
            .configure_plan_providers(&plan, &manifest, (canvas, false, false))
            .unwrap_err();
        assert!(failure.to_string().contains(&message.message), "{failure}");
    }
}

#[test]
fn intersection_hooks_connect_to_the_displayed_revision_and_clip() {
    let take = include_str!("../../../swift/ApplierTake.swift");
    let host = include_str!("../../../swift/Applier.swift");
    let reports = include_str!("../../../swift/Reports.swift");
    let link = include_str!("swift_link.rs");
    let product = include_str!("swift_link/product.rs");
    let broken: Vec<_> = [
        (take, "pendingIntersections(self, revision)"),
        (take, "intersections.apply(self, accepted)"),
        (take, "intersections.apply(self, false)"),
        (host, "moveIntersections(self, nil)"),
        (host, "closeIntersections(self)"),
        (reports, "moveIntersections(self, id)"),
        (link, "-DEXACT_GEOMETRY_OBSERVERS"),
        (product, r#"=> ["GeometryObservers"]"#),
    ]
    .into_iter()
    .filter_map(|(source, call)| (source.matches(call).count() != 1).then_some(call))
    .collect();
    assert!(
        broken.is_empty(),
        "missing or repeated UIKit hooks {broken:?}"
    );
}
