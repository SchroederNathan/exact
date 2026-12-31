//! Apps with a property that only the Android host reads, or that Apple hosts refuse.

pub fn products() -> [(&'static str, exact_plan::Plan); 5] {
    let input = r#"input bind=draft aria-label="Address" -exact-text-axis="vertical" field-sizing="content""#;
    [
        ("vertical", String::new(), input.to_owned()),
        (
            "vertical-branch",
            "  state open = true\n  action toggle:\n    open = !open\n".into(),
            format!("button \"Toggle\" press=toggle\n      if open:\n        {input}"),
        ),
        (
            "underline-offset",
            "  state n = 0\n  state far = \"0.5em\"\n  state wide = \"max(1vw, 2px)\"\n  action change:\n    far = far == \"0.5em\" ? `${n}` : \"4vw\"\n    wide = \"min(-4px, 1vw)\"\n".into(),
            r#"button "Change" press=change testId="change"
      Line(at=far)
      text "Width" testId="width" text-decoration="underline" text-underline-offset=wide

component Line(at: string):
  view:
    text "Sale" testId="line" font-size=20 text-decoration="underline" text-underline-offset=at"#
                .to_owned(),
        ),
        (
            "versions",
            "  state wide = 100\n  action change:\n    wide = wide == 100 ? 99 : 100\n".into(),
            r#"button "Change" press=change testId="change"
      column width=wide:
        view -exact-view-that-fits="horizontal":
          view width=100 height=10 testId="full"
          view height=20 testId="short""#
                .to_owned(),
        ),
        (
            "window-requests",
            String::new(),
            r#"column screencapture="none" screenbrightness=1"#.to_owned(),
        ),
    ]
    .map(|(name, state, body)| {
        let source = format!(
            "component App:\n  state draft = \"\"\n{state}  view:\n    column:\n      {body}\n"
        );
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{source}: {e}"));
        (name, plan)
    })
}
