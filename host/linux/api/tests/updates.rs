//! Which updates an installed Linux app opens. Its window is one program for every app of its
//! provider, not one linked for a plan, so an update can show whatever a new app can show.
//! `package::decode`, which checks a signed release before it is stored, takes this path.
use exact_linux_api as api;

/// Opens an update whose build described the app but did not check the view.
fn open(view: &str) -> Result<(), String> {
    let plan = |view: &str| {
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        contract::compile(&source).unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let app = r#"{"app": {"id": "test.app", "name": "Test"}}"#;
    std::fs::write(dir.path().join("app.json"), app).unwrap();
    let app = api::describe(dir.path(), &plan("text \"Old\""), false)?;
    let package = api::encode_update(&app, &plan(view))?;
    api::decode_desktop::<false, false>(&package).map(drop)
}

#[test]
fn an_update_opens_only_with_what_the_window_shows() {
    for view in [
        "text \"New\"",
        "input aria-label=\"Name\"",
        "input type=\"date\" aria-label=\"Day\"",
        "text:\n        text \"a\"\n        text \"b\" padding-left=4",
    ] {
        assert_eq!(open(view), Ok(()), "{view}");
    }
    let video = open("video src=\"/a.mp4\" width=20 height=20").unwrap_err();
    assert!(video.contains("video"), "{video}");
    let popover = open("div popover=\"auto\" id=\"p\":\n        text \"b\"").unwrap_err();
    assert!(popover.contains("menus"), "{popover}");
}

/// GTK marks the suggestions of a slider and has none for a text field.
#[test]
fn an_update_has_suggestions_for_a_slider_alone() {
    let input = |kind: &str| {
        open(&format!(
            "input type=\"{kind}\" list=\"goals\" aria-label=\"Minutes\"
      datalist id=\"goals\":
        option value=\"5\""
        ))
    };
    input("range").unwrap();
    let refused = input("text").unwrap_err();
    assert!(refused.contains("the property `list`"), "{refused}");
}

const RANGES: &str = " decorations=TextDecorations(value=draft, spans=[])";

/// An editor that shows whether an update waits. Only the update colours a range of its text.
fn editor(root: &std::path::Path, delivery: bool, ranges: &str) -> exact_plan::Plan {
    let (read, shown) = match delivery {
        true => (
            "  resource release = exactDelivery() as shape Release\n",
            "      if release.staged:\n        text \"Ready\"\n",
        ),
        false => ("", ""),
    };
    let source = format!(
        r##"type Release = {{ staged: bool }}
decoration comment color="#15803d"
component App:
{read}  state draft = ""
  action edit(next: string):
    draft = next
  view:
    column:
      textarea value=draft input=edit{ranges} aria-label="Source"
{shown}"##
    );
    let path = root.join("app.contract");
    std::fs::write(&path, source).unwrap();
    contract::compile_path(&path).unwrap()
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let app = r#"{"app": {"id": "test.app", "name": "Test"}}"#;
    std::fs::write(dir.path().join("app.json"), app).unwrap();
    dir
}

fn painted<T>(app: T) -> Result<T, String> {
    match cfg!(feature = "field-decorations") {
        true => Ok(app),
        false => Err(api::DECORATIONS_REPAIR.into()),
    }
}

const RELEASE: api::delivery::Release = api::delivery::Release {
    version: "1.0.0",
    build_number: None,
};

/// A signed release passes the same check before it is stored, so the app keeps the one it has.
#[test]
fn an_update_with_decorations_needs_a_presenter_that_paints_them() {
    use api::{delivery, Provider};
    let dir = project();
    for provider in [Provider::Plain, Provider::Facts, Provider::Live] {
        let delivery = provider != Provider::Plain;
        let (old, new) = (
            editor(dir.path(), delivery, ""),
            editor(dir.path(), delivery, RANGES),
        );
        let mut app = match provider {
            Provider::Live => {
                delivery::live_product(dir.path(), &old, RELEASE, &[("draft", "draft.v1")])
            }
            _ => delivery::updated_product(dir.path(), &old, Some(RELEASE)),
        }
        .unwrap();
        app.updated_ranges = provider != Provider::Live;
        let package = api::encode_update(&app, &new).unwrap();
        let opened = delivery::package::decode(&package, provider, "test.app").map(drop);
        assert_eq!(opened, painted(()), "{}", provider.runner());
        // The field is that of an update. A package of any other app is refused with it.
        if app.updated_ranges {
            let opened = match provider {
                Provider::Plain => api::open_window::<false, false>(&package),
                _ => delivery::decode(&package),
            };
            let refused = Err("incompatible Linux application".into());
            assert_eq!(opened.map(drop), refused, "{}", provider.runner());
        }
    }
}

/// The app is checked once, for the window that opens it.
#[test]
fn a_release_with_decorations_keeps_the_presenter_of_the_app() {
    use api::{delivery::updated_product, Provider};
    let dir = project();
    for (delivery, provider) in [(false, Provider::Plain), (true, Provider::Facts)] {
        let plan = editor(dir.path(), delivery, RANGES);
        let app = updated_product(dir.path(), &plan, Some(RELEASE));
        let chosen = app.map(|app| app.provider(&plan).runner());
        let chosen = chosen.map_err(String::from);
        assert_eq!(chosen, painted(provider.runner()));
    }
}

#[test]
fn updates_bring_no_decorations_to_a_game_or_server_regions() {
    let dir = project();
    let mut app = api::describe(dir.path(), &editor(dir.path(), false, ""), false).unwrap();
    let plan = editor(dir.path(), false, RANGES);
    app.updated_ranges = true;
    assert!(app.draws_ranges(&plan));
    app.world = Some(api::World::PlantLife);
    assert!(!app.draws_ranges(&plan));
    app.world = None;
    app.regions = Some(api::regions::Profile::Assistant);
    assert!(!app.draws_ranges(&plan));
}
