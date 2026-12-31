//! The menus of a button, of the notification area and of the window.
use super::*;

/// A placed button opens its menu from the notification area.
#[test]
fn seeded_a_status_item_is_accepted_with_its_menu_alone() {
    const PAGE: &str = r#"component App:
  action hide:
    hideWindow()
  view:
    column -exact-menu-remove="status-quit":
      button -exact-menu="status" aria-label="Tools" title="Tools" popovertarget="tools" press=hide:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=hide popovertarget="tools" popovertargetaction="hide":
          text "Hide"
        hr
"#;
    let app = App::default();
    let accepted = plan(PAGE);
    assert_eq!(admit(&accepted, &app).unwrap(), Runner::Standard);
    // A second start has to find the hidden window.
    assert!(keeps(&app, &accepted));
    for (from, to, reason) in [
        ("\"status\" aria", "\"file\" aria", "only for a button with"),
        ("-exact-menu=\"status\" ", "", "only for a button with"),
        (
            "popovertarget=\"tools\" press",
            "press",
            "give a panel an `id`",
        ),
        ("role=\"menu\"", "role=\"dialog\"", "give a panel an `id`"),
        (
            "popovertarget=\"tools\" popovertargetaction=\"hide\"",
            "popovertarget=\"tools\"",
            "Keep the menu of a status icon flat",
        ),
    ] {
        assert!(PAGE.contains(from), "{from}");
        let message = refused(&plan(&PAGE.replace(from, to)));
        assert!(message.contains(reason), "{to}: {message}");
    }
}

/// A button in the page opens a menu of buttons and lines at the button or at a named box.
#[test]
fn seeded_a_button_in_the_page_opens_a_menu_of_the_system() {
    const PAGE: &str = r#"component App:
  state result = "ready"
  state low = true
  action save:
    result = "saved"
  view:
    column gap=12:
      row anchor-name="--field" gap=8:
        text "Report.pdf"
        button "Actions" popovertarget="actions"
      column id="actions" popover="auto" role="menu" position-anchor="--field" position-area="block-end span-inline-end":
        button "Save" press=save popovertarget="actions" popovertargetaction="hide"
        hr
        button "Pin" role="menuitemcheckbox" press=save aria-checked=low disabled=low
      text result
"#;
    assert_eq!(
        admit(&plan(PAGE), &App::default()).unwrap(),
        Runner::Standard
    );
    let panel = PAGE.replace("role=\"menu\"", "role=\"dialog\" aria-label=\"Actions\"");
    for mode in ["auto", "manual"] {
        let panel = plan(&panel.replace("auto", mode));
        assert_eq!(admit(&panel, &App::default()).unwrap(), Runner::Standard);
    }
    let row = "button \"Save\" press=save";
    for (from, to, reason) in [
        (
            "popover=\"auto\"",
            "popover=\"manual\"",
            "give a panel an `id`",
        ),
        (
            "hr",
            "input aria-label=\"Name\"",
            "only buttons and `hr` lines",
        ),
        ("hr", "text \"Recent\"", "only buttons and `hr` lines"),
        (
            "hr",
            "link \"Help\" href=\"https://example.test\"",
            "only buttons and `hr` lines",
        ),
        (
            row,
            "button \"Save\" press=save:\n          image \"symbol:star\"\n        button \"More\"",
            "only buttons and `hr` lines",
        ),
        (
            "popovertargetaction=\"hide\"",
            "popovertargetaction=\"show\"",
            "give a panel an `id`",
        ),
        (
            "\"block-end span-inline-end\"",
            "(low ? \"top\" : \"bottom\")",
            "a literal `position-area`",
        ),
        (
            "button \"Actions\"",
            "button \"Actions\" -exact-menu=\"status\"",
            "Remove `position-anchor`",
        ),
        (
            "text result",
            "button \"Icon\" -exact-menu=\"status\" popovertarget=\"actions\"",
            "of its own",
        ),
    ] {
        assert!(PAGE.contains(from), "{from}");
        let message = refused(&plan(&PAGE.replacen(from, to, 1)));
        assert!(message.contains(reason), "{to}: {message}");
    }
}

/// A menu inside another menu needs an opener in that menu.
#[test]
fn seeded_a_menu_inside_a_menu_needs_a_row_that_opens_it() {
    let page = |icon: &str, inner: &str| {
        plan(&format!(
            r#"component App:
  view:
    column:
      button "Actions" popovertarget="outer"{icon}
      button "More" popovertarget="inner"
      column id="outer" popover="auto" role="menu":
        button "Save"
{inner}"#
        ))
    };
    let menu = "column id=\"inner\" popover=\"auto\" role=\"menu\":\n";
    let beside = format!("      {menu}        button \"Rename\"\n");
    let inside = format!("        {menu}          button \"Rename\"\n");
    for icon in ["", " -exact-menu=\"status\""] {
        let result = admit(&page(icon, &beside), &App::default());
        assert_eq!(result.unwrap(), Runner::Standard);
        let message = refused(&page(icon, &inside));
        assert!(
            message.contains("a menu inside a menu"),
            "{icon}: {message}"
        );
    }
}

/// A literal name can be the one that a menu computes.
#[test]
fn seeded_a_button_can_name_a_menu_with_a_computed_id() {
    let page = |id: &str| {
        plan(&format!(
            r#"component App:
  state name = "actions"
  view:
    column:
      button "Actions" popovertarget="actions"
      column id={id} popover="auto" role="menu":
        button "Save"
"#
        ))
    };
    let result = admit(&page("name"), &App::default());
    assert_eq!(result.unwrap(), Runner::Standard);
    assert!(refused(&page("\"other\"")).contains("give a panel an `id`"));
}

/// The plain program has no menu bar, and no program receives the Windows key.
#[test]
fn seeded_a_menu_bar_needs_the_standard_program_and_keys_that_windows_sends() {
    let app = App::default();
    let page = |attributes: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    column -exact-menu-keys=\"close-window=none\":\n      button \"Go\" {attributes} press=go\n"
        );
        plan(&source)
    };
    for (attributes, runner) in [
        ("", Runner::Plain),
        ("-exact-menu=\"file separator\"", Runner::Standard),
        ("-exact-menu=\"menu(Tools)\"", Runner::Standard),
        ("aria-keyshortcuts=\"Meta+S Control+S\"", Runner::Standard),
        ("aria-keyshortcuts=\"Alt+ArrowLeft\"", Runner::Standard),
    ] {
        assert_eq!(admit(&page(attributes), &app).unwrap(), runner);
    }
    for keys in [
        "\"Meta+S\"",
        "\"Alt+S\"",
        "\"F10\"",
        "(n == 0 ? \"Control+S\" : \"Meta+S\")",
    ] {
        let message = refused(&page(&format!("aria-keyshortcuts={keys}")));
        assert!(message.contains("Write `Mod`"), "{message}");
    }
}

#[test]
fn a_submenu_row_opens_only_a_menu_from_the_page() {
    let source = r#"component App:
  state name = "more"
  action change:
    name = "other"
  view:
    column:
      button "File" popovertarget="file"
      button "Tools" popovertarget="more"
      column id="file" popover="auto" role="menu":
        button "More" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button "Save" press=change
"#;
    assert_eq!(
        admit(&plan(source), &App::default()).unwrap(),
        Runner::Standard
    );
    for (from, to) in [
        ("button \"More\"", "button \"More\" press=change"),
        ("button \"File\"", "button \"File\" -exact-menu=\"status\""),
        (
            "id=\"more\" popover=\"auto\" role=\"menu\"",
            "id=\"more\" popover=\"auto\"",
        ),
        (
            "id=\"more\" popover=\"auto\" role=\"menu\"",
            "id=\"more\" popover=\"manual\"",
        ),
        (
            "id=\"more\" popover=\"auto\" role=\"menu\"",
            "id=name popover=\"auto\"",
        ),
    ] {
        let message = refused(&plan(&source.replace(from, to)));
        assert!(
            message.contains("a submenu needs a button"),
            "{to}: {message}"
        );
    }
}
