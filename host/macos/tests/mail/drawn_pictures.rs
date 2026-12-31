use super::super::*;

#[test]
#[ignore = "shares pictures of a page that the uniform renderer draws, and reads their pixels"]
fn a_picture_has_what_the_uniform_renderer_draws() {
    let page = r##"component App:
  action send:
    share(files=["#box", "#scroller", "#report"], preview="#box")
  action copy:
    copyImage("#scroller")
  view:
    column width="100%" height="100%" background-color="#ffffff":
      button "Send" press=send testId="send"
      column id="box" testId="box" margin-left=20 width=40 height=40 background-color="#ff0000":
        view height=20 background-color="#0000ff"
      scroll id="scroller" testId="scroller" width=40 height=40 background-color="#0000ff":
        view height=20 flex-shrink=0
        view height=100 flex-shrink=0 background-color="#ff0000"
      button "Copy" press=copy testId="copy"
      template id="report" width=40 scale=3:
        column background-color="#00ff00":
          view height=20 background-color="#0000ff"
          image "assets/sender.png" alt="" width=40 height=20
          input type="checkbox" checked=true aria-label="Done" height=40
"##;
    let app = tempfile::tempdir().unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.drawn", "name": "Drawn"}, "renderer": "uniform",
        "grants": ["clipboard.write"], "host": {"macos": {"workerEngine": false}},
    });
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    fs::write(app.path().join("app.contract"), page).unwrap();
    fs::create_dir(app.path().join("assets")).unwrap();
    let middle_is_red = include_bytes!("assets/sender.png");
    fs::write(app.path().join("assets/sender.png"), middle_is_red).unwrap();
    let out = workspace_root().join("target/macos-drawn-pictures");
    let exercise = include_str!("DrawnPictures.swift");
    exercise_window(app.path(), &out, "Drawn", exercise, false);
}
