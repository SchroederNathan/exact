//! `send answer = requestPermission("accelerometer", "world")` (LLP 1183.000 F5).
use crate::folder::Folder;
use std::path::Path;

const APP: &str = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  mutation answer as shape string
  action ask:
    send answer = requestPermission("accelerometer", "world")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Shake" press=ask
      text answer ?? page.platform
"#;
const NATIVE: [&str; 5] = ["ios", "android", "macos", "linux", "windows"];
const ASK: &str = r#"requestPermission("accelerometer", "world")"#;

fn sources(plan: &exact_plan::Plan) -> Vec<&str> {
    plan.sources.iter().map(|s| plan.str(s.name)).collect()
}

#[test]
fn a_mutation_asks_for_the_motion_of_a_canvas_by_literals() {
    let plan = contract::compile(APP).unwrap();
    assert!(sources(&plan).contains(&exact_plan::PERMISSION_SEND));
    for (old, new, part) in [
        (r#", "world")"#, ")", "as literals"),
        (r#""world")"#, "page.platform)", "as literals"),
        (r#", "world")"#, r#", "world", "read")"#, "as literals"),
        (
            "answer as shape string",
            "answer as shape bool",
            "`\"unavailable\"`",
        ),
    ] {
        let error = contract::compile(&APP.replace(old, new)).unwrap_err();
        assert_eq!(error.id, "type-permission-argument", "{new}: {error}");
        assert!(error.message.contains(part), "{new}: {error}");
    }
    let error = contract::compile(&APP.replace(r#""world")"#, r#""moon")"#)).unwrap_err();
    assert!(error.message.contains("moon"), "{error}");
}

/// The command for a picked file, and an app's own function, share the name.
#[test]
fn the_other_calls_of_that_name_keep_their_meaning() {
    let file = r#"requestPermission("asked", "doc:/1/notes.md", "read")"#;
    let statement = APP.replace(&format!("send answer = {ASK}"), file);
    let statement = statement.replace("text answer", "text id=\"asked\" answer");
    let plan = contract::compile(&statement).unwrap();
    assert!(!sources(&plan).contains(&exact_plan::PERMISSION_SEND));

    let own = APP.replace(ASK, r#"requestPermission("camera")"#);
    assert!(sources(&contract::compile(&own).unwrap()).contains(&"requestPermission"));
    let declared = format!(
        "source requestPermission(what: string, name: string) -> string:\n  url \"https://api.example.com/{{what}}/{{name}}\"\n{APP}"
    );
    let plan = contract::compile(&declared).unwrap();
    assert!(!sources(&plan).contains(&exact_plan::PERMISSION_SEND));
}

/// A web guard leaves the send out of every native plan.
#[test]
fn a_build_for_another_host_leaves_out_a_guarded_send() {
    let ask = format!("send answer = {ASK}");
    let press = r#"button "Shake" press=ask"#;
    let action = APP.replace(&ask, &format!("if page.platform == \"web\":\n      {ask}"));
    let view = APP.replace(
        press,
        &format!("if page.platform == \"web\":\n        {press}"),
    );
    let dir = Folder::new();
    let path = dir.join("app.contract");
    for source in [action, view] {
        std::fs::write(&path, source).unwrap();
        for (host, held) in [
            ("web", true),
            ("ios", false),
            ("macos", false),
            ("android", false),
            ("linux", false),
            ("windows", false),
        ] {
            let compiled = contract::compile_path_ported_for_target(&path, host).unwrap();
            let contract::PortCompiled::Ordinary(plan, map) = compiled else {
                panic!("the app has no collection");
            };
            contract::check_plan_target(&plan, host, Some(&map), &path).unwrap();
            let holds = sources(&plan).contains(&exact_plan::PERMISSION_SEND);
            assert_eq!(holds, held, "{host}");
        }
    }
}

#[test]
fn native_motion_needs_a_game_for_the_named_canvas() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, APP).unwrap();
    for name in ["other", "world"] {
        let manifest = serde_json::json!({
            "app": {"id":"org.example.dice","name":"Dice"},
            "worlds": {(name): "exact-game-plant-life"}
        });
        dir.write("app.json", &manifest.to_string());
        for host in NATIVE {
            let result = contract::compile_path_ported_for_target(&path, host);
            if name == "world" {
                let contract::PortCompiled::Ordinary(plan, map) = result.unwrap() else {
                    panic!("the app has no collection");
                };
                contract::check_plan_target(&plan, host, Some(&map), &path).unwrap();
                assert!(sources(&plan).contains(&exact_plan::PERMISSION_SEND));
            } else {
                let errors = result.err().expect("missing world");
                let [error] = errors.as_slice() else {
                    panic!("{errors:?}")
                };
                assert_eq!(error.id, "permission-target");
                assert_eq!(error.span.line, 6);
                assert!(error.message.contains("worlds"));
            }
        }
    }
}

#[test]
fn a_saved_plan_needs_a_game_manifest_to_ask_about_motion() {
    let path = Path::new("app.plan");
    let (plan, map) = contract::compile_path_source_mapped(Path::new("app.contract"), APP).unwrap();
    for host in NATIVE {
        for source in [None, Some(&map)] {
            let result = contract::check_plan_target(&plan, host, source, path);
            assert!(
                result
                    .unwrap_err()
                    .iter()
                    .any(|e| e.id == "permission-target"),
                "{host}"
            );
        }
    }
}

#[test]
fn motion_checks_the_canvas_argument_even_when_the_key_names_another_canvas() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    dir.write("app.json", r#"{"app":{"id":"org.example.dice","name":"Dice"},"worlds":{"world":"exact-game-plant-life"}}"#);
    for (canvas, key) in [("world", "other"), ("other", "world")] {
        let send = format!(
            r#"requestPermission("accelerometer", "{canvas}") key=("accelerometer" + "{key}")"#
        );
        let app = APP
            .replace("shape string", "shape string parallel")
            .replace("world()", &format!("{canvas}()"))
            .replace(ASK, &send);
        std::fs::write(&path, app).unwrap();
        for host in NATIVE {
            let result = contract::compile_path_ported_for_target(&path, host);
            if canvas == "world" {
                result.unwrap();
            } else {
                assert_eq!(
                    result.err().expect("missing game")[0].id,
                    "permission-target"
                );
            }
        }
    }
}
