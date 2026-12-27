use super::*;

#[test]
fn each_entry_becomes_a_widget_of_the_bundle() {
    let row = |kind: String| {
        json!({"kind": kind, "component": "Card", "props": "Props", "refresh": "card",
            "families": ["systemSmall", "accessoryRectangular"], "preview": {}})
    };
    let mut rows: Vec<_> = (1..12).map(|i| row(format!("card-{i}"))).collect();
    rows[0]["title"] = r#"Say "hi" \(now)"#.into();
    let manifest = contract::Manifest {
        json: json!({"widgets": rows}),
        ..Default::default()
    };
    let widgets = manifest.widgets().unwrap();
    let swift = bundle(&widgets.iter().collect::<Vec<_>>());
    for part in [
        r#"StaticConfiguration(kind: "card-1", provider: WidgetProvider(kind: "card-1"))"#,
        r#".declared("Say \"hi\" \\(now)", "Card 1", [.systemSmall, .accessoryRectangular])"#,
        r#".declared("Card 11", "Card 11", "#,
        "private struct Group1: WidgetBundle {\n  var body: some Widget {\n    Widget10()\n  }\n}\n",
        "@main struct ExactWidgets: WidgetBundle {\n  var body: some Widget {\n    Group0().body\n    Group1().body\n  }\n}\n",
    ] {
        assert!(swift.contains(part), "{part}\n{swift}");
    }
}

/// Each view that the check admits, with what the extension draws of it.
const CARD: &str = r##"component Card
  props
    title: string
  view
    with style(color="light-dark(#112233, #445566)")
      column width="100%" height="100%" padding=8 gap=2 border="2px solid red" background-color="light-dark(white, black)" position="relative"
        view position="absolute" right=0 top=0 width=10 height=10 border-radius=5 background-color="#0000ff"
        text title role="heading" aria-level=2
        text "Seen" font-size=20 font-weight=700 title="A tooltip" color="-exact-secondary-label"
        text "Gone" display="none"
        text "Decoration" aria-hidden=true font-size=10 line-height=12px
        text "One two three four five six" width=60 font-size=10 line-height=12px
        row width=0
          text "One two" font-size=10 line-height=12px
        link "Open" href="/kettles/1?from=widget" font-size=10 line-height=12px
        row gap=4
          image "symbol:sf/train" width=20 height=10 color="#ff0000"
          image "assets/kettle.png" width=20 height=10 object-fit="cover" alt="A kettle"
          progress value=3 max=4 width=40
type CardProps = { title: string }
component App
  view
    text "App"
"##;

fn card() -> (tempfile::TempDir, Entries) {
    let app = tempfile::tempdir().unwrap();
    let manifest = json!({
        "app": {"id": "example.card", "name": "Card"},
        "widgets": [{"kind": "card", "families": ["systemSmall"], "component": "Card",
            "props": "CardProps", "refresh": "card", "preview": {"title": "Kettle"}}]
    });
    fs::write(app.path().join("app.contract"), CARD).unwrap();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let entries = entries(app.path(), &manifest).unwrap_or_else(|e| panic!("{e}"));
    (app, entries)
}

/// An update brings nothing of a widget (LLP 1126.000 D13).
#[test]
fn a_widget_has_another_digest_when_an_update_would_leave_it_behind() {
    let digest = |edit: (&str, &str)| {
        let app = tempfile::tempdir().unwrap();
        let contract = r#"type Props = { title: string }
type Entry = { date: number, props: Props }
type Time = { epochAtZero: number }
component App
  resource clock = exactTime() as shape Time
  resource other = exactTime() as shape Time
  derive card = [Entry(date=clock.epochAtZero, props=Props(title="Tea"))]
  view
    text `Kettle ${other.epochAtZero}`
component Card
  props
    title: string
  view
    text title font-size=20
"#;
        let manifest = json!({
            "app": {"id": "example.card", "name": "Card"},
            "widgets": [{"kind": "card", "title": "Tea", "families": ["systemSmall"],
                "component": "Card", "props": "Props", "refresh": "card",
                "preview": {"title": "Tea"}}]
        });
        for (name, text) in [
            ("app.contract", contract.to_owned()),
            ("app.json", manifest.to_string()),
        ] {
            fs::write(app.path().join(name), text.replace(edit.0, edit.1)).unwrap();
        }
        let manifest = contract::Manifest::read(app.path()).unwrap();
        let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
        let digests = digests(app.path(), &manifest, &plan).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(digests.len(), 1);
        digests[0].clone()
    };
    let installed = digest(("", ""));
    assert!(
        installed.starts_with("host.ios.v1.widget:card#"),
        "{installed}"
    );
    for edit in [
        // What only the app shows, and a value that the app computes.
        ("`Kettle ", "`The kettle is on "),
        ("props=Props(title=\"Tea\")", "props=Props(title=\"Milk\")"),
    ] {
        assert_eq!(digest(edit), installed, "{edit:?}");
    }
    for edit in [
        ("font-size=20", "font-size=24"),
        ("text title", "text `${title}!`"),
        (r#""title":"Tea""#, r#""title":"Milk""#),
        ("date=clock.", "date=other."),
    ] {
        assert_ne!(digest(edit), installed, "{edit:?}");
    }
}

#[test]
fn a_session_opens_the_packaged_plan() {
    let (_app, entries) = card();
    let entry = &entries["card"];
    assert!(exact_plan::Plan::decode(&entry.plan.encode()).is_err());
    exact_plan::Plan::decode(&plan(entry)).unwrap();
}

#[cfg(target_os = "macos")]
const PROBE: &str = r#"
import UIKit
@main struct Probe {
  static func main() {
    do {
      let plan = try Data(contentsOf: URL(fileURLWithPath: planPath))
      let size = CGSize(width: 140, height: 200)
      for item in try widgetFrame(plan: plan, size: size, body: 17, date: Date()) {
        let frame = item.frame
        var line = "\(Int(frame.minX)),\(Int(frame.minY)) \(Int(frame.width))x\(Int(frame.height))"
        if let paint = item.paint {
          line += " ground \(String(paint.background_light, radix: 16)) border \(paint.top)"
        }
        if let text = item.paragraph {
          let font = text.font
          let light = String(text.colour?.light ?? 0, radix: 16)
          line += " \(text.text) \(Int(font.size))/\(font.weight) \(light)"
        }
        if let link = item.link { line += " opens \(link)" }
        if let picture = item.picture {
          let light = String(picture.style?.light ?? 0, radix: 16)
          line += " \(picture.symbol ? "symbol" : "picture") \(picture.source) \(light)"
          line += " fit \(picture.style?.fit ?? 0) '\(item.name)'"
        }
        if let progress = item.progress { line += " done \(progress)" }
        print(line + (item.heading ? " heading" : "") + (item.hidden ? " hidden" : ""))
      }
    } catch {
      print("error: \(error)")
    }
  }
}
"#;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "daily: compiles the extension's Swift and lays a widget out on an iOS simulator"]
fn the_extension_lays_out_what_the_check_admits() {
    let (app, entries) = card();
    let work = app.path().join("out");
    let sdk = crate::run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let triple = "arm64-apple-ios17.0-simulator";
    let mut args = module(&work, &entries, "iphonesimulator", sdk.trim(), triple).unwrap();
    // The probe starts instead of the extension.
    let declared = work.join("Declared.swift");
    let swift = fs::read_to_string(&declared).unwrap();
    fs::write(&declared, swift.replace("@main ", "")).unwrap();
    let card = work.join("card.plan");
    fs::write(&card, plan(&entries["card"])).unwrap();
    let main = work.join("Probe.swift");
    fs::write(&main, format!("{PROBE}let planPath = {card:?}\n")).unwrap();
    let probe = work.join("Probe");
    args.push(main.display().to_string());
    args.push(session(true).unwrap().display().to_string());
    args.extend(strings(&["-emit-executable", "-o"]));
    args.push(probe.display().to_string());
    crate::run_swift(&args, &work).unwrap();
    let simulator = crate::simulator::Simulator::named_for_automation("widgets").unwrap();
    let output = simulator.run_probe(&probe).unwrap();
    let drawn = String::from_utf8_lossy(&output.stdout);
    let expected = "\
0,0 160x220 ground ffffffff border 2.0
10,10 140x28 Kettle 22/400 112233ff heading
10,40 140x23 Seen 20/700 3c3c4399
10,65 140x12 Decoration 10/0 112233ff hidden
10,79 60x36 One two three four five six 10/0 112233ff
10,117 0x24
10,117 20x24 One two 10/0 112233ff
10,143 140x12 opens exact3:///kettles/1?from=widget
10,143 140x12 Open 10/0 112233ff
148,2 10x10 ground ffff border 0.0
10,157 140x17
34,157 20x10 picture assets/kettle.png 0 fit 3 'A kettle'
58,157 40x17 done 0.75
10,157 20x10 symbol train ff0000ff fit 0 ''
";
    assert_eq!(drawn, expected, "{output:?}");
}
