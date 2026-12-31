use super::*;
use exact_module_schema::local::variant::apply;
use serde_json::json;

fn app() -> Value {
    json!({
        "app": { "id": "com.example.notes", "name": "Notes" },
        "name": "Notes",
        "short_name": "Notes",
        "id": "com.example.notes",
        "icons": [{ "src": "assets/icon.png" }],
        "color_scheme_dark": { "background_color": "#000", "icons": [{ "src": "assets/night.png" }] },
        "env": ["API_URL", { "name": "TRACE", "launch": true }, "REGION"],
        "protocol_handlers": [
            { "protocol": "notes", "url": "/open?u=%s" },
            { "protocol": "mailto", "url": "/write?u=%s" }
        ],
        "host": {
            "ios": {
                "bundleId": "com.example.notes-ios",
                "icon": "art/Notes.icon",
                "appGroups": ["group.com.example.notes-ios.shared", "group.com.example.notesy"],
                "urlSchemes": ["com.googleusercontent.apps.12"]
            },
            "android": { "applicationId": "com.example.notes_android" }
        },
        "variants": {
            "dev": {
                "idSuffix": ".dev-1",
                "name": "Notes Dev",
                "icons": [{ "src": "assets/dev.png" }],
                "env": { "API_URL": "https://staging.example", "TRACE": "1" }
            },
            "beta": { "idSuffix": ".beta", "name": "Notes Beta" }
        }
    })
}

#[test]
fn a_variant_changes_the_identity_and_what_is_named_after_it() {
    let mut dev = app();
    apply(&mut dev, Some("dev")).unwrap();
    let mut expected = app();
    expected.as_object_mut().unwrap().remove("variants");
    for (at, value) in [
        ("/app/id", json!("com.example.notes.dev-1")),
        ("/id", json!("/com.example.notes?variant=dev")),
        ("/app/name", json!("Notes Dev")),
        ("/name", json!("Notes Dev")),
        ("/short_name", json!("Notes Dev")),
        ("/icons", json!([{ "src": "assets/dev.png" }])),
        ("/color_scheme_dark", json!({ "background_color": "#000" })),
        (
            "/env/0",
            json!({ "name": "API_URL", "value": "https://staging.example" }),
        ),
        (
            "/env/1",
            json!({ "name": "TRACE", "launch": true, "value": "1" }),
        ),
        ("/protocol_handlers/0/protocol", json!("notes.dev-1")),
        ("/host/ios/bundleId", json!("com.example.notes-ios.dev-1")),
        (
            "/host/ios/appGroups/0",
            json!("group.com.example.notes-ios.dev-1.shared"),
        ),
        (
            "/host/android/applicationId",
            json!("com.example.notes_android.dev_1"),
        ),
    ] {
        *expected.pointer_mut(at).unwrap() = value;
    }
    let ios = expected["host"]["ios"].as_object_mut().unwrap();
    ios.remove("icon");
    assert_eq!(dev, expected);
}

/// An absent `id` is the start URL (https://www.w3.org/TR/appmanifest/#id-member).
#[test]
fn the_web_id_of_a_variant_is_a_path_of_the_same_origin() {
    for (id, start, expected) in [
        (None, None, "/"),
        (None, Some("/"), "/"),
        (None, Some("/notes"), "/notes"),
        (None, Some("/?mode=app"), "/"),
        (Some(""), Some("/notes"), "/notes"),
        (Some("/notes"), Some("/"), "/notes"),
        (Some("/notes?from=https://a.example/b#top"), None, "/notes"),
        (Some("org.example.notes"), None, "/org.example.notes"),
        (Some("https://notes.example/app/?mode=app"), None, "/app/"),
        (Some("https://notes.example?mode=app"), None, "/"),
    ] {
        let mut json = json!({
            "app": { "id": "org.example.notes", "name": "Notes" },
            "variants": { "dev": { "idSuffix": ".dev", "name": "Notes Dev" } }
        });
        for (key, value) in [("id", id), ("start_url", start)] {
            if let Some(value) = value {
                json[key] = json!(value);
            }
        }
        apply(&mut json, Some("dev")).unwrap();
        assert_eq!(
            json["id"],
            format!("{expected}?variant=dev"),
            "{id:?} {start:?}"
        );
    }
}

#[test]
fn without_a_variant_the_app_is_as_if_it_declared_none() {
    let mut plain = app();
    let mut released = plain.clone();
    plain.as_object_mut().unwrap().remove("variants");
    apply(&mut released, None).unwrap();
    assert_eq!(released, plain);
    assert!(apply(&mut plain, Some("dev")).is_err());
}

#[test]
fn a_variant_that_the_app_does_not_declare_is_refused() {
    let refusal = apply(&mut app(), Some("staging")).unwrap_err();
    assert!(refusal.contains("no variant `staging`"), "{refusal}");
    assert!(refusal.contains("`beta`"), "{refusal}");
}

#[test]
fn only_the_listed_members_differ_and_no_two_builds_install_over_each_other() {
    let refused = |change: fn(&mut Value)| {
        let dir = tempfile::tempdir().unwrap();
        let mut json = app();
        change(&mut json);
        std::fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        let errors = crate::Manifest::read_diagnostics(dir.path()).err();
        let errors = errors.unwrap_or_default().into_iter();
        errors.map(|e| e.pointer).collect::<Vec<_>>()
    };
    assert_eq!(refused(|_| {}), [""; 0]);
    let cases: [(fn(&mut Value), &str); 13] = [
        (
            |v| v["app"]["name"] = json!("NotesDev"),
            "/variants/dev/name",
        ),
        (
            |v| {
                v["app"]["name"] = json!("A-B");
                v["variants"]["dev"]["name"] = json!("A/B");
            },
            "/variants/dev/name",
        ),
        (
            |v| v["variants"]["dev"]["grants"] = json!([]),
            "/variants/dev/grants",
        ),
        (
            |v| v["variants"]["dev"]["host"] = json!({ "android": {} }),
            "/variants/dev/host/android",
        ),
        (
            |v| v["variants"]["dev"]["idSuffix"] = json!("dev"),
            "/variants/dev/idSuffix",
        ),
        (
            |v| v["variants"]["beta"]["idSuffix"] = json!(".DEV-1"),
            "/variants/dev/idSuffix",
        ),
        (
            |v| v["variants"]["dev"]["idSuffix"] = json!(".Beta"),
            "/variants/dev/idSuffix",
        ),
        (
            |v| v["variants"]["beta"]["name"] = json!("notes"),
            "/variants/beta/name",
        ),
        (
            |v| {
                v["app"]["name"] = json!("Notebook");
                v["short_name"] = json!("Book");
                v["variants"]["beta"]["name"] = json!("Notes");
            },
            "/variants/beta/name",
        ),
        (
            // The label under an icon on iOS.
            |v| {
                v["short_name"] = json!("Book");
                v["variants"]["beta"]["name"] = json!("Book");
            },
            "/variants/beta/name",
        ),
        (
            |v| v["variants"]["beta"]["name"] = json!("\u{FEFF}Beta"),
            "/variants/beta/name",
        ),
        (
            |v| v["variants"]["dev"]["env"]["OTHER"] = json!("x"),
            "/variants/dev/env/OTHER",
        ),
        (
            |v| v["variants"]["Dev"] = json!({ "idSuffix": ".d", "name": "D" }),
            "/variants/Dev",
        ),
    ];
    for (change, at) in cases {
        assert_eq!(refused(change), [at]);
    }
}

#[test]
fn a_scheme_that_ends_in_the_suffix_still_belongs_to_the_released_app() {
    let mut json = app();
    json["protocol_handlers"] = json!([
        {"protocol":"notes.dev-1", "url":"/open?u=%s"},
        {"protocol":"com.example.notes", "url":"/open?u=%s"}
    ]);
    let mut collision = json.clone();
    apply(&mut json, Some("dev")).unwrap();
    assert_eq!(
        json["protocol_handlers"][0]["protocol"],
        "notes.dev-1.dev-1"
    );
    assert_eq!(
        json["protocol_handlers"][1]["protocol"],
        "com.example.notes.dev-1"
    );
    collision["protocol_handlers"][1]["protocol"] = json!("notes");
    assert!(apply(&mut collision, Some("dev"))
        .unwrap_err()
        .contains("notes.dev-1"));
}
