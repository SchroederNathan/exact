use super::*;

/// The plain program runs one window, and an overlay stays alone.
#[test]
fn an_app_opens_more_windows_in_the_standard_program() {
    let app = |action: &str, link: &str| {
        plan(&format!(
            r#"routes nav:
  home "/" Home
component App:
  view:
    column:
      outlet
component Home:
  action more:
    {action}
  view:
    column:
      button "More" press=more
      link href="/"{link}:
        text "Home"
"#
        ))
    };
    let stays = "nav = go(nav, path(\"home\"))";
    let mut overlay = App::default();
    overlay.window.kind = WindowKind::Overlay;
    let framed = App::default();
    assert_eq!(admit(&app(stays, ""), &framed).unwrap(), Runner::Plain);
    assert_eq!(admit(&app(stays, ""), &overlay).unwrap(), Runner::Standard);
    for opens in [
        app("openWindow(path(\"home\"))", ""),
        app("openWindow(path(\"home\"), reuse=false)", ""),
        app(stays, " target=\"_blank\""),
        app(stays, " window=\"new\""),
        app(stays, " window=\"reuse\""),
    ] {
        assert_eq!(admit(&opens, &framed).unwrap(), Runner::Standard);
        let refused = admit(&opens, &overlay).unwrap_err();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].message.contains("An overlay covers the screen"));
    }
}

/// The plain program keeps no records of its windows.
#[test]
fn seeded_a_restored_state_needs_the_standard_program_and_an_app_id() {
    let app = |id: &str| App {
        id: id.into(),
        ..Default::default()
    };
    let count = |mark| {
        plan(&format!(
            "component App:\n  state count = 0{mark}\n  action add:\n    count = count + 1\n  view:\n    button \"Add\" press=add\n"
        ))
    };
    let (restored, plain) = (count(" restore"), count(""));
    let named = app("org.example.count");
    assert_eq!(admit(&plain, &named).unwrap(), Runner::Plain);
    assert_eq!(admit(&restored, &named).unwrap(), Runner::Standard);
    assert!(
        exact_windows_api::keeps_state(&named, &restored)
            && !exact_windows_api::keeps_state(&named, &plain)
    );
    let unnamed = app("local.exact.app");
    assert!(unnamed.check_id(&plain).is_ok());
    assert!(unnamed.check_id(&restored).unwrap_err().contains("app.id"));
}
