use crate::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

#[test]
fn sheet_detents_come_from_the_live_root_visit() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/hello/app.contract")
        .canonicalize()
        .unwrap();
    let mut compiler = contract::CompileSession::new();
    compiler.set_contract_overlay(
        &path,
        r#"routes nav:
  home "/"
  sheet "/modal" modal detents="medium" android.detents="50%,large"
  nested "/modal/nested" modal detents="fit-content" android.detents="50%,fit-content"

component App:
  action openModal:
    nav = push(nav, "/modal")
  action openNested:
    nav = push(nav, "/modal/nested")
  view:
    main width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          if e.name == "home":
            button press=openModal testId="open-modal":
              text "Modal"
          elif e.name == "sheet":
            button press=openNested testId="open-nested-modal":
              text "Nested"
          else:
            text "Nested sheet"
"#,
    );
    let contract::PortCompiled::Ordinary(plan, _) = compiler
        .compile_path_ported_for_target(&path, "android")
        .unwrap()
    else {
        panic!("expected a route plan");
    };
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    session.take_and_acknowledge_delta().unwrap();
    let page = session.snapshot().entries()[0].0.visit;
    assert_eq!(session.sheet_detents(page), None);
    let open = |session: &mut Session, button: &str, now| {
        let id = session
            .test_ids
            .iter()
            .find_map(|(&id, name)| (name == button).then_some(id))
            .unwrap();
        let revision = session.snapshot().header.revision;
        let generation = session.snapshot().item(id).unwrap().node.generation;
        assert!(session.press(revision, id, generation, now));
        session.take_and_acknowledge_delta().unwrap();
        session.back_top_visit().unwrap()
    };
    let first = open(&mut session, "open-modal", 10);
    assert_eq!(session.sheet_detents(first), Some("50%,large"));
    let nested = open(&mut session, "open-nested-modal", 20);
    assert_eq!(session.sheet_detents(first), Some("50%,large"));
    assert_eq!(session.sheet_detents(nested), Some("50%,fit-content"));
    assert!(!session.back_if_visit(first, 30));
    assert!(session.back_if_visit(nested, 40));
    session.take_and_acknowledge_delta().unwrap();
    assert_eq!(session.sheet_detents(nested), None);
    assert_eq!(session.sheet_detents(first), Some("50%,large"));
    assert!(session.back_if_visit(first, 50));
    session.take_and_acknowledge_delta().unwrap();
    assert_eq!(session.sheet_detents(first), None);
}
