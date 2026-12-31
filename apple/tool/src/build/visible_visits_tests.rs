//! Which iOS products link the reader of `exact.navigation`, and which refuse it.
use super::*;

#[test]
fn visible_visits_link_only_for_a_routed_reader() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/" Home
component App:
  resource shown = exactSurface("exact.navigation") as shape Visible
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
"#;
    for (source, linked) in [
        (source.to_owned(), true),
        (source.replace("exact.navigation", "meter"), false),
        (
            include_str!("../../../../apps/hello/app.contract").to_owned(),
            false,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        let session = SessionArchive::for_plan(&plan, false, None).unwrap_or_default();
        let (_, _, flags) = session.recipe("out", "aarch64-apple-ios", "rust-native", "session");
        assert_eq!(
            flags.iter().any(|arg| arg.contains("exact_visible_visits")),
            linked
        );
        if linked {
            assert!(exact_core_link::emit_android(&plan)
                .unwrap_err()
                .contains("exact.navigation"));
            for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
                let code = emit(&plan, false, false, true, false).unwrap();
                assert!(code.contains(".with_host_facts()"));
            }
            let (name, _) = exact_apple_stamp::classify::unlinked_visible_visits(&plan).unwrap();
            assert_eq!(name, "exact.navigation");
        }
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "inputs"), true);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_visible_visits")),
            linked
        );
        // A collection, a Canvas drawer and a GPU world have no reader, in the check and the build.
        let dir = tempfile::tempdir().unwrap();
        let app = r#"{"app":{"id":"dev.exact.panes","name":"Panes"}}"#;
        std::fs::write(dir.path().join("app.json"), app).unwrap();
        for origin in [false, true] {
            let refusals = crate::admit::check_ios_plan(&plan, dir.path(), origin, true).err();
            let named = refusals
                .unwrap_or_default()
                .iter()
                .any(|r| r.message.contains("exact.navigation"));
            assert_eq!(named, linked && origin);
        }
        for host in [(true, false, false), (false, false, true)] {
            let mut own = Selected::of(&BuildAction::Link);
            let built = own.configure_plan_providers(&plan, &serde_json::json!({}), host);
            assert_eq!(built.is_err(), linked, "{host:?}");
        }
    }
    let dialog = source.replace(
        "      outlet\n",
        "      outlet\n      button \"Ask\" commandfor=\"ask\" command=\"show-modal\"\n      dialog id=\"ask\" aria-label=\"Ask\":\n        text \"Sure?\"\n",
    );
    for (source, takes) in [
        (dialog.clone(), true),
        (dialog.replace("exact.navigation", "meter"), false),
    ] {
        let plan = contract::compile(&source).unwrap();
        let entries =
            super::super::captured_inputs::DialogEntries::for_plan(&plan, false, false, false);
        let mut swift = String::new();
        let (mut create, mut header) = Default::default();
        if let Some(entries) = entries {
            entries.emit(&mut create, &mut header, &mut swift, false);
        }
        assert_eq!(swift.contains("set_presented_dialogs"), takes);
        assert_eq!(swift.contains("host?.take()"), takes);
    }
}

#[test]
fn a_scrolling_outlet_reports_offsets_for_a_pane_reader() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource shown = exactSurface("exact.navigation") as shape Visible
  view:
    scroll navigationKey=`${top(nav).id}` height=100 overflow-y="auto":
      view height=160 flex-shrink=0
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width=240 height=60 flex-shrink=0:
          text "Page"
"#;
    for (name, reports) in [("exact.navigation", true), ("meter", false)] {
        let plan = contract::compile(&source.replace("exact.navigation", name)).unwrap();
        assert_eq!(crate::selection::reports(&plan), reports);
    }
}
