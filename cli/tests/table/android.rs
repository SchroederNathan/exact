use super::{finding, finding_sites, run};

#[test]
fn android_check_locates_rotation_outside_the_canvas_presenter() {
    let source = br#"component App:
  state on = false
  state angle = "45deg"
  state distance = 1
  view:
    column:
      text "Turn" rotate="45deg"
      text "Reverse" rotate="0 0 -1 30deg"
      text "Turn" rotate=(on ? "180deg" : "0deg")
      text "Tilt" rotate=(on ? "x 30deg" : "0deg")
      input aria-label="Name" rotate=(on ? "45deg" : "none")
      text "Unbounded" rotate=angle
      text "Tilt" rotate="x 30deg"
      input aria-label="Title" rotate="45deg"
      column rotate=(on ? "90deg" : "none"):
        text "Child"
      text "Photo" rotate=(distance * 5)
      column rotate=(distance * 5):
        text "Child"
"#;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    for key in ["style.rotate", "style.rotate_axis"] {
        assert!(finding(&out, key).is_none(), "{:?}", out.findings);
    }
    for key in ["value.style.rotate", "value.style.rotate_axis"] {
        assert_eq!(
            finding_sites(&out, key),
            [10, 11, 12, 13, 14, 15, 18].map(|line| ("app.contract", line))
        );
        let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(
            hint.contains("z axis")
                && hint.contains("no children")
                && hint.contains("choose")
                && hint.contains("degrees"),
            "{hint}"
        );
    }
}

#[test]
fn android_checks_only_selected_module_manifests() {
    let mut files: [(&str, &[u8]); 5] = [
        (
            "app.json",
            br#"{"app":{"id":"example.recorder","name":"Recorder"},"packages":["local/recorder"]}"#,
        ),
        (
            "app.contract",
            br#"use start from "local/recorder"
component App:
  mutation started as shape string
  action record:
    send started = start()
  view:
    button "Record" press=record
"#,
        ),
        (
            "modules/recorder/module.contract",
            b"module:\n  present start() -> string\n",
        ),
        (
            "modules/recorder/android/Recorder.kt",
            b"package exact.local.recorder\n",
        ),
        (
            "modules/recorder/android/AndroidManifest.xml",
            br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
            <application><service android:name="example.RecorderService"/></application>
        </manifest>"#,
        ),
    ];
    for command in [
        "exact check android",
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let (out, _) = run(command, &files);
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        let message = &out.findings[0].message;
        for detail in [
            "local/recorder -> AndroidManifest.xml",
            "the service example.RecorderService in the module's package",
            "LLP 1172.008.003 D2–D3",
        ] {
            assert!(message.contains(detail), "{command}: {message}");
        }
    }
    let mut unused = files;
    unused[1].1 = b"component App:\n  view:\n    text \"Ready\"\n";
    let (out, _) = run("exact check android --strict", &unused);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);

    // A source check must also work on a machine without the packaging tools.
    files[4].1 = b"<manifest><application/></manifest>";
    let app = super::Scratch::new(&files);
    let check = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(&app.0)
        .env("PATH", &app.0)
        .args(["check", "android", "--strict"])
        .output()
        .unwrap();
    assert!(check.status.success(), "{check:?}");
}

#[test]
fn android_check_admits_a_declared_stream_but_not_beside_a_sign_in() {
    let contract = br#"source prices() -> string:
  url "https://example.test/prices"
component App:
  state log = ""
  resource event = prices() as shape string else empty()
  action record:
    log = log + event
  view:
    text log
"#;
    let check = |more: &str| {
        let manifest = format!(
            r#"{{"app":{{"id":"dev.exact.feed","name":"Feed"}}{more},"event_streams":{{"event":{{"on_event":"record"}}}}}}"#
        );
        let files: [(&str, &[u8]); 2] = [
            ("app.contract", contract),
            ("app.json", manifest.as_bytes()),
        ];
        run("exact check android", &files).0
    };
    let plain = check("");
    assert_eq!(plain.exit_code, 0, "{:?}", plain.findings);
    let account = check(r#","auth":{"scope":"signed-in"}"#);
    assert_eq!(account.exit_code, 1);
    let named = format!("{:?}", account.findings);
    assert!(
        named.contains("event_streams needs a standalone app"),
        "{named}"
    );
}

#[test]
fn android_check_admits_dialog_detents_and_refuses_non_dialog_targets() {
    let valid = br#"component App:
  state compact = false
  view:
    column:
      dialog id="sheet" aria-label="Sheet" closedby="any" navigationDetent=(compact ? "240" : "medium large") navigationGrabber=(compact ? "visible" : "auto"):
        text "Sheet"
"#;
    let (ok, _) = run(
        "exact check android app.contract",
        &[("app.contract", valid)],
    );
    assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);
    assert!(ok.findings.is_empty(), "{:?}", ok.findings);

    let non_dialog = br#"component App:
  view:
    column navigationDetent="medium large" navigationGrabber="hidden":
      text "Not a dialog"
"#;
    let (bad, _) = run(
        "exact check android app.contract",
        &[("app.contract", non_dialog)],
    );
    assert_ne!(bad.exit_code, 0, "{:?}", bad.findings);
    for key in ["prop.navigationDetent", "prop.navigationGrabber"] {
        assert!(
            finding(&bad, key).is_some(),
            "missing {key}: {:?}",
            bad.findings
        );
    }
}

const ROUTED: &str = r#"routes nav:
  home "/" render=build:
    sheet "/sheet" modal render=build
  notfound render=build
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          text e.name
"#;

pub(super) fn run_app(command: &str, source: &str) -> exact_op::Envelope {
    run(
        command,
        &[
            ("app.contract", source.as_bytes()),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.test","name":"Test"}}"#,
            ),
        ],
    )
    .0
}

#[test]
fn android_accepts_sliders_and_a_label_around_one() {
    let source = r#"component App:
  state level = 3
  action update(value: number):
    level = value
  view:
    column:
      text `Level ${level}`
      input type="range" min=0 max=10 step=1 value=level input=update aria-label="Level"
      label:
        text "Other level"
        input type="range" bind=level
"#;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
        "exact check ios",
        "exact check web",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn android_locates_radio_inputs_and_accepts_the_choices_it_can_show() {
    let source = r#"component App:
  state size = "s"
  state many = false
  action pick(value: string):
    size = value
  view:
    column:
      text size
      input type="radio" value="s" checked=(size == "s") change=pick aria-label="Small"
      if many:
        input type="radio" value="l" change=pick aria-label="Large"
"#;
    let (shown, _) = source.split_once("      input").unwrap();
    let choices = r#"      select value=size change=pick aria-label="Size":
        option "Small" value="s"
      row role="radiogroup" aria-label="Size":
        button "Small" role="radio" aria-checked=(size == "s") press=pick("s")
      input type="checkbox" checked=many aria-label="Many"
"#;
    let key = "host.android.unpresented-control.radio";
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 9), ("app.contract", 11)]
        );
        let issue = finding(&out, key).unwrap();
        assert!(issue.expected.as_deref().unwrap().contains("select"));
        let fixed = run_app(command, &(shown.to_owned() + choices));
        assert_eq!(fixed.exit_code, 0, "{command}: {:?}", fixed.findings);
    }
}

#[test]
fn android_locates_each_input_type_it_cannot_draw() {
    let types = ["color", "month", "week"];
    let app = |types: &[&str]| {
        let mut app = String::from(
            "component App:\n  state v = \"\"\n  action edit(text: string):\n    v = text\n  view:\n    column:\n",
        );
        for ty in types {
            app += &format!("      input type=\"{ty}\" value=v change=edit aria-label=\"Value\"\n");
        }
        app
    };
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, &app(&types));
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        for (i, ty) in types.iter().enumerate() {
            let key = format!("host.android.unpresented-control.{ty}");
            assert_eq!(finding_sites(&out, &key), [("app.contract", 7 + i)]);
        }
        let drawn = run_app(
            command,
            &app(&["date", "time", "datetime-local", "text", "number"]),
        );
        assert_eq!(drawn.exit_code, 0, "{command}: {:?}", drawn.findings);
    }
}

#[test]
fn android_takes_both_refresh_attributes() {
    let source = r#"component App:
  state loading = false
  action reload:
    loading = true
  view:
    column:
      list refresh=reload refreshing=loading height=200:
        text "Deck 1"
      scroll refreshing=true height=200:
        text "Deck 2"
"#;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn route_detent_refusal_gives_a_working_android_repair() {
    let attr = r#"navigationDetent="medium large" "#;
    let source = ROUTED.replace("column ", &format!("column {attr}"));
    let key = "prop.navigationDetent";
    let bad = run_app("exact check android", &source);
    assert_eq!(bad.exit_code, 1);
    assert_eq!(finding_sites(&bad, key), [("app.contract", 9)]);
    let issue = finding(&bad, key).unwrap();
    let hint = issue.expected.as_deref().unwrap();
    assert!(
        hint.contains("Remove `navigationDetent`") && hint.contains("`detents="),
        "{hint}"
    );
    assert!(!issue.message.contains("`detents`"), "{}", issue.message);

    let fixed = source.replace(attr, "");
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let ok = run_app(command, &fixed);
        assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);
        assert!(ok.findings.is_empty(), "{:?}", ok.findings);
    }
    let ios = run_app("exact check ios", &source);
    assert!(finding(&ios, key)
        .unwrap()
        .message
        .contains("declare `detents`"));
    assert!(run_app("exact check web", &source).findings.is_empty());
}

#[test]
fn route_detents_are_clean_on_every_host() {
    let source = ROUTED.replace("modal", r#"modal detents="medium large""#);
    let shared = source.replace("modal", r#"modal android.detents="50%,large""#);
    for source in [&source, &shared] {
        for command in [
            "exact check android",
            "exact build android --profile app-drop --plan --strict",
            "exact check ios",
            "exact check web",
        ] {
            let run = run_app(command, source);
            assert_eq!(run.exit_code, 0, "{command}: {:?}", run.findings);
            assert!(run.findings.is_empty(), "{command}: {:?}", run.findings);
        }
    }
}

#[test]
fn check_and_build_locate_unplayed_transitions() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  action fit(cw: number, ch: number, w: number, h: number):
    on = false
  action place(x: number, y: number, s: number, vx: number, vy: number, vs: number):
    on = false
  view:
    column:
      button "Flip" press=flip
      view gesture="pan" translate=(on ? "240px 0px" : "0px 0px") transition="translate 3000ms linear"
      view gesture="pan" opacity=(on ? 0.1 : 1) transition="opacity 3000ms linear"
      view scale=1.25 transition="scale 150ms ease"
      view gesture="pan" transition="scale 150ms ease, opacity 1s linear"
      view gesture="pan" rotate=(on ? "180deg" : "0deg") transition="rotate 200ms ease"
      view transform-origin="top left" scale=(on ? 1.2 : 1) transition="translate 300ms"
      view transform-origin="left top" scale=1.25 transition="scale 200ms, translate 300ms"
      view:
        view id="photo" transition="translate 1s, scale 1s, rotate 1s, opacity 1s":
          view transformDragFor="photo" transformgeometry=fit transformrelease=place
"##;
    let files = [("app.contract", source.as_bytes())];
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let (out, _) = run(command, &files);
        assert_eq!(out.exit_code, 1, "{command}");
        let check = |key, lines: &[usize], attr, fix: &str| {
            let sites = finding_sites(&out, key);
            assert_eq!(
                sites.iter().map(|s| s.1).collect::<Vec<_>>(),
                lines,
                "{key}"
            );
            let issue = finding(&out, key).unwrap();
            let range = issue.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], attr);
            assert!(issue.expected.as_deref().unwrap().contains(fix));
        };
        check(
            "host.android.transition.translate",
            &[17, 18],
            "transition",
            "translate",
        );
        check(
            "host.android.transition.opacity",
            &[13, 15, 20],
            "transition",
            "opacity",
        );
        check(
            "host.android.transition.rotate",
            &[20],
            "transition",
            "rotate",
        );
    }
    let (ios, _) = run("exact check ios", &files);
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
}

#[test]
fn immediate_changes_and_played_timings_pass() {
    let source = br##"component App:
  state on = false
  view:
    column:
      view translate=(on ? "240px 0px" : "0px 0px") opacity=(on ? 0.1 : 1)
      view translate=(on ? "50% 0px" : "0px 0px") opacity=(on ? 0.1 : 1) transition="opacity 1s, translate -exact-spring()"
      view scale=1.25 transition="scale 150ms ease" -exact-layout-transition="200ms linear"
      view transition="opacity 1s, opacity 0s, translate 0s"
      view gesture="pan" translate=(on ? "9px 0px" : "0px 0px") scale=(on ? 2 : 1) rotate=(on ? "9deg" : "0deg") transition="translate 1s, scale 1s, rotate 1s, opacity 0s"
      text "Turn" rotate=(on ? "180deg" : "0deg") transition="rotate 200ms ease"
      text "Spin" rotate=(on ? "360deg" : "0deg") scale=(on ? 1.2 : 1) transition="scale 1s, rotate -exact-spring()"
      view transition="none" border-style=(on ? "solid" : "none") border-color="#ffffff"
      view border-width=3 border-style="dashed" border-color="#ffffff"
      view border-top-style=(on ? "dotted" : "solid") border-top-color="#ffffff"
"##;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn android_and_preview_admit_open_url_without_a_reply() {
    let check = |host: &str, args: &str, manifest: &[u8]| {
        let source = format!(
            "component App:\n  action go:\n    openURL(\"https://example.org\")\n    openURL({args})\n  view:\n    button id=\"status\" press=go:\n      text \"Settings\"\n"
        );
        run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes()), ("app.json", manifest)],
        )
        .0
    };
    let app = br#"{"app":{"id":"org.exact.settings","name":"Settings"}}"#;
    for host in ["android", "--strict"] {
        let open = check(host, "\"app-settings:\"", app);
        assert_eq!(open.verdict, super::Verdict::Pass, "{:?}", open.findings);
        let reply = check(host, "\"https://example.com\", \"status\"", app);
        let key = "command.openURL.reply";
        assert_eq!(finding_sites(&reply, key), [("app.contract", 4)]);
        assert!(
            finding(&reply, key)
                .and_then(|d| d.expected.as_deref())
                .is_some_and(|hint| hint.contains("Call openURL(url)")),
            "{:?}",
            reply.findings
        );
    }
    let world = check(
        "android",
        "\"app-settings:\"",
        br#"{"app":{"id":"org.exact.game","name":"Game"},"worlds":{"world":"game"}}"#,
    );
    assert!(
        finding(&world, "command.openURL").is_some(),
        "{:?}",
        world.findings
    );
    // The build looks the package up before it compiles anything.
    let missing = "\"game\" was not found in app Cargo.toml";
    assert!(world.findings.iter().any(|f| f.message.contains(missing)));
}

#[test]
fn android_accepts_an_http_import_through_a_package() {
    let source = br#"component App:
  mutation saved as shape string
  action persist:
    send saved = save()
  view:
    button "Save" press=persist
"#;
    let files: super::Files = &[
        ("app.contract", source),
        (
            "app.ts",
            br#"import { fetch } from "save";
export const grants = "net.fetch https://api.example.test";
export function save() { return fetch("https://api.example.test", "POST"); }"#,
        ),
        (
            "node_modules/save/package.json",
            br#"{"name":"save","exports":"./index.ts"}"#,
        ),
        (
            "node_modules/save/index.ts",
            br#"export { fetch } from "exact:http";"#,
        ),
    ];
    let (out, _) = run("exact check android", files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn check_accepts_initial_end_only_on_the_standalone_host() {
    let source =
        include_bytes!("../../../android/hybrid/tests/fixtures/list-placement/app.contract");
    let (checked, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(checked.exit_code, 0, "{:?}", checked.findings);
    let origin = include_str!("../../../contract/corpus/origin-collection.contract")
        .replace("virtualized=true", "virtualized=true scroll-start=\"end\"");
    let (refused, _) = run(
        "exact check android",
        &[("app.contract", origin.as_bytes())],
    );
    assert!(
        refused.exit_code != 0
            && refused
                .findings
                .iter()
                .any(|d| d.message.contains("lower-collection-port")),
        "{:?}",
        refused.findings
    );
}

#[test]
fn show_modal_needs_a_dialog_even_beside_a_valid_panel_opener() {
    for role in ["", r#" role="dialog""#] {
        let app = format!(
            r#"component App
  action open
    showModal("m")
  view
    column
      button "Open" press=open
      button "Panel" popovertarget="m"
      column id="m" popover="auto"{role} aria-label="Choices"
        text "Item"
"#
        );
        for host in ["android", "ios", "macos"] {
            let (out, _) = run(
                &format!("exact check {host}"),
                &[("app.contract", app.as_bytes())],
            );
            let key = "command.showModal.target";
            assert_eq!(
                finding_sites(&out, key),
                [("app.contract", 8)],
                "{host} {role}: {:?}",
                out.findings
            );
            assert!(finding(&out, key)
                .unwrap()
                .expected
                .as_deref()
                .unwrap()
                .contains("dialog"));
        }
    }
}

#[test]
fn inactive_dialog_cannot_mask_an_ordinary_popover() {
    let source = br#"component App:
  action go:
    showModal("m")
  state show = false
  view:
    main:
      button "Go" press=go
      if show:
        dialog id="m":
          text "Dialog"
      else:
        column id="m" popover="auto":
          text "X"
"#;
    for host in ["android", "macos", "ios"] {
        let (out, _) = run(&format!("exact check {host}"), &[("app.contract", source)]);
        assert_eq!(
            finding_sites(&out, "command.showModal.target"),
            [("app.contract", 12)],
            "{host}"
        );
    }
}

#[test]
fn android_paint_diagnostics_point_to_the_literal_and_leave_open_values_to_the_reader() {
    for (property, fix, expected) in [
        ("border-width", "0.5px", "border-width=0.5"),
        ("z-index", "1", "integer"),
    ] {
        let source = |value: &str| {
            format!("component App:\n  state n = 1\n  view:\n    view {property}={value}\n")
        };
        for value in [r#""0.5""#, r#"(n == 1 ? "0.5" : "0")"#] {
            let source = source(value);
            let out = run_app("exact check android", &source);
            let issue = finding(&out, "[lower-attr-value]").unwrap();
            let range = issue.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], r#""0.5""#);
            assert!(issue.message.contains(expected), "{}", issue.message);
            let repaired = source.replace("0.5", fix);
            let ok = run_app("exact check android", &repaired);
            assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);
        }
        let open = if property == "z-index" {
            "`${n}`"
        } else {
            "`0.${n}`"
        };
        let open = run_app("exact check android", &source(open));
        assert_eq!(open.exit_code, 0, "{:?}", open.findings);
    }
}

#[test]
fn android_check_and_build_admit_field_caret_colours() {
    let source = r##"component App:
  view:
    column caret-color="light-dark(#123456, #abcdef)":
      input aria-label="Name"
      textarea aria-label="Body" caret-color="transparent"
      input aria-label="City" caret-color="-exact-platform-color(ios systemMintColor, #123456)"
"##;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn android_checks_the_initial_colour_field_of_a_record() {
    let source = r#"type Palette = { ink: string, title: string }
component App:
  state palette = Palette(ink="bad-ink", title="Not a colour")
  view:
    input aria-label=palette.title caret-color=palette.ink
"#;
    let out = run_app("exact check android", source);
    assert_eq!(
        finding_sites(&out, "host.android.initial-colour"),
        [("app.contract", 5)]
    );
    let fixed = source.replace("bad-ink", "#123456");
    assert_eq!(run_app("exact check android", &fixed).exit_code, 0);
}

#[test]
fn android_checks_system_colours_in_caret_color_and_reads_open_values() {
    let app = |theme: &str, caret: &str| {
        format!(
            r##"{theme}component App:
  state ink = "#abc"
  action set(next: string):
    ink = next
  view:
    column accent-color="#a92d21":
      input aria-label="Name" value=ink change=set caret-color={caret}
"##
        )
    };
    let role = "theme:\n  brand = \"AccentColor\"\n\n";
    let fixed = "theme:\n  AccentColor = \"#a92d21\"\n\n";
    let kept = r#"  let colour = next == "auto" ? "auto" : "AccentColor"
    ink = colour"#;
    let choose = "fn choose(s: string, other: string) -> string = s == \"\" ? other : s\n\n";
    let press = "      button press=set(\"AccentColor\"):\n        text \"Tint\"\n";
    let canvas = "theme:\n  CanvasText = \"#a92d21\"\n\n";
    let alias = "theme:\n  brand = \"AccentColor\"\n  AccentColor = \"#a92d21\"\n\n";
    let settled =
        app(fixed, "tint").replace("  action", "  derive tint = \"accentcolor\"\n  action");
    // Product themes still require fixed tokens, even on a field with a role-aware caret.
    let contextual = run_app("exact check android", &app(role, r#""brand""#));
    assert!(finding(&contextual, "theme.contextual").is_some());
    let admitted = [
        settled,
        app(choose, r#"(choose(ink, "AccentColor"))"#),
        app(canvas, "ink").replace("#abc", "canvastext"),
        app("", "ink").replace("      input", &format!("{press}      input")),
        app("", r#""AccentColor""#),
        app("", r#"(ink == "" ? "auto" : "CanvasText")"#),
        app("", r#"(ink == "" ? "AccentColor" : ink)"#),
        app("", r#"(ink == "" ? none : "AccentColor")"#),
        app("", "ink").replace("\"#abc\"", "\"AccentColor\""),
        app("", "ink").replace("= next", r#"= next == "auto" ? "auto" : "AccentColor""#),
        app("", "ink").replace("  ink = next", kept),
        app(fixed, "ink").replace("#abc", "accentcolor"),
        app("", "ink"),
        app(fixed, r#""AccentColor""#),
        app(alias, "ink").replace("#abc", "brand"),
        app("", "ink").replace("= next", r##"= next == "AccentColor" ? "#a92d21" : next"##),
    ];
    for source in admitted {
        let out = run_app("exact check android", &source);
        assert_eq!(out.exit_code, 0, "{source}: {:?}", out.findings);
    }
}

#[test]
fn native_checks_explain_how_to_float_a_video_or_omit_it() {
    let source = r#"component App:
  state status = "Inline"
  action start:
    requestPictureInPicture("clip")
  action stop:
    exitPictureInPicture()
  action entered:
    status = "Floating"
  action left:
    status = "Inline"
  action refused(reason: string):
    status = reason
  view:
    column:
      video "/clip.mp4" id="clip" playsinline=true enterpictureinpicture=entered leavepictureinpicture=left pictureinpictureerror=refused
      button "Start" press=start
      button "Stop" press=stop
      text status
"#;
    let floats = br#"{"app":{"id":"org.example.film","name":"Film"},"host":{"ios":{"backgroundModes":["audio"]}}}"#;
    let app: (&str, &[u8]) = ("app.contract", source.as_bytes());
    let (out, _) = run("exact check ios", &[app, ("app.json", floats)]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let (out, _) = run("exact check ios", &[app]);
    assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
    let error = finding(&out, "host.ios.backgroundModes").unwrap();
    assert!(error.message.contains(r#""backgroundModes": ["audio"]"#));
    let (out, _) = run("exact check macos", &[app]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    for host in ["android", "linux"] {
        let check = |src: &str| {
            run(
                &format!("exact check {host}"),
                &[("app.contract", src.as_bytes())],
            )
            .0
        };
        let out = check(source);
        if host == "linux" {
            assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
            let error = finding(&out, "node.video").unwrap();
            assert!(error.range.is_some() && error.expected.as_deref().unwrap().contains("Omit"));
            assert!(error.message.contains("requestPictureInPicture"));
            assert!(!error.message.contains('{'));
            let fixed = check("component App:\n  view:\n    text \"Film\"\n");
            assert_eq!(fixed.exit_code, 0, "{host}: {:?}", fixed.findings);
            continue;
        }
        for key in [
            "command.requestPictureInPicture",
            "command.exitPictureInPicture",
            "handlers.event.enterpictureinpicture",
            "handlers.event.leavepictureinpicture",
            "handlers.event.pictureinpictureerror",
        ] {
            let error = finding(&out, key).unwrap();
            assert!(
                error.range.is_some() && error.message.contains("inline"),
                "{host}: {error:?}"
            );
        }
        let fixed = check("component App:\n  view:\n    video \"/clip.mp4\" playsinline=true\n");
        assert_eq!(fixed.exit_code, 0, "{host}: {:?}", fixed.findings);
    }
}

#[test]
fn linux_reports_only_the_failed_admission_step_for_video() {
    let source = b"component App:\n  view:\n    video \"/clip.mp4\"\n";
    let manifest = br#"{"app":{"id":"org.Test.Movie","name":"Movie"}}"#;
    let (out, _) = run(
        "exact check linux",
        &[("app.contract", source), ("app.json", manifest)],
    );
    assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
    assert!(out.findings[0].message.contains("lowercase"));
    let (plain, _) = run("exact check linux", &[("app.contract", source)]);
    assert_eq!(plain.findings.len(), 1, "{:?}", plain.findings);
    assert!(finding(&plain, "node.video").unwrap().range.is_some());
    let mixed = br#"component App:
  view:
    column:
      audio "/song.mp3"
      video "/clip.mp4"
"#;
    let (out, _) = run("exact check linux", &[("app.contract", mixed)]);
    assert_eq!(finding_sites(&out, "node.video"), [("app.contract", 5)]);
}

#[test]
fn mobile_paragraphs_admit_text_runs_and_locate_a_non_text_arm() {
    let source = r#"component App:
  state names = ["Hel", "Bay"]
  state edited = true
  view:
    column:
      text line-clamp=2:
        for name in names key=name:
          text name href=("https://example.com/" + name)
        if edited:
          text "(edited)" font-weight=700
"#;
    let bad = format!(
        r#"{source}        else:
          image "https://example.com/icon.png" width=16 height=16
          image "https://example.com/flag.png" width=16 height=16
"#
    );
    for command in ["exact check ios", "exact check android"] {
        let check = |src: &str| run(command, &[("app.contract", src.as_bytes())]).0;
        let rejected = check(&bad);
        let key = "regions.container";
        assert_eq!(
            finding_sites(&rejected, key),
            [("app.contract", 12), ("app.contract", 13)]
        );
        let issue = finding(&rejected, key).unwrap();
        assert!(issue.message.contains("2 occurrences"), "{issue:?}");
        assert!(issue.message.contains("paragraph"));
        let accepted = check(source);
        assert_eq!(accepted.exit_code, 0, "{accepted:?}");
    }
}

#[test]
fn a_refused_paragraph_run_keeps_the_sibling_region_binding_error() {
    let source = br#"component App:
  state on = false
  view:
    column:
      text:
        if on:
          image "https://example.com/icon.png" width=16 height=16
      if on:
        text "Lake" filter=(on ? "none" : "blur(65px)")
"#;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(
        finding_sites(&out, "regions.container"),
        [("app.contract", 7)]
    );
    assert!(
        finding(&out, "regions.style-binding.computed").is_some(),
        "{out:?}"
    );
}

#[test]
fn a_filter_is_one_blur_on_a_picture() {
    let check = |command: &str, node: &str| {
        let source =
            format!("component App:\n  state on = false\n  state size = 4\n  view:\n    column:\n      {node}\n");
        run(command, &[("app.contract", source.as_bytes())]).0
    };
    let photo = r#"image "https://example.com/a.png" alt="A" width=40 height=40"#;
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let choice = format!(r#"{photo} filter=(on ? "none" : "blur(64px)")"#);
        let out = check(command, &choice);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        for node in [
            r#"text "Lake" filter="blur(4px)""#,
            r#"view width=40 height=40 filter="blur(4px)""#,
            r#"image "symbol:heart" alt="A" width=40 height=40 filter="blur(4px)""#,
            &format!(r#"{photo} filter="drop-shadow(0 1px 2px red)""#),
            &format!(r#"{photo} filter=(on ? "none" : "blur(65px)")"#),
            &format!(r#"{photo} filter=`blur(${{size}}px)`"#),
        ] {
            let out = check(command, node);
            assert_eq!(out.findings.len(), 1, "{node}: {:?}", out.findings);
            let key = if node.contains("filter=\"") {
                "value.style.filter"
            } else {
                "style-binding.computed"
            };
            assert_eq!(finding_sites(&out, key), [("app.contract", 6)], "{node}");
            let error = finding(&out, key).unwrap();
            assert!(error.message.contains("only on an `image`"), "{error:?}");
        }
    }
}

#[test]
fn android_checks_animation_strings_before_a_hidden_view_can_mount() {
    let source = r#"keyframes wiggle:
  from rotate="0deg"
  to rotate="10deg"

component App:
  state open = false
  state delay = 1200
  action show:
    open = true
  view:
    main:
      button "Show" press=show
      if open:
        view animation=VALUE
"#;
    let focus = source.replace("component App:", "type Page = { hasFocus: bool }\ncomponent App:\n  resource page = exactPage() as shape Page");
    for guard in ["page.hasFocus", "!page.hasFocus"] {
        let src = focus.replace("VALUE", &format!(r#"({guard} ? "wiggle 5s" : "none")"#));
        let out = run_app("exact check android", &src);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    }
    for parent in ["main:", "main opacity=(delay / 2000):"] {
        let source = source.replace("main:", parent);
        for command in [
            "exact check android",
            "exact build android --profile app-drop --plan",
        ] {
            for value in [
                "`wiggle 5s ${delay}ms infinite`",
                r#"(open ? `wiggle 5s ${delay}ms` : "none")"#,
            ] {
                let src = source.replace("VALUE", value);
                let out = run_app(command, &src);
                assert_eq!(out.exit_code, 1, "{command} {src}");
                let issue = finding(&out, "host.android.animation").unwrap();
                let site = issue.range.as_ref().unwrap();
                assert_eq!(&src[site.start..site.end], "animation");
                assert!(issue.expected.as_deref().unwrap().contains("literal"));
            }
            for value in [
                r#""wiggle 5s 1200ms infinite""#,
                r#"(open ? "wiggle 5s 1200ms infinite" : "wiggle 5s 1200ms infinite")"#,
                r#"(delay == 1200 ? "wiggle 5s 1200ms" : "none")"#,
            ] {
                let out = run_app(command, &source.replace("VALUE", value));
                assert_eq!(out.exit_code, 0, "{:?}", out.findings);
            }
        }
    }
}

#[test]
fn android_check_warns_about_each_keyboard_event_it_does_not_send() {
    let source = r#"component App:
  state last = ""
  action pressed(key: string):
    last = key
  action done:
    last = ""
  view:
    main keycapture=pressed:
      input keydown=pressed submit=done aria-label="Guess"
      button "Hold" press=done keyup=pressed
      column role="spinbutton" tabindex=0 keydown=pressed aria-label="Boxes" aria-valuenow="1"
      text last
"#;
    let warned = |command| {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        let read = |f: &exact_diag::Diagnostic| {
            assert_eq!(f.id, "check.warning", "{f:?}");
            let event = f.message.split('`').nth(1).unwrap().to_owned();
            (f.range.as_ref().unwrap().line, event)
        };
        out.findings.iter().map(read).collect::<Vec<_>>()
    };
    // The spinbutton takes keys, so the `keycapture` around it runs.
    let expected = [(9, "keydown"), (10, "keyup")];
    let expected = expected.map(|(line, event)| (line, event.to_owned()));
    assert_eq!(warned("exact check android"), expected);
    assert!(warned("exact check macos").is_empty());
}

#[test]
fn a_check_names_each_widget_attribute_that_its_screen_reader_does_not_get() {
    let source = r#"component App:
  view:
    column role="grid" aria-label="Month" aria-rowcount=6 aria-readonly=true:
      row role="row" aria-rowindex=2:
        text "4" role="gridcell"
"#;
    let warned = |target: &str| {
        let out = run_app(&format!("exact check {target}"), source);
        assert_eq!(out.exit_code, 0, "{target}: {:?}", out.findings);
        let about = |f: &&exact_diag::Diagnostic| f.message.contains("its screen reader");
        let read = |f: &exact_diag::Diagnostic| {
            assert_eq!(f.id, "check.warning", "{f:?}");
            assert!(f.message.contains("`aria-label`"), "{f:?}");
            let attribute = f.message.split('`').nth(1).unwrap().to_owned();
            (f.range.as_ref().unwrap().line, attribute)
        };
        out.findings
            .iter()
            .filter(about)
            .map(read)
            .collect::<Vec<_>>()
    };
    let named = |uses: &[(usize, &str)]| {
        Vec::from_iter(uses.iter().map(|(line, name)| (*line, name.to_string())))
    };
    let readonly = (3, "aria-readonly");
    let numbers = [(3, "aria-rowcount"), (4, "aria-rowindex")];
    let mut mac = warned("macos");
    mac.sort();
    assert_eq!(mac, named(&[readonly, numbers[0], numbers[1]]));
    assert_eq!(warned("android"), named(&[readonly]));
    assert_eq!(warned("linux"), named(&numbers));
}

#[test]
fn android_check_accepts_the_keys_of_a_canvas_and_of_what_is_around_it() {
    let warned = |tab: &str, action: &str| {
        let source = format!(
            r#"component App:
  state last = ""
  action pressed(key: string{action}
  action outer(key: string):
    last = key
  view:
    main keydown=outer keycapture=outer:
      canvas{tab} keydown=pressed aria-label="Terminal" height=60
      view{tab} keydown=pressed height=60:
        text last
"#
        );
        let out = run_app("exact check android", &source);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        let event = |f: &exact_diag::Diagnostic| f.message.split('`').nth(1).unwrap().to_owned();
        out.findings.iter().map(event).collect::<Vec<_>>()
    };
    let record = ", e: KeyboardEvent):\n    last = key";
    assert!(warned(" tabindex=0", record).is_empty());
    let stops = "):\n    stopPropagation()";
    assert!(warned(" tabindex=0", stops).is_empty());
    // An action that takes only the name keeps the key from `main`.
    assert_eq!(warned(" tabindex=0", "):\n    last = key"), ["keydown"]);
    // Nothing here can take the focus. The check names an event once.
    assert_eq!(warned("", record), ["keydown", "keycapture"]);
}

#[test]
fn android_check_names_a_keyboard_event_once_with_its_places() {
    let source = r#"component App:
  state code = ""
  action type(v: string):
    code = v
  action named(k: string):
    code = k
  view:
    column keyup=named:
      Field(name="One", value=code, type=type, named=named)
      Field(name="Two", value=code, type=type, named=named)
      input value=code input=type keydown=named aria-label="Place"
component Field(name: string, value: string, type: action(string), named: action(string)):
  view:
    input value=value input=type keydown=named aria-label=name
"#;
    let out = run_app("exact check android", source);
    let lines = |f: &exact_diag::Diagnostic| -> Vec<usize> {
        let places = f.range.iter().chain(f.related.iter().map(|loc| &loc.range));
        places.map(|range| range.line).collect()
    };
    let found: Vec<_> = out.findings.iter().map(lines).collect();
    // A component used twice is written in one place.
    assert_eq!(found, [vec![8], vec![11, 14]], "{:?}", out.findings);
}

#[test]
fn android_check_warns_about_each_animation_it_does_not_play_as_written() {
    let source = r#"keyframes pulse:
  from opacity=0.4 scale="0.5 1"
  to opacity=1

keyframes glow:
  to background-color="red"

component App:
  state busy = false
  action flip:
    busy = !busy
  view:
    main:
      button "Flip" press=flip
      text "Busy" animation=(busy ? "pulse 1s" : "none")
      text "Glow" animation="glow 1s, pulse 1s"
      box animation="pulse 1s" gesture="pan"
      box animation="pulse 1s"
      box animation="none" gesture="pan"
      if busy:
        text "Leaving" -exact-exit-animation="pulse 200ms"
        box -exact-exit-animation="pulse 200ms" gesture="pan"
        text "Red" -exact-exit-animation=(busy ? "glow 200ms" : "none")
"#;
    let warned = |command| {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        let lines = |f: &exact_diag::Diagnostic| {
            assert_eq!(f.id, "check.warning", "{f:?}");
            let places = f.range.iter().chain(f.related.iter().map(|loc| &loc.range));
            places.map(|range| range.line).collect::<Vec<_>>()
        };
        out.findings.iter().map(lines).collect::<Vec<_>>()
    };
    assert_eq!(warned("exact check android"), [vec![16, 23], vec![17]]);
    assert!(warned("exact check ios").is_empty());
}

#[test]
fn linux_locates_independent_refusals_beside_a_video() {
    let source = br#"component App:
  state draft = ""
  action done(value: string):
    draft = value
  action send:
    share(text="Hi")
  action full:
    requestFullscreen("player")
  view:
    column:
      video "/clip.mp4" id="player"
      input bind=draft compositionend=done aria-label="Draft"
      button "Send" press=send
      button "Full" press=full
"#;
    let (out, _) = run("exact check linux", &[("app.contract", source)]);
    assert_eq!(out.findings.len(), 4, "{:?}", out.findings);
    for (key, line) in [
        ("command.share", 6),
        ("command.requestFullscreen", 8),
        ("node.video", 11),
        ("handlers.event.compositionend", 12),
    ] {
        assert_eq!(finding_sites(&out, key), [("app.contract", line)]);
    }
}

#[test]
fn the_web_and_android_hear_a_snap_change_and_the_other_hosts_name_it() {
    let check = |host: &str, container: &str| {
        let source = format!(
            r#"component App:
  state current = ""
  action settled(e: SnapEvent):
    current = e.snapTargetInline?.id ?? ""
  view:
    column:
      text current
      {container} width="15rem" height=120 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" scrollsnapchange=settled:
        row gap=12:
          for name in ["A", "B"] key=name:
            column id=name width="9rem" flex-shrink=0 scroll-snap-align="center":
              text name
"#
        );
        run(
            &format!("exact check {host}"),
            &[
                (
                    "app.json",
                    br#"{"app":{"id":"example.shelf","name":"Shelf"}}"#,
                ),
                ("app.contract", source.as_bytes()),
            ],
        )
        .0
    };
    for host in ["web", "android"] {
        let out = check(host, "scroll");
        assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
    }
    for host in ["ios", "macos", "linux"] {
        let out = check(host, "scroll");
        let hint = finding(&out, "handlers.event.scrollsnapchange")
            .unwrap_or_else(|| panic!("{host}: {:?}", out.findings))
            .expected
            .as_deref()
            .unwrap();
        assert!(
            hint.contains("`scrollend`") && hint.contains("web and Android"),
            "{hint}"
        );
    }
    let column = check("android", "column");
    assert!(
        column
            .findings
            .iter()
            .any(|f| f.message.contains("[lower-attr-tag]")),
        "{:?}",
        column.findings
    );
}

#[test]
fn the_web_and_android_report_the_rows_that_show_and_the_other_hosts_name_what_they_have() {
    let source = br#"type Port = { visibleKeys: string[] }
type Seen = { scroll: Port? }
component App:
  state words = ["A", "B"]
  resource seen = exactGeometry("words", threshold=0.5) as shape Seen
  view:
    column:
      text (seen.scroll == none ? "none" : "rows") testId="seen"
      list id="words" virtualized=true height=120 estimated-item-height=40:
        for word in words key=word:
          text word
"#;
    let check = |host: &str| {
        let app = br#"{"app":{"id":"example.words","name":"Words"}}"#;
        run(
            &format!("exact check {host}"),
            &[("app.json", app), ("app.contract", source)],
        )
        .0
    };
    for host in ["web", "android"] {
        let out = check(host);
        assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
    }
    for host in ["ios", "macos", "linux"] {
        let out = check(host);
        let key = "resource.exactGeometry.visibleKeys";
        assert_eq!(finding_sites(&out, key), [("app.contract", 5)], "{host}");
        let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(
            hint.contains("web and Android")
                && hint.contains("`intersect`")
                && hint.contains("`firstVisibleKey`"),
            "{hint}"
        );
    }
    let out = run(
        "exact test app.test.contract",
        &[
            ("app.contract", source),
            (
                "app.test.contract",
                b"test \"No layout\":\n  expect text \"seen\" == \"none\"\n",
            ),
        ],
    )
    .0;
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

#[test]
fn only_android_wraps_an_input() {
    let app = br#"component App:
  state address = ""
  state applied = ""
  action apply:
    applied = address
  view:
    column:
      input bind=address -exact-text-axis="vertical" field-sizing="content" width="100%" max-height="5rem" enterkeyhint="done" submit=apply aria-label="Address"
      text applied
"#;
    for host in ["web", "android", "ios", "macos", "linux", "windows"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                ("app.json", include_bytes!("../../../apps/hello/app.json")),
            ],
        );
        assert_eq!(
            report.exit_code,
            i32::from(host != "android"),
            "{host} {report:?}"
        );
        let named = report.findings.iter().any(|d| {
            let message = d.message.to_lowercase();
            (message.contains("exact-text-axis") || message.contains("textaxis"))
                && message.contains("overflow-wrap=\"break-word\"")
        });
        assert_eq!(named, host != "android", "{host} {report:?}");
    }
}

#[test]
fn android_hears_a_drag_end_and_the_other_hosts_name_it() {
    let app = |container: &str| {
        format!(
            "component App:\n  state held = false\n  action drag:\n    held = true\n  view:\n    {container} height=300 scrolldragstart=drag scrolldragend=drag:\n      text \"Harbor\"\n"
        )
    };
    let list = app("list");
    let check = |host: &str, source: &str| {
        run(
            &format!("exact check {host}"),
            &[
                (
                    "app.json",
                    br#"{"app":{"id":"example.drags","name":"Drags"}}"#,
                ),
                ("app.contract", source.as_bytes()),
            ],
        )
        .0
    };
    let android = check("android", &list);
    assert!(android.findings.is_empty(), "{:?}", android.findings);
    let column = check("android", &app("column"));
    for event in ["scrolldragstart", "scrolldragend"] {
        assert!(
            finding(&column, &format!("handlers.{event}-target")).is_some(),
            "{:?}",
            column.findings
        );
    }
    let (start, end) = (
        "handlers.event.scrolldragstart",
        "handlers.event.scrolldragend",
    );
    assert!(finding(&check("ios", &list), start).is_none());
    for (host, keys) in [
        ("ios", &[end][..]),
        ("macos", &[start, end]),
        ("linux", &[start, end]),
    ] {
        let out = check(host, &list);
        for key in keys {
            let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
            assert!(
                hint.contains("`scrollend`") && hint.contains("Android"),
                "{hint}"
            );
        }
    }
    let web = check("web", &list);
    let text = format!("{:?}", web.findings);
    assert!(
        text.contains("`scrolldragstart`") && text.contains("Only Android"),
        "{text}"
    );
}

#[test]
fn linux_check_accepts_a_stopped_key_and_no_stopped_press() {
    for (handler, code) in [("keydown", 0), ("press", 1)] {
        let source = format!(
            r#"component App:
  state last = ""
  action stop:
    last = "x"
    stopPropagation()
  view:
    column:
      button "Go" {handler}=stop
      text last
"#
        );
        let source = match handler {
            "keydown" => source.replace("action stop:", "action stop(key: string):"),
            _ => source,
        };
        let out = run_app("exact check linux", &source);
        assert_eq!(out.exit_code, code, "{handler}: {:?}", out.findings);
    }
}

const COPY: &str = include_str!("../../../modules/packages/clipboard/tests/sensitive/app.contract");
const COPY_CONFIG: &[u8] =
    include_bytes!("../../../modules/packages/clipboard/tests/sensitive/app.json");

/// Runs a command on the app that copies HTML and a secret. Each finding must hold every part.
fn copies(op: &str, entry: &str, found: &[&[&str]]) {
    let files = [
        ("app.json", COPY_CONFIG),
        ("app.contract", entry.as_bytes()),
    ];
    let (out, _) = run(op, &files);
    assert_eq!(out.findings.len(), found.len(), "{op}: {:?}", out.findings);
    for (finding, parts) in out.findings.iter().zip(found) {
        let text = format!("{finding:?}");
        assert!(
            text.contains("contract-module-target-unsupported"),
            "{text}"
        );
        for part in *parts {
            assert!(text.contains(part), "{op}: {part} is not in {text}");
        }
    }
}

#[test]
fn each_host_refuses_the_clipboard_writes_that_it_lacks() {
    for op in [
        "exact check android",
        "exact check linux",
        "exact check web",
    ] {
        copies(op, COPY, &[]);
    }
    let html = "`writeHtml` from `@exact/clipboard` is not available on";
    for (host, instead) in [
        ("ios", "with `writeText`"),
        ("macos", "with `writeText`"),
        ("windows", "with `copyText`"),
    ] {
        copies(&format!("exact check {host}"), COPY, &[&[html, instead]]);
    }

    let text = r#"use writeText as put from "@exact/clipboard"
component App:
  state hide = true
  action copy:
    put(text="314159"OPTION)
  view:
    button "Copy" press=copy
"#;
    let secret = text.replace("OPTION", ", sensitive=hide");
    for host in ["android", "linux", "web"] {
        copies(&format!("exact check {host}"), &secret, &[]);
    }
    for host in ["android", "linux", "web"] {
        let invalid = secret.replace("sensitive=hide", "sensitive=123");
        let files = [
            ("app.json", COPY_CONFIG),
            ("app.contract", invalid.as_bytes()),
        ];
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert_ne!(out.exit_code, 0, "{host} accepted a number for sensitive");
    }
    let sensitive = "Remove `sensitive` from `writeText`";
    for host in ["ios", "macos"] {
        copies(
            &format!("exact check {host}"),
            &secret,
            &[&[sensitive, "works on Android"]],
        );
    }
    let marked = r#"    if page.platform == "android":
      put(text="314159", sensitive=true)
    else:
      put(text="314159")"#;
    let arms = text
        .replace(r#"    put(text="314159"OPTION)"#, marked)
        .replace("component App:", "type Page = { platform: string }\ncomponent App:\n  resource page = exactPage() as shape Page");
    for host in ["android", "ios", "macos"] {
        copies(&format!("exact check {host}"), &arms, &[]);
    }
    let expiring = text.replace("OPTION", ", expiresIn=60000");
    let expiry = "Remove `expiresIn` from `writeText`";
    for (host, why) in [
        (
            "android",
            "clears the clipboard by itself after about an hour",
        ),
        ("ios", "yet"),
        ("macos", "has no expiry"),
        ("linux", "has no expiry"),
        ("web", "has no expiry"),
    ] {
        copies(&format!("exact check {host}"), &expiring, &[&[expiry, why]]);
    }
    let markup = COPY.replace(r#", text="Total 42")"#, ", expiresIn=60000)");
    copies(
        "exact check android",
        &markup,
        &[&["Remove `expiresIn` from `writeHtml`"]],
    );
}

/// The host writes plain text without a linked provider, so its record holds the text alone.
#[test]
fn a_plain_copy_keeps_the_hosts_own_writer() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(dir.path().join("app.json"), COPY_CONFIG).unwrap();
    let plan = |options: &str, target: &str| {
        let source = r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one"OPTIONS)
  view:
    button "Copy" press=copy
"#;
        std::fs::write(&entry, source.replace("OPTIONS", options)).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, target).unwrap()
        else {
            panic!()
        };
        plan
    };
    let package = |plan: &exact_plan::Plan| plan.str(plan.modules[0].package).to_owned();
    let option = b"expiresIn";
    for target in ["android", "ios", "linux", "web"] {
        let plain = plan("", target);
        assert_eq!(package(&plain), "@exact/clipboard");
        assert!(!plain.encode().windows(option.len()).any(|w| w == option));
    }
    let secret = ", sensitive=true";
    assert_eq!(package(&plan(secret, "android")), "local/@exact/clipboard");
    assert_eq!(package(&plan(secret, "linux")), "@exact/clipboard");
}
