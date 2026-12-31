//! Private providers for the pictures of a share, and for the files that an app shares or shows.
//! A text or a URL needs no provider.

use exact_module_schema::android::Component;
use exact_plan::Plan;

pub(super) const ID: &str = "@exact/share";
pub(super) const PROVIDER: &str = include_str!("SharedPngs.kt");
pub(super) const SHOWN_ID: &str = "@exact/show-file";
pub(super) const SHOWN_PROVIDER: &str = include_str!("ShownFiles.kt");
pub(super) const LENT_FILES: &str = include_str!("LentFiles.kt");

pub(crate) fn used(plan: &Plan) -> bool {
    exact_core_plan::share_required(plan)
        && plan.actions.iter().any(|action| {
            let ops: Vec<_> = exact_plan::bytecode::instructions_of(plan.code_at(action.body))
                .flatten()
                .collect();
            exact_plan_analysis::arguments::shares_files(plan, &ops, "android")
        })
}

pub(crate) const CLASS: &str = "exact.modules.exact_share.SharedPngs";

pub(crate) const SHOWN_CLASS: &str = "exact.modules.exact_share.ShownFiles";

pub(super) fn provider() -> Component {
    component(CLASS, "${applicationId}.exact-share")
}

pub(super) fn shown_provider() -> Component {
    component(SHOWN_CLASS, "${applicationId}.exact-show")
}

fn component(class: &str, authority: &str) -> Component {
    let attributes = [
        ("authorities", authority),
        ("exported", "false"),
        ("grantUriPermissions", "true"),
    ];
    Component {
        element: "provider".into(),
        name: class.into(),
        attributes: attributes.map(|(k, v)| (k.into(), v.into())).into(),
        metadata: Default::default(),
        properties: Default::default(),
        filters: vec![],
    }
}

#[test]
fn a_geometry_read_before_html_does_not_add_the_picture_provider() {
    for (call, expected) in [
        (r#"share(text="Notes", html=body)"#, false),
        (r##"share(text="Notes", files=["#card"], html=body)"##, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  action send:
    let box = frame("card")
    let body = box.width > 0 ? "<b>Notes</b>" : "Notes"
    {call}
  view:
    button "Share" id="card" press=send
"#
        ))
        .unwrap();
        assert_eq!(used(&plan), expected, "{call}");
    }
}

#[test]
fn only_a_share_that_can_name_a_file_links_the_file_provider() {
    for (guard, files, linked) in [
        (
            "page.canShareFiles",
            r#"["app:/data/notes.txt"]"#,
            [true, true],
        ),
        ("page.canShare", r##"["#card"]"##, [true, false]),
        ("page.canShare", r##"["#card", path]"##, [true, true]),
        (
            r#"page.platform == "web""#,
            r#"["app:/data/notes.txt"]"#,
            [false, false],
        ),
    ] {
        let plan = contract::compile(&format!(
            r##"type Page = {{ canShare: bool, canShareFiles: bool, platform: string }}
component App:
  resource page = exactPage() as shape Page
  state path = "app:/data/notes.txt"
  action send:
    if {guard}:
      share(files={files})
    else:
      share(text="Notes")
    path = "app:/data/more.txt"
  view:
    button("Share", id="card", press=send)
"##
        ))
        .unwrap();
        assert_eq!(
            [used(&plan), crate::lends_files(&plan)],
            linked,
            "{guard} {files}"
        );
    }
}
