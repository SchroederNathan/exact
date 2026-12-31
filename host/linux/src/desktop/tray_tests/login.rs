//! A window that the login opens behind its status item (LLP 1231.000 D15, D29).
use super::*;
use exact_module_schema::local::{self, login_item::PACKAGE_ID};

const APP: &str = r#"use loginItem, LoginItem from "LOGIN_ITEM"
type Page = { restores: number, visibilityState: string }
component App:
  resource login = loginItem() as shape LoginItem
  resource page = exactPage() as shape Page
  state asked = 0
  state ready = true
  action before:
    asked = asked + 1
    preventDefault()
  action show:
    focus()
  action leave:
    close()
  view:
    column beforeunload=before:
      if ready:
        button -exact-menu="status" aria-label="Sessions" title=`Back ${page.restores} ${page.visibilityState}` press=show:
          image "symbol:star-fill" width=16 height=16
      text `Back ${page.restores} ${page.visibilityState}`
      text `Asked ${asked}`
      text (current(login) ? "Login" : "")
      button "Leave" press=leave
"#;

/// Run the app as its own presenter does. A login starts it, unless `again` did.
fn run(source: &str, operate: impl FnOnce(&mut Panel) + Send + 'static) {
    let root = tempfile::tempdir().unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "dev.exact.login", "name": "Login"},
        "packages": [PACKAGE_ID],
    });
    std::fs::write(root.path().join("app.json"), manifest.to_string()).unwrap();
    let entry_file = root.path().join("app.contract");
    std::fs::write(&entry_file, source.replace("LOGIN_ITEM", PACKAGE_ID)).unwrap();
    let compiled = contract::compile_path_ported_for_target(&entry_file, "linux").unwrap();
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("the app has no collection")
    };
    let app = api::providers::describe(root.path(), &plan, false, [0; 32]).unwrap();
    let (release, schemas) =
        local::linux_providers(root.path(), &plan, b"login", |_| None).unwrap();
    let release = serde_json::to_vec(&release).unwrap();
    let schema = serde_json::to_vec(&schemas[0]).unwrap();
    let package = crate::providers::Package::login_item(&schema, &app.id, &app.name).unwrap();
    let operate = |context: &glib::MainContext| operate(&mut Panel::new(context));
    with_panel(operate, || {
        let linked = start::Linked {
            release: &release,
            packages: vec![package],
            factories: &[],
        };
        let mut launch = start::Launch::default();
        launch.entry = started();
        start::show_providers(app, plan, linked, launch).unwrap();
    });
}

fn started() -> LaunchUrl {
    match std::env::var_os(AGAIN) {
        Some(_) => entry(),
        None => LaunchUrl::split(&[LOGIN.into()]).unwrap().0,
    }
}

/// A window that would give up on a panel has done so by then.
fn outwait(panel: &Panel) {
    let start = Instant::now();
    panel.until("the wait", |_| {
        start.elapsed() > PANEL + Duration::from_millis(500)
    });
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_opens_the_window_from_the_status_item() {
    run(APP, |panel| {
        // The panel starts after the app.
        panel.rest();
        assert_eq!(windows(), 0);
        panel.open();
        panel.until("the first page", |p| p.tip() == "Back 0 hidden");
        outwait(panel);
        assert_eq!(windows(), 0);
        let test =
            "desktop::tray::tests::login::seeded_the_login_opens_the_window_from_the_status_item";
        assert!(again(panel, test, LOGIN).status.success());
        assert_eq!(windows(), 0, "a second login start shows nothing");
        // A window that never showed can still have work to save.
        panel.click("Quit");
        panel.window(true);
        panel.until("the handler", |_| {
            on_gtk(|w| says(w, "Asked 1") && says(w, "Back 1 visible") && says(w, "Login"))
        });
        on_gtk(|w| w.close());
        panel.window(false);
        panel.call(ITEM_PATH, ITEM, "Activate", (0i32, 0i32).to_variant());
        panel.window(true);
        on_gtk(|w| w.close());
        panel.window(false);
        assert!(again(panel, test, "").status.success());
        panel.window(true);
        press("Leave");
    });
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_shows_the_window_on_a_desktop_without_a_panel() {
    run(APP, |panel| {
        assert_eq!(windows(), 0);
        panel.window(true);
        panel.until("the page", |_| on_gtk(|w| says(w, "Back 1 visible")));
        press("Leave");
    });
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_shows_the_window_if_the_first_frame_has_no_item() {
    let source = APP.replace("state ready = true", "state ready = false");
    assert_ne!(source, APP);
    run(&source, |panel| {
        let start = Instant::now();
        panel.window(true);
        assert!(start.elapsed() < PANEL, "the window waited for a panel");
        press("Leave");
    });
}

#[cfg(feature = "custom-sidebar")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_puts_the_sidebar_in_its_pane_before_the_window_opens() {
    let aside = "      aside toolbarPlacement=\"sidebar\" width=220:\n        text \"Aside\"\n";
    let source = APP.replace("      if ready:", &format!("{aside}      if ready:"));
    assert_ne!(source, APP);
    /// The width of the page, once the aside is in the pane.
    fn page(window: &Window) -> Option<i32> {
        let mut widgets = vec![window.clone().upcast::<Widget>()];
        let aside = loop {
            let widget = widgets.pop()?;
            let label = widget.downcast_ref::<Label>();
            if label.is_some_and(|label| label.text() == "Aside") {
                break widget;
            }
            let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
            widgets.extend(children);
        };
        let split = aside.ancestor(gtk4::Paned::static_type())?;
        let split = split.downcast::<gtk4::Paned>().unwrap();
        let page = split.end_child().unwrap();
        (!aside.is_ancestor(&page)).then(|| page.width())
    }
    run(&source, |panel| {
        panel.open();
        panel.until("the first page", |p| p.tip() == "Back 0 hidden");
        assert!(on_gtk(page).is_some(), "the hidden page holds the aside");
        panel.call(ITEM_PATH, ITEM, "Activate", (0i32, 0i32).to_variant());
        panel.window(true);
        panel.until("the page beside the pane", |_| {
            on_gtk(page).is_some_and(|width| width > 0) && on_gtk(|w| says(w, "Aside"))
        });
        press("Leave");
    });
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_opens_a_collection_from_the_status_item() {
    let root = tempfile::tempdir().unwrap();
    let operate = |context: &glib::MainContext| {
        let mut panel = Panel::new(context);
        panel.open();
        panel.click("Add");
        panel.until("the new note's tip", |p| p.tip() == "1 added");
        outwait(&panel);
        assert_eq!(windows(), 0);
        panel.call(ITEM_PATH, ITEM, "Activate", (0i32, 0i32).to_variant());
        panel.window(true);
        panel.until("the note", |_| {
            on_gtk(|w| says(w, "Added 1") && says(w, "Note 0"))
        });
        panel.click("Leave");
    };
    with_panel(operate, || {
        run_collection(root.path(), |options| options.entry = started());
    });
}

/// `launch` opens the window of an app with an account, whose item is on the page of the account.
#[cfg(feature = "account")]
pub(in crate::desktop) fn start_an_account(signed_in: bool, launch: impl FnOnce(LaunchUrl)) {
    let operate = move |context: &glib::MainContext| {
        let mut panel = Panel::new(context);
        if signed_in {
            panel.open();
            panel.until("the account's item", |p| p.tip() == "Signed in");
            outwait(&panel);
            assert_eq!(windows(), 0);
            panel.call(ITEM_PATH, ITEM, "Activate", (0i32, 0i32).to_variant());
        }
        let start = Instant::now();
        panel.window(true);
        assert!(start.elapsed() < PANEL, "the window waited for a panel");
        let page = if signed_in {
            "Signed in as north"
        } else {
            "Sign in"
        };
        panel.until(page, |_| on_gtk(move |w| says(w, page)));
        press("Leave");
    };
    with_panel(operate, || launch(started()));
}
