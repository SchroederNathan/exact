//! An app whose page follows the dial of its design, and the page at one value of it.
use exact_plan::Plan;

fn compile(design: &str, colour: &str) -> Plan {
    let design = format!("forma dial\n{design}\ntheme\n  bg.page = oklch(0.6 0.12 {colour})\n");
    let slider = match design.contains("runtime") {
        true => r#"value=dial("hue") input=pick"#,
        false => "value=wanted input=pick",
    };
    let set = match design.contains("runtime") {
        true => r#"setDial("hue", value)"#,
        false => "wanted = value",
    };
    let source = format!(
        r#"component App:
  state wanted = 295
  action pick(value: number):
    {set}
  view:
    column width="100%" height="100%" background-color="bg.page":
      input type="range" min=0 max=360 step=1 {slider} aria-label="Hue" testId="hue" width=200 height=20
"#
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, source).unwrap();
    contract::compile_path(&app).unwrap()
}

pub fn app() -> Plan {
    let dial = "\ndials\n  hue: number = 295  in 0..360  step=1  runtime persist\n";
    compile(dial, "hue")
}

pub fn fixed(hue: u32) -> Plan {
    compile("", &hue.to_string())
}
