//! Tab on a page that shows documents, in a real window.
use super::*;

/// GTK would order the controls by position, from one column to the next. The documents stand
/// between controls of the middle column, one right after the other.
const COLUMNS: &str = r#"component App:
  state said = "nothing"
  action heard(text: string):
    said = text
  action ask:
    showModal("card")
  view:
    column gap=4 width="100%":
      button "First"
      row gap=8:
        column width=140:
          button "Left 1"
          row role="toolbar" aria-label="Format":
            button "Bold"
            button "Italic"
          button "Left 2"
        column width=240:
          button "Middle 1"
          iframe id="plain" "/plain.html" sandbox="" width="100%"
          iframe id="one" "/one.html" sandbox="allow-scripts" message=heard width="100%"
          iframe id="two" "/two.html" sandbox="allow-scripts" message=heard width="100%"
          button "Middle 2"
        column width=140:
          button "Right 1"
          button "Right 2" press=ask
      button "Last"
      text `Said ${said}`
      dialog id="card" aria-label="Card" width=420:
        row gap=8:
          column width=120:
            button "One"
            button "Two"
          column width=240:
            button "Three"
            iframe id="bare" "/bare.html" sandbox="allow-scripts" message=heard width="100%"
            iframe id="inner" "/inner.html" sandbox="allow-scripts" message=heard width="100%"
            button "Four"
"#;

/// Two fields that name themselves and count when they get the focus.
const FIELDS: &str = r#"<style>body{margin:0;height:60px}input{display:block;height:20px}</style><input onfocus="tell('A')"><input onfocus="tell('B')"><script>
let count = 0;
const tell = field => parent.postMessage(`NAME-${field} ${++count}`, "*");
</script>"#;

/// Runs scripts and has nothing that takes the focus, so Tab passes over it.
const BARE: &str =
    "<style>body{margin:0;height:60px}</style>Words<script>document.title = 1</script>";

/// Press a key until the focus has been at each of `stops`. A field of a document is one of the
/// names that end with `-A` or `-B`, and "plain" is the document without a control.
async fn visits(window: &Window, key: &str, stops: &[&str]) {
    for stop in stops {
        let before = text("Said");
        input(window, None, &["key", key]).await;
        let what = format!("{key} to {stop}");
        until(&what, || {
            let Some(focus) = gtk4::prelude::GtkWindowExt::focus(window) else {
                return false;
            };
            if stop.contains('-') {
                let said = text("Said");
                let named = |t: &String| t.starts_with(&format!("Said {stop} "));
                said != before && said.as_ref().is_some_and(named)
            } else if *stop == "plain" {
                focus.has_css_class("exact-reader")
            } else {
                widget_text(&focus).as_deref() == Some(stop)
            }
        })
        .await;
    }
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn tab_goes_through_documents_in_the_order_of_the_page() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("plain.html"), MAIL).unwrap();
    std::fs::write(root.path().join("bare.html"), BARE).unwrap();
    for name in ["one", "two", "inner"] {
        let page = FIELDS.replace("NAME", name);
        std::fs::write(root.path().join(format!("{name}.html")), page).unwrap();
    }
    let plan = contract::compile(COLUMNS).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::decode(&bytes).unwrap();
    let passed = Rc::new(Cell::new(false));
    let done = passed.clone();
    glib::spawn_future_local(async move {
        until("the documents", || {
            let shown = window().map(|window| readers(&window)).unwrap_or_default();
            shown.len() == 3 && shown.iter().all(|w| w.height() == 60)
        })
        .await;
        let window = window().unwrap();
        let press = |name: &str| {
            let mut found = widgets(&window).into_iter();
            let is = |w: &Widget| w.is::<gtk4::Button>() && widget_text(w).as_deref() == Some(name);
            found.find(is).unwrap()
        };
        let around = async |stops: &[&str]| {
            let (first, rest) = stops.split_first().unwrap();
            press(first).grab_focus();
            visits(&window, "Tab", rest).await;
            visits(&window, "Tab", &[first]).await;
            let back: Vec<_> = stops.iter().rev().copied().collect();
            visits(&window, "shift+Tab", &back).await;
        };
        around(&[
            "First", "Left 1", "Bold", "Left 2", "Middle 1", "plain", "one-A", "one-B", "two-A",
            "two-B", "Middle 2", "Right 1", "Right 2", "Last",
        ])
        .await;
        press("Right 2")
            .downcast::<gtk4::Button>()
            .unwrap()
            .emit_clicked();
        until("the documents of the dialog", || {
            let shown = readers(&window);
            shown.len() == 5 && shown.iter().all(|w| w.height() == 60)
        })
        .await;
        around(&["One", "Two", "Three", "inner-A", "inner-B", "Four", "Back"]).await;
        done.set(true);
        window.close();
    });
    super::super::super::super::start::show::<false, ()>(
        app,
        plan,
        Default::default(),
        false,
        |_| Ok(()),
    )
    .unwrap();
    assert!(passed.get());
}
