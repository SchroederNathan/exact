//! Every kind of window opens in the first of the person's languages that the app has.
use super::super::*;
use origin::tests::{channels, target, wait_for};

/// Tables in English, the base, and in German.
pub(in crate::desktop) const TABLES: &[(&str, &str)] = &[
    ("strings/en.json", r#"{"greeting":"Hello, {name}"}"#),
    ("strings/de.json", r#"{"greeting":"Hallo, {name}"}"#),
];

/// Run `check` for a person who prefers Japanese and then German. A process has one environment,
/// so the test at `path` runs again in a process of its own.
pub(in crate::desktop) fn abroad(path: &str, check: impl FnOnce()) {
    let languages = [("LANG", "ja_JP.UTF-8"), ("LANGUAGE", "ja_JP:de_AT")];
    let person = |test: &mut std::process::Command| {
        test.envs(languages);
    };
    alone(path, person, check);
}

/// Run `check` for a person in the United States, on a desktop of its own that has a clock format.
#[cfg(any(feature = "canvas-trial", feature = "wayland-desktop"))]
pub(in crate::desktop) fn at_a_desk(path: &str, check: impl FnOnce()) {
    let schemas = tempfile::tempdir().unwrap();
    let interface = r#"<schemalist>
  <enum id="Clock"><value nick="24h" value="0"/><value nick="12h" value="1"/></enum>
  <schema id="org.gnome.desktop.interface" path="/org/gnome/desktop/interface/">
    <key name="color-scheme" type="s"><default>'default'</default></key>
    <key name="font-name" type="s"><default>'Sans 10'</default></key>
    <key name="accent-color" type="s"><default>'blue'</default></key>
    <key name="clock-format" enum="Clock"><default>'24h'</default></key>
  </schema>
</schemalist>"#;
    std::fs::write(schemas.path().join("desk.gschema.xml"), interface).unwrap();
    let compiled = std::process::Command::new("glib-compile-schemas")
        .arg(schemas.path())
        .status();
    assert!(compiled.unwrap().success());
    let desk = |test: &mut std::process::Command| {
        test.env("GSETTINGS_SCHEMA_DIR", schemas.path())
            .env("GSETTINGS_BACKEND", "memory")
            .env("LANG", "en_US.UTF-8")
            .env_remove("LANGUAGE");
    };
    alone(path, desk, check);
}

/// Run the test at `path` again in a process of its own that has the environment of `person`.
pub(in crate::desktop) fn alone(
    path: &str,
    person: impl FnOnce(&mut std::process::Command),
    check: impl FnOnce(),
) {
    if std::env::var_os("EXACT_TEST_ABROAD").is_some() {
        return check();
    }
    let mut test = std::process::Command::new(std::env::current_exe().unwrap());
    test.args([&format!("desktop::{path}"), "--exact", "--nocapture"])
        .arg("--include-ignored")
        .env("EXACT_TEST_ABROAD", "")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env_remove("LC_TIME");
    person(&mut test);
    let output = test.output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    let failure = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}{failure}");
    assert!(said.contains("1 passed"), "{path} names no test: {said}");
}

/// Write an app and its tables, and compile it.
fn translated(root: &std::path::Path, files: &[(&str, &str)]) -> exact_plan::Plan {
    for (name, text) in files.iter().chain(TABLES) {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    contract::compile_path(&root.join("app.contract")).unwrap()
}

/// Open a window on `plan` and wait for the greeting in German.
#[cfg(feature = "script")]
fn greets<C: crate::Calls + 'static>(
    plan: exact_plan::Plan,
    catalogue: vector::Catalogue,
    open: impl FnOnce(&exact_plan::Plan) -> Result<C, String> + Send + 'static,
) {
    let work = worker::work::<false, _, ()>(plan, false, catalogue, |plan| {
        Ok((Default::default(), open(plan)?, ()))
    });
    let (channels, mut pages) = channels(LaunchUrl::default(), false);
    let input = channels.input.clone();
    let font = text::Font {
        row: 20.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: None,
    };
    let window = std::thread::spawn(move || work(font, channels));
    input.send(Action::Size(540, 480)).unwrap();
    let shown = wait_for(&input, &mut pages, |f| !f.controls.is_empty());
    assert!(target(&shown, "Hallo, Exact").is_some());
    input.send(Action::End).unwrap();
    window.join().unwrap().unwrap();
}

#[cfg(feature = "script")]
fn module(source: &str) -> Vec<u8> {
    let module = exact_js_ibex_compile::compile_module("app.ts", source);
    module.unwrap().bytes
}

#[test]
#[cfg(feature = "script")]
fn an_app_with_app_ts_opens_in_the_second_language() {
    let name = "language::tests::an_app_with_app_ts_opens_in_the_second_language";
    abroad(name, || {
        let root = tempfile::tempdir().unwrap();
        let page = r#"component App:
  resource size = twice(2) as shape number
  view:
    column:
      button t("greeting", name="Exact")
      text `${size}`
"#;
        let plan = translated(root.path(), &[("app.contract", page)]);
        let module = module("export const twice = (n) => 2 * n;");
        greets(
            plan,
            Default::default(),
            script::opener::<()>(Ok(root.path().into()), module),
        );
    });
}

#[test]
#[cfg(feature = "documents")]
fn a_document_library_opens_in_the_second_language() {
    let name = "language::tests::a_document_library_opens_in_the_second_language";
    abroad(name, || {
        let root = tempfile::tempdir().unwrap();
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/fieldbook");
        let files = [
            "app.json",
            "app.ts",
            "store.rs",
            "writing.ts",
            "app.contract",
        ];
        let mut files = files.map(|name| (name, std::fs::read_to_string(app.join(name)).unwrap()));
        let page = &mut files[4].1;
        let (before, view) = page.split_once("  view:\n").unwrap();
        let (outer, rest) = view.split_once(":\n").unwrap();
        let indent = " ".repeat(outer.len() - outer.trim_start().len() + 2);
        let greeting = r#"button t("greeting", name="Exact")"#;
        *page = format!("{before}  view:\n{outer}:\n{indent}{greeting}\n{rest}");
        let files = files.each_ref().map(|(name, text)| (*name, text.as_str()));
        let plan = translated(root.path(), &files);
        let binding = api::documents::read(root.path(), &plan).unwrap().unwrap();
        let module = module(files[3].1);
        let packaged = api::script::describe(root.path(), &plan, false, module.clone()).unwrap();
        let vectors = vector::decode(&packaged).unwrap();
        let library = root.path().join("library");
        greets(plan, vectors, |plan| {
            documents::opened(library, plan, module, binding)
        });
    });
}

#[test]
#[cfg(all(feature = "script", feature = "providers"))]
fn an_app_with_a_native_module_opens_in_the_second_language() {
    use crate::providers::{Context, Fields, Package, Service, Services, SessionGrants};
    use exact_module_schema::{local, Target};
    struct Meter;
    impl Service for Meter {
        fn invoke(
            &mut self,
            _: &Context,
            _: &str,
            _: &Fields,
        ) -> Result<serde_json::Value, String> {
            Err("unread".into())
        }
    }
    let name = "language::tests::an_app_with_a_native_module_opens_in_the_second_language";
    abroad(name, || {
        let root = tempfile::tempdir().unwrap();
        let app = r#"{"app":{"id":"test.meter","name":"Meter"},"packages":["local/meter"]}"#;
        let interface = "module:\n  async read() -> number\n";
        let page = r#"use read from "local/meter"
component App:
  mutation height as shape number
  action measure:
    send height = read()
  view:
    button t("greeting", name="Exact") press=measure
"#;
        let files = [
            ("app.json", app),
            ("app.contract", page),
            ("modules/meter/module.contract", interface),
            ("modules/meter/linux/lib.rs", "// boundary double"),
        ];
        let plan = translated(root.path(), &files);
        let schema = local::load(root.path(), "local/meter", Target::Linux).unwrap();
        let schema = serde_json::to_vec(&schema).unwrap();
        let package = Package::linked(&schema, || Box::new(Meter)).unwrap();
        let grants = SessionGrants::default();
        let calls = Services::start(&plan, vec![package], grants, None, Target::Linux);
        let calls = calls.unwrap();
        greets(plan, Default::default(), |_| Ok(calls));
    });
}

#[test]
fn a_locale_names_the_hours_that_are_not_its_own() {
    use language::Hours::{Twelve, TwentyFour};
    for (tag, twelve, day) in [
        ("en-US", "en-US", "en-US-u-hc-h23"),
        ("de-DE", "de-DE-u-hc-h12", "de-DE"),
        ("en-CA", "en-CA", "en-CA-u-hc-h23"),
        ("fr-CA", "fr-CA-u-hc-h12", "fr-CA"),
        ("sr-Latn-RS", "sr-Latn-RS-u-hc-h12", "sr-Latn-RS"),
        ("eo", "eo-u-hc-h12", "eo-u-hc-h23"),
        ("eo-a-US", "eo-a-US-u-hc-h12", "eo-a-US-u-hc-h23"),
        ("en-US-u-hc-h23", "en-US-u-hc-h23", "en-US-u-hc-h23"),
    ] {
        assert_eq!(Twelve.name(tag), twelve);
        assert_eq!(TwentyFour.name(tag), day);
    }
    // The locale of the messages stands in for a missing LC_TIME.
    assert_eq!(language::regional("de-DE", "", None), "de-DE");
}

/// The page settles, and so runs the press that waits, only when the tag changes.
#[test]
fn a_chosen_clock_settles_only_a_page_that_shows_it() {
    use language::Hours::{Twelve, TwentyFour};
    let name = "language::tests::a_chosen_clock_settles_only_a_page_that_shows_it";
    let person = |test: &mut std::process::Command| {
        test.env("LANG", "de_DE.UTF-8").env_remove("LANGUAGE");
    };
    alone(name, person, || {
        let opened = |clock: &str| {
            let source = format!(
                "component App:\n  resource clock = exactTime()\n  state n = 0\n  action add:\n    n = n + 1\n  view:\n    column:\n      text `${{clock.{clock}}}` testId=\"clock\"\n      button \"Add\" press=add testId=\"add\"\n"
            );
            let start = (1, "/", |engine: &mut exact_core_engine::CoreEngine| {
                language::tell(engine);
            });
            let mut host: crate::Host = crate::Host::start_measured(
                contract::compile(&source).unwrap(),
                start,
                (),
                (),
                (540, 480),
                api::desktop_links(),
                Box::new(crate::font::Measurer),
            )
            .unwrap();
            host.settle().unwrap();
            host.frame().unwrap();
            host
        };
        let settles = |host: &mut crate::Host, hours| {
            use exact_engine_api::{Engine, Event};
            let node = host.find("add").unwrap();
            host.engine.post(Event::Press { node });
            backend::Backend::follow_hours(host, hours).unwrap();
            let settled = host.engine.posted_len() == 0;
            host.settle().unwrap();
            host.frame().unwrap();
            settled
        };
        let mut plain = opened("seed");
        assert!(!settles(&mut plain, Some(Twelve)));
        let mut shown = opened("formatLocale");
        for (hours, settled, tag) in [
            (Some(TwentyFour), false, "de-DE"),
            (Some(Twelve), true, "de-DE-u-hc-h12"),
            (Some(Twelve), false, "de-DE-u-hc-h12"),
            (None, true, "de-DE"),
        ] {
            assert_eq!(settles(&mut shown, hours), settled, "{hours:?}");
            assert_eq!(shown.text("clock").as_deref(), Some(tag));
        }
    });
}

/// Open a window on the desktop that `system` reads, and run `check` on it.
pub(in crate::desktop) fn clock_window(
    system: impl FnOnce(Sender<Action>) -> appearance::System,
    check: impl FnOnce(&Sender<Action>, &mut origin::tests::Pages),
) {
    let root = tempfile::tempdir().unwrap();
    let page = r#"component App:
  resource clock = exactTime()
  state opened = formatTime(54000000, 0, "short")
  view:
    column:
      button formatTime(54000000, 0, "short")
      button clock.formatLocale
      button `Opened at ${opened}`
"#;
    std::fs::write(root.path().join("app.contract"), page).unwrap();
    let plan = translated(root.path(), &[]);
    let work =
        worker::work::<false, (), ()>(plan, false, Default::default(), |_| Ok(Default::default()));
    let (mut channels, mut pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    );
    let input = channels.input.clone();
    channels.seen.system = system(input.clone());
    let font = text::Font {
        row: 20.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: None,
    };
    let window = std::thread::spawn(move || work(font, channels));
    input.send(Action::Size(540, 480)).unwrap();
    check(&input, &mut pages);
    input.send(Action::End).unwrap();
    window.join().unwrap().unwrap();
}

#[test]
fn a_window_and_a_collection_follow_the_chosen_clock() {
    use language::Hours::{Twelve, TwentyFour};
    let name = "language::tests::a_window_and_a_collection_follow_the_chosen_clock";
    let person = |test: &mut std::process::Command| {
        test.env("LANG", "en_US.UTF-8").env_remove("LANGUAGE");
    };
    let desk = |hours| appearance::System {
        hours,
        ..Default::default()
    };
    let choose = |input: &Sender<Action>, hours| {
        input.send(Action::Appearance(desk(hours))).unwrap();
    };
    alone(name, person, || {
        clock_window(
            |_| desk(Some(TwentyFour)),
            |input, pages| {
                let first = shows(input, pages, ("15:00", "en-US-u-hc-h23"));
                assert!(target(&first, "Opened at 15:00").is_some());
                choose(input, Some(Twelve));
                shows(input, pages, ("3:00 PM", "en-US"));
            },
        );
        let root = tempfile::tempdir().unwrap();
        for (name, text) in TABLES {
            let path = root.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let notes = include_str!("../../../../apps/notes/fixtures/local/app.contract");
        let column = "    column gap=8:\n";
        let clock =
            "      button formatTime(54000000, 0, \"short\")\n      button wall.formatLocale\n";
        let source = notes
            .replacen(column, &format!("{column}{clock}"), 1)
            .replacen(
                "  epochAtZero: number,\n",
                "  epochAtZero: number,\n  formatLocale: string,\n",
                1,
            );
        origin::tests::device(
            root.path(),
            &source,
            LaunchUrl::default(),
            |input, pages| {
                shows(input, pages, ("3:00 PM", "en-US"));
                choose(input, Some(TwentyFour));
                shows(input, pages, ("15:00", "en-US-u-hc-h23"));
                choose(input, None);
                shows(input, pages, ("3:00 PM", "en-US"));
            },
        );
    });
}

/// Wait until the page shows `time` and `tag`.
#[track_caller]
pub(in crate::desktop) fn shows(
    input: &Sender<Action>,
    pages: &mut origin::tests::Pages,
    (time, tag): (&str, &str),
) -> Frame {
    let shown = wait_for(input, pages, |f| {
        target(f, time).is_some() && target(f, tag).is_some()
    });
    input.send(Action::Presented(shown.receipt.id)).unwrap();
    shown
}
