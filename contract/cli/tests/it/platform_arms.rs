//! A program compiled for one host, without the arms that `exactPage().platform` never shows there
//! (LLP 1258.003 D4). `cli/tests/table/platform.rs` has the hosts' own findings.

use crate::folder::Folder;
use exact_core_plan::BindingKey;
use exact_plan::Plan;

const APP: &str = "app App uses [http(\"https://one.example\"), http(\"https://two.example\")]
type Page = { platform: string }

api demo:
  url \"{env:TEST_API_BASE}\"
  source ping() -> string:
    get \"/ping\"

component App:
  resource page = exactPage() as shape Page
  resource pong = demo.ping()
  view:
    column:
      if page.platform == \"web\":
        text \"Web\"
      else:
        text \"Other\"
";

fn texts(plan: &Plan) -> Vec<&str> {
    let texts = plan.strings.iter();
    texts
        .filter(|text| ["Web", "Other"].contains(text))
        .collect()
}

/// `exact check` for a host compiles twice: here for no host, then its admission for the host.
#[test]
fn a_check_leaves_the_compile_for_its_host_to_the_admission() {
    let source = "type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state all = false
  action toggle:
    all = !all
  view:
    column:
      if page.platform == \"android\":
        input id=\"q\" type=\"search\" aria-label=\"Find\"
        button \"All\" aria-pressed=all aria-controls=\"q\" toolbarPlacement=\"search\" press=toggle
";
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let report = session.check_path_source_for_target(path, source, Some("android"));
    assert!(report.ok, "{:?}", report.diagnostics);
    let admitted = session.check_target(path, Some("android"), &mut Default::default());
    let errors = admitted.err().expect("Android has no search placement");
    assert_eq!((errors.len(), errors[0].span.line), (1, 12), "{errors:?}");
}

#[test]
fn an_admission_reuses_only_the_program_that_was_just_checked() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, APP).unwrap();
    let manifest = r#"{"app":{"id":"org.example.arms","name":"Arms"},"env":["TEST_API_BASE"]}"#;
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    let api = |origin: &str| std::fs::write(dir.join(".env"), format!("TEST_API_BASE={origin}"));
    api("https://one.example").unwrap();
    let mut session = contract::CompileSession::new();
    let admit = |session: &mut contract::CompileSession| match session.check_target(
        &path,
        Some("ios"),
        &mut Default::default(),
    ) {
        Ok(contract::PortCompiled::Ordinary(plan, _)) => Ok(plan),
        Ok(_) => panic!("no collection"),
        Err(errors) => Err(errors[0].id.to_string()),
    };
    let faulty = APP.replace("\"Web\"\n      else", "missing\n      else");
    assert!(
        session
            .check_path_source_for_target(&path, APP, Some("ios"))
            .ok
    );
    let plan = admit(&mut session).unwrap();
    assert_eq!(texts(&plan), ["Other"]);
    // Nothing reads the platform any more, and the plan still belongs to its host.
    assert_eq!(plan.page_platform(), Some("ios"));
    assert!(
        session
            .check_path_source_for_target(&path, APP, Some("ios"))
            .ok
    );
    api("https://two.example").unwrap();
    let plan = admit(&mut session).unwrap();
    assert_eq!(plan.str(plan.fetches[0].origin), "https://two.example");
    assert!(
        session
            .check_path_source_for_target(&path, APP, Some("ios"))
            .ok
    );
    session.set_contract_overlay(&path, faulty);
    assert_eq!(admit(&mut session).unwrap_err(), "type-unknown-name");
}

/// The arm that is left out has the only write that settles the type of `chosen`. The whole program
/// settles it only with the app's texts, which `t` needs.
#[test]
fn a_verified_program_takes_its_types_from_an_arm_left_out_of_a_localized_app() {
    let dir = Folder::new();
    std::fs::create_dir_all(dir.join("strings")).unwrap();
    let entry = dir.join("app.contract");
    let source = r#"type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state chosen = none
  action pick:
    chosen = some("one")
  view:
    column:
      text t("title")
      if chosen != none:
        text "Chosen"
      if page.platform == "macos":
        button "Pick" press=pick
"#;
    std::fs::write(&entry, source).unwrap();
    std::fs::write(dir.join("strings/en.json"), r#"{"title":"Notes"}"#).unwrap();
    let mut session = contract::CompileSession::for_target(None);
    session.compile_path(&entry).unwrap();
    let (file, _) = contract::load_program_for_verification(&mut session, &entry).unwrap();
    let chosen = &file.components[0].states[0].expr;
    assert!(
        matches!(chosen, contract_syntax::Expr::Typed(_, ty, _) if ty.to_string() == "option<string>"),
        "{chosen:?}"
    );
}

#[test]
fn a_helper_selects_only_for_a_known_device() {
    let dir = Folder::new();
    std::fs::write(
        dir.join("helpers.contract"),
        r#"type Page = { platform: string }
fn web(p: Page) -> bool = p.platform == "web"
fn onWeb(p: Page) -> bool = web(p)
"#,
    )
    .unwrap();
    let source = r#"use Page, onWeb as isWeb from "./helpers.contract"
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if isWeb(page):
        text "Web"
      else:
        text "Other"
"#;
    let path = dir.join("app.contract");
    let mut session = contract::CompileSession::new();
    std::fs::write(&path, source).unwrap();
    for (target, expected) in [("ios", "Other"), ("web", "Web")] {
        let contract::PortCompiled::Ordinary(plan, _) = session
            .check_target(&path, Some(target), &mut Default::default())
            .unwrap()
        else {
            panic!("expected an ordinary plan")
        };
        assert_eq!(texts(&plan), [expected]);
    }
    std::fs::write(&path, source.replace("isWeb(page)", "onWeb(page)")).unwrap();
    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "contract-use-missing", "{error}");
}

#[test]
fn an_unused_component_leaves_no_device_read() {
    for (view, used) in [("text \"Home\"", false), ("Details()", true)] {
        let plan = contract::compile(&format!(
            r#"type Page = {{ platform: string }}
component App:
  view:
    {view}
component Details:
  resource device = exactPage() as shape Page
  view:
    text device.platform
"#
        ))
        .unwrap();
        assert_eq!(plan.strings.iter().any(|s| s == "device@Details"), used);
    }
}

const HOSTS: [&str; 6] = ["web", "ios", "macos", "android", "linux", "windows"];

/// The errors of `exact check` for `host`, as line and message.
fn refused(source: &str, host: Option<&str>) -> Vec<(u32, String)> {
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let report = session.check_path_source_for_target(path, source, host);
    let mut errors: Vec<_> = (report.diagnostics.into_iter())
        .map(|d| d.error)
        .filter(|e| !e.is_warning())
        .collect();
    if errors.is_empty() {
        let admitted = session.check_target(path, host, &mut Default::default());
        errors = admitted.err().unwrap_or_default();
    }
    let line = |e: contract::CompileError| (e.span.line, e.message);
    errors.into_iter().map(line).collect()
}

/// A filter whose Apple arm requires the platform's picker. The requirement is in line 13.
const FILTER: &str = r#"type Page = { platform: string }
fn apple(p: Page) -> bool = p.platform == "ios" || p.platform == "macos"
component App:
  state latest = false
  resource page = exactPage() as shape Page
  derive native = apple(page)
  action choose(value: bool):
    latest = value
  view:
    column:
      if page.platform == "ios" || page.platform == "macos":
        // A plain row of two buttons.
        row role="radiogroup" aria-label="Filter" requires="segmented-control":
          button "Featured" role="radio" aria-checked=(!latest) press=choose(false)
          button "Latest" role="radio" aria-checked=latest press=choose(true)
      else:
        row role="radiogroup" aria-label="Filter" padding=3 border-radius=18:
          button "Featured" role="radio" aria-checked=(!latest) press=choose(false)
          button "Latest" role="radio" aria-checked=latest press=choose(true)
"#;
const APPLE: &str = r#"if page.platform == "ios" || page.platform == "macos":"#;

#[test]
fn a_required_segmented_control_says_nothing_where_its_arm_never_runs() {
    let branch = |from: &str| FILTER.replace(APPLE, from);
    for source in [
        FILTER.to_owned(),
        branch("if native:"),
        branch("if apple(page):"),
        branch(
            r#"if page.platform != "web" && page.platform != "android" && page.platform != "linux" && page.platform != "windows":"#,
        ),
    ] {
        for host in HOSTS.map(Some).into_iter().chain([None]) {
            assert_eq!(refused(&source, host), [], "{host:?}: {source}");
        }
        for wrong in ["border-width=1", r#"-exact-control-size="large""#] {
            let broken = source.replacen(
                "aria-checked=latest",
                &format!("{wrong} aria-checked=latest"),
                1,
            );
            for host in ["ios", "macos"] {
                let errors = refused(&broken, Some(host));
                assert_eq!((errors.len(), errors[0].0), (1, 15), "{host}: {errors:?}");
                assert!(errors[0].1.contains("segmented-control"), "{errors:?}");
            }
            assert_eq!(refused(&broken, Some("web")), []);
        }
    }
    let other = branch(r#"if page.platform != "web":"#);
    let matched = branch("match page.platform:\n       case \"ios\" | \"macos\":")
        .replace("      else:", "       case _:");
    for source in [other, matched] {
        for host in ["web", "ios"] {
            assert_eq!(refused(&source, Some(host)), [], "{host}: {source}");
        }
    }
}

#[test]
fn a_required_segmented_control_is_refused_where_its_row_can_run() {
    let other = FILTER.replace(APPLE, r#"if page.platform != "web":"#);
    let runtime = FILTER.replace(APPLE, "if latest:");
    // The arm of another row does not excuse this one.
    let bare = FILTER.replace(
        &format!("      {APPLE}"),
        "      if page.platform == \"ios\":\n        text \"iOS\"\n      if true:",
    );
    for (source, line, hosts) in [
        (other, 13, &["android", "linux", "windows"][..]),
        (runtime, 13, &["web", "android", "linux", "windows"]),
        (bare, 15, &["web", "android", "linux", "windows"]),
    ] {
        for host in hosts {
            let errors = refused(&source, Some(host));
            assert_eq!((errors.len(), errors[0].0), (1, line), "{host}: {errors:?}");
            let message = &errors[0].1;
            assert!(
                message.contains(&format!("`{host}` has no native")) && message.contains(APPLE)
            );
        }
    }
}

/// UIKit draws the divider and AppKit the symbol. Neither takes the other's.
#[test]
fn an_arm_for_one_apple_host_is_not_judged_for_the_other() {
    let divider = "          box position=\"absolute\" pointer-events=\"none\" width=1 height=20\n          button \"Latest\"";
    let ios = FILTER
        .replace(APPLE, r#"if page.platform == "ios":"#)
        .replacen("          button \"Latest\"", divider, 1);
    let symbol = "button aria-label=\"Featured\" role=\"radio\" aria-checked=(!latest) press=choose(false):\n            image \"symbol:star\"";
    let plain = r#"button "Featured" role="radio" aria-checked=(!latest) press=choose(false)"#;
    let macos = FILTER
        .replace(APPLE, r#"if page.platform == "macos":"#)
        .replacen(plain, symbol, 1);
    for (source, own) in [(ios, "ios"), (macos, "macos")] {
        for host in HOSTS.map(Some).into_iter().chain([None]) {
            assert_eq!(refused(&source, host), [], "{host:?}: {source}");
        }
        let both = source.replace(&format!("if page.platform == \"{own}\":"), APPLE);
        for host in ["ios", "macos"] {
            let errors = refused(&both, Some(host));
            assert_eq!(errors.is_empty(), host == own, "{host}: {errors:?}");
        }
    }
}

/// Each line is for `own` alone, and `other` refuses it where it can run.
#[test]
fn an_arm_can_hold_what_only_its_host_draws() {
    for (own, other, line) in [
        (
            "ios",
            "web",
            "button aria-label=\"Close\" -exact-corner-style=\"circle\":\n          image \"symbol:close\"",
        ),
        (
            "ios",
            "web",
            "column id=\"word\" popover=\"auto\" position-area=\"inline-end\" navigationDetent=\"auto\":\n          text \"Word\"",
        ),
        (
            "web",
            "tvos",
            "list virtualized=true listStyle=\"none\" height=200:\n          view height=20\n          for word in [\"One\", \"Two\"] key=word:\n            text word",
        ),
        (
            "web",
            "ios",
            "textarea aria-label=\"Name\" placeholder=\"Name\" field-sizing=\"content\":\n          ::placeholder:\n            font-size=16",
        ),
        (
            "web",
            "ios",
            "input aria-label=\"Name\" placeholder=\"Name\":\n          ::placeholder:\n            font-size=\"0.9rem\"",
        ),
    ] {
        let app = |host: &str| {
            format!(
                "type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      button \"Word\" popovertarget=\"word\"
      if page.platform == \"{host}\":
        {line}
      else:
        text \"Other\" id=\"word\" popover=\"auto\"
"
            )
        };
        for host in [own, other] {
            assert_eq!(refused(&app(own), Some(host)), [], "{host}: {line}");
        }
        let errors = refused(&app(other), Some(other));
        let at = 8 + line.contains("font-size") as u32 * 2;
        assert_eq!((errors.len(), errors[0].0), (1, at), "{line}: {errors:?}");
    }
}

const DIRECTORY: &str = r#"component App:
  state groups: string[2] = ["A", "B"]
  view:
    column height=180:
      list listStyle="plain" virtualized=true height=180 searchSectionIndex=false:
        for g in groups key=g:
          section sectionIndexLabel=g:
            text g height=200
"#;

#[test]
fn section_index_is_an_ios_projection() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, DIRECTORY).unwrap();
    for host in HOSTS {
        let mut session = contract::CompileSession::new();
        let compiled = session
            .check_target(&path, Some(host), &mut Default::default())
            .unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("{host}")
        };
        assert_eq!(
            plan.strings.iter().any(|s| s == "Section index"),
            host == "ios",
            "{host}"
        );
    }
}

#[test]
fn section_index_keeps_the_route_list_under_its_header() {
    let app = super::fixed_beside::route(
        r#"list flex=1 min-height=0 listStyle="plain" searchSectionIndex=true
  section sectionIndexLabel=""
    input value=q input=edit aria-label="Search"
  section
    text "Favorites"
  section sectionIndexLabel="A"
    text "Apple""#,
    );
    let large = app.replace("aria-level=2", "aria-level=1").replace(
        "main navigationKey",
        r#"main viewport-fit="cover" navigationKey"#,
    );
    assert_eq!(refused(&large, Some("ios")), []);
}

#[test]
fn a_section_index_preserves_a_single_root() {
    let app = r#"component App:
  view:
    list height=150 listStyle="plain":
      section sectionIndexLabel="A":
        text "Apple"
      section sectionIndexLabel="B":
        text "Berry"
"#;
    for host in HOSTS {
        assert_eq!(refused(app, Some(host)), []);
        let repeated = app.replace("Label=\"B\"", "Label=\"A\"");
        assert!(refused(&repeated, Some(host))[0]
            .1
            .contains("different `sectionIndexLabel`"));
    }
    let margin = app.replace("list height", "list margin-right=10 height");
    assert!(refused(&margin, Some("ios"))[0]
        .1
        .contains("margin-inline-end"));
}

#[test]
fn section_index_reads_the_local_bindings_at_the_list() {
    let (head, list) = DIRECTORY.split_once("      list").unwrap();
    let list = format!("list{list}").replace("Label=g", "Label=(first + g)");
    for (start, spaces, end) in [
        ("let first = \"Z\"", 6, ""),
        ("for first in groups key=first:", 8, ""),
        (
            "match groups.at(0):\n        case some(first):",
            10,
            "        case none:\n          empty\n",
        ),
    ] {
        let mut source = format!("{head}      {start}\n");
        for line in list.lines() {
            let line = line.strip_prefix("      ").unwrap_or(line);
            source.push_str(&format!("{}{line}\n", " ".repeat(spaces)));
        }
        source.push_str(end);
        assert_eq!(refused(&source, Some("ios")), [], "{source}");
        if start.starts_with("for ") {
            let shadow = source.replace("first", "g");
            assert_eq!(refused(&shadow, Some("ios")), [], "{shadow}");
        }
    }
}

#[test]
fn section_index_checks_the_declarations_even_where_the_index_is_absent() {
    for (from, to, remedy) in [
        ("Label=g", "Label=123", "sectionIndexLabel"),
        ("Index=false", "Index=groups.length", "searchSectionIndex"),
        (" sectionIndexLabel=g", "", "sectionIndexLabel"),
        ("listStyle=\"plain\"", "listStyle=\"none\"", "listStyle"),
        ("listStyle=\"plain\"", "", "listStyle"),
        (
            "section sectionIndexLabel=g:\n            text",
            "if true:\n            section sectionIndexLabel=g:\n              text",
            "direct",
        ),
    ] {
        let app = DIRECTORY.replace(from, to);
        for host in HOSTS {
            let errors = refused(&app, Some(host));
            assert!(
                errors.iter().any(|(_, msg)| msg.contains(remedy)),
                "{host} {app} {errors:?}"
            );
        }
    }
}

#[test]
fn section_index_keeps_test_ids_and_english_defaults_out_of_authored_content() {
    let dir = Folder::new();
    for lang in ["en", "de"] {
        dir.write(&format!("strings/{lang}.json"), r#"{"save":"A"}"#);
    }
    dir.write("app.contract", DIRECTORY);
    let path = dir.at("app.contract");
    let mut session = contract::CompileSession::new();
    let report = session.check_path_source_for_target(&path, DIRECTORY, Some("ios"));
    assert!(report.ok, "{:?}", report.diagnostics);
    let compiled = session
        .check_target(&path, Some("ios"), &mut Default::default())
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!()
    };
    assert!(!plan
        .bindings
        .iter()
        .any(|b| b.is_prop(exact_kernel_style::PropId::TestId)));
    assert!(!report
        .diagnostics
        .iter()
        .any(|d| d.error.id == "lower-text-untranslated"));
}

#[test]
fn section_index_checks_the_extra_space_on_each_host() {
    for host in HOSTS {
        for margin in [
            "margin-right=8",
            "margin-inline-end=\"8px\"",
            "margin-inline-end=\"auto\"",
        ] {
            let app = DIRECTORY.replace("list listStyle", &format!("list {margin} listStyle"));
            for source in [
                app,
                format!(
                    "style Edge:\n  {margin}\n{}",
                    DIRECTORY.replace("list listStyle", "list class=Edge listStyle")
                ),
            ] {
                let errors = refused(&source, Some(host));
                assert!(errors.iter().any(|(_, msg)| msg.contains("margin-inline-end") && msg.contains("points")), "{host} {margin} {errors:?}");
            }
        }
        let dynamic = DIRECTORY.replace(
            "list listStyle",
            "list margin-inline-end=groups.length listStyle",
        );
        assert_eq!(refused(&dynamic, Some(host)), [], "{host}");
        let string = dynamic.replace(
            "margin-inline-end=groups.length",
            r#"margin-inline-end=(groups.at(0) ?? "")"#,
        );
        assert!(
            refused(&string, Some(host))
                .iter()
                .any(|(_, msg)| msg.contains("number")),
            "{host}"
        );
        let conditional = format!(
            "style Edge:\n  margin-inline-end=8\n{}",
            DIRECTORY.replace(
                "list listStyle",
                "list class=(groups.length > 0 ? Edge : none) listStyle"
            )
        );
        assert_eq!(refused(&conditional, Some(host)), [], "{host}");
    }
}
