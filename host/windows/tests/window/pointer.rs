use super::*;

#[test]
fn pointer_and_keyboard_reach_the_visible_controls() {
    let mut display = boot();
    let mut frames = Vec::new();
    let mut show = |frame: Frame, _| {
        frames.push(frame.clone());
        Ok(frame)
    };
    display.dispatch(Expose, &mut show).unwrap();
    let button = display.host.presented().unwrap().controls[0].rect;
    let (x, y) = (button.x + 8, button.y + 8);
    let targets = display.targets();
    let pressed = targets.capture(Down(x, y));
    let released = targets.capture(Up(x, y));
    display.deliver(pressed, &mut show).unwrap();
    display.deliver(released, &mut show).unwrap();
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
    let added = display.host.presented().unwrap().frame.clone();
    display
        .dispatch(Stroke("Enter", Held::default(), true), &mut show)
        .unwrap();
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
    display
        .dispatch(Stroke("Tab", Held::default(), false), &mut show)
        .unwrap();
    display
        .dispatch(Stroke("Enter", Held::default(), false), &mut show)
        .unwrap();
    assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
    display.dispatch(Resize((640, 300), 96), &mut show).unwrap();
    assert_eq!(frames.last().unwrap().width, 640);
    assert_ne!(frames[0], added);
}

#[test]
fn seeded_mouse_record_uses_the_release_in_layout_pixels_and_expires() {
    let source = r#"component App:
  state result = ""
  action choose(id: number, e: MouseEvent):
    result = `${id} ${e.clientX} ${e.clientY} ${e.shiftKey} ${e.ctrlKey} ${e.altKey} ${e.metaKey}`
  view:
    column:
      button "Open" height=48 press=choose(9)
      button "Disabled" disabled=true height=48 press=choose(2)
      text result testId="result"
"#;
    let mut app = Display::boot(contract::compile(source).unwrap(), (640, 480), 192).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Expose, show).unwrap();
    let rect = app.host.presented().unwrap().controls[0].rect;
    let (x, y) = (rect.x + 12, rect.y + 18);
    let down = Down(2 * x - 4, 2 * y);
    app.dispatch(down, show).unwrap();
    app.dispatch(Up(2 * x, 2 * y), show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} false false false false"))
    );
    let held = Held {
        shift: true,
        alt: true,
        ..Held::default()
    };
    let up = MouseUp(2 * x, 2 * y, held);
    let stale = app.targets().capture(up);
    app.dispatch(down, show).unwrap();
    app.dispatch(Cancel, show).unwrap();
    app.dispatch(up, show).unwrap();
    app.dispatch(down, show).unwrap();
    app.dispatch(MouseUp(2 * x, 2 * y + 96, held), show)
        .unwrap();
    app.dispatch(Down(2 * x, 2 * y + 96), show).unwrap();
    app.dispatch(MouseUp(2 * x, 2 * y + 96, held), show)
        .unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} false false false false"))
    );
    app.dispatch(down, show).unwrap();
    app.dispatch(up, show).unwrap();
    assert_eq!(
        app.host.text("result"),
        Some(format!("9 {x} {y} true false true false"))
    );
    app.dispatch(Stroke("Enter", Held::default(), false), show)
        .unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("9 0 0 false false false false")
    );

    app.dispatch(Resize((640, 480), 120), show).unwrap();
    app.dispatch(Down(10, 15), show).unwrap();
    app.deliver(stale, show).unwrap();
    let held = Held {
        control: true,
        meta: true,
        ..Held::default()
    };
    app.dispatch(MouseUp(15, 20, held), show).unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("9 0 0 false false false false")
    );
    app.dispatch(Down(10, 15), show).unwrap();
    app.dispatch(MouseUp(15, 20, held), show).unwrap();
    assert_eq!(
        app.host.text("result").as_deref(),
        Some("9 12 16 false true false true")
    );
}
