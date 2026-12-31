use crate::Host;

const PARTS: &str = r##"component App:
  state runs = 0
  action run:
    runs = runs + 1
  view:
    column testId="page" background-color="Canvas" border="1px solid":
      column testId="night" color-scheme="dark" accent-color="#123456" background-color="light-dark(#ffffff, #223344)":
        text "Link" testId="link" color="AccentColor"
        column testId="day" color-scheme="light" background-color="Canvas":
          text "Plain" testId="plain" color="light-dark(#102030, #fedcba)"
      button aria-label="Off" appearance="none" disabled=true:
        text "Off" testId="quiet" color="#102030"
      button testId="ground" press=run appearance="none" background-color="#102030":
        text "On" testId="on" color="#ffffff"
      link testId="ref" href="/other":
        text "Other" testId="other" color="#102030"
"##;

/// A reader that asks for one node after another gets what the walk over the page has.
#[test]
fn each_node_has_the_colours_of_its_own_scheme_and_accent() {
    use exact_scene::ColourRole::{AccentColor, Canvas, None as Own};
    let plan = contract::compile(PARTS).unwrap();
    let host: Host = Host::boot(plan, "/", (), (), (240, 96)).unwrap();
    let view = host.view();
    let each = host.palette().each(view.snapshot, view.companion);
    let shade = |name, role, own| {
        let palette = each(host.find(name).unwrap());
        palette.shade(role, own, |_| unreachable!())
    };
    let pair = [0x102030ff, 0xfedcbaff];
    assert_eq!(shade("page", Canvas, [0; 2]), 0xffffffff);
    assert_eq!(shade("night", Canvas, [0; 2]), 0x121212ff);
    assert_eq!(shade("link", AccentColor, [0; 2]), 0x123456ff);
    assert_eq!(shade("link", Own, pair), pair[1]);
    assert_eq!(shade("day", Canvas, [0; 2]), 0xffffffff);
    assert_eq!(shade("plain", Own, pair), pair[0]);
    assert_eq!(shade("page", Own, pair), pair[0]);
}

#[cfg(feature = "contrast")]
#[test]
fn high_contrast_replaces_the_platforms_colours_as_it_does_the_apps() {
    use super::*;
    use exact_scene::ColourRole::{LinkText, None as Own};
    let plan = contract::compile(PARTS).unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (240, 96)).unwrap();
    host.set_contrast(Some(Contrast {
        window: 0x000001ff,
        text: 0x000002ff,
        link: 0x000003ff,
        disabled: 0x000004ff,
        button: 0x000005ff,
        button_text: 0x000006ff,
        highlight: 0x000007ff,
        highlight_text: 0x000008ff,
    }));
    let view = host.view();
    let node = |name| host.find(name).unwrap();
    let page = host.palette().box_paint(view.snapshot, node("page"));
    let page = page.unwrap();
    assert_eq!(page.background_light, 0x000001ff);
    assert_eq!(page.top_light, 0x000002ff);
    let each = host.palette().each(view.snapshot, view.companion);
    let words = |name, role, own| each(node(name)).words(role, own);
    assert_eq!(words("plain", Own, [0x102030ff; 2]), 0x000002ff);
    assert_eq!(words("plain", LinkText, [0; 2]), 0x000003ff);
    assert_eq!(words("quiet", Own, [0x102030ff; 2]), 0x000004ff);
    assert_eq!(words("plain", Own, [0; 2]), 0);
    assert_eq!(words("on", Own, [0xffffffff; 2]), 0x000006ff);
    assert_eq!(words("other", Own, [0x102030ff; 2]), 0x000003ff);
    let ground = |name| each(node(name)).shade(Own, [0x102030ff; 2], |c| c.window);
    assert_eq!(["page", "ground"].map(ground), [0x000001ff, 0x000005ff]);
}

#[test]
fn controls_and_links_follow_the_desktop_accent() {
    use super::*;
    use exact_scene::ColourRole::LinkText;
    for (accent, mark) in [(0x0055ccff, 0xffffffff), (0xffcc00ff, 0x000000ff)] {
        let palette = Palette {
            default_accent: Some([accent; 2]),
            ..Default::default()
        };
        assert_eq!(palette.tone(Tone::Accent, [0; 2]), accent);
        assert_eq!(palette.tone(Tone::Mark, [0; 2]), mark);
        assert_eq!(palette.role(LinkText), Some(accent));
    }
}

#[cfg(feature = "toggles")]
#[test]
fn checked_controls_and_progress_paint_each_accent() {
    use super::*;
    let plan = contract::compile(
        r#"component App:
  view:
    column align-items="start":
      input type="checkbox" checked=true aria-label="Done" width=20 height=20
      input type="checkbox" switch checked=true aria-label="Sound" width=40 height=20
      progress value=0.5 aria-label="Load" width=100 height=20
      input type="radio" name="size" checked=true aria-label="Small" width=20 height=20
      input type="range" value=50 aria-label="Level" width=100 height=20
"#,
    )
    .unwrap();
    let host: Host = Host::boot(plan, "/", (), (), (100, 100)).unwrap();
    let view = host.view();
    for accent in [0x0055ccff, 0xffcc00ff] {
        let palette = Palette {
            default_accent: Some([accent; 2]),
            ..Default::default()
        };
        let frame = paint_static::<false>(
            &view,
            Default::default(),
            &Navigation::read(view.snapshot, view.companion, palette),
            palette,
            Vec::new(),
            None,
            None,
        )
        .frame;
        for y in [10, 30, 50, 70] {
            assert_eq!(frame.pixel(2, y), Some(accent.rotate_right(8)), "row {y}");
        }
        #[cfg(feature = "slider")]
        assert_eq!(frame.pixel(24, 90), Some(accent.rotate_right(8)));
    }
}

#[test]
fn a_design_accent_returns_under_auto_and_tints_links() {
    use super::*;
    use exact_scene::ColourRole::{AccentColorText, Link, LinkText};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(
        dir.path().join("app.forma"),
        "forma t\n\ntheme\n  AccentColor = #0055cc\n",
    )
    .unwrap();
    std::fs::write(
        &app,
        r##"component App:
  view:
    column:
      link "Help" href="https://example.org" testId="link"
      column accent-color="#ffcc00" testId="outer":
        column accent-color="auto" testId="inner":
          box width=20 height=10 testId="ink" background-color="AccentColorText"
"##,
    )
    .unwrap();
    let mut host: Host = Host::boot(
        contract::compile_path(&app).unwrap(),
        "/",
        (),
        (),
        (200, 100),
    )
    .unwrap();
    host.set_dark(true);
    #[cfg(feature = "contrast")]
    host.set_desktop(Desktop::Accent(Some(0x9141acff)));
    let at = |name| host.palette_at(host.find(name).unwrap());
    assert_eq!(at("outer").tone(Tone::Accent, [0; 2]), 0xffcc00ff);
    let ink = at("ink")
        .box_paint(host.view().snapshot, host.find("ink").unwrap())
        .unwrap();
    assert_eq!(ink.background_light, 0xffffffff);
    for name in ["link", "inner"] {
        let p = at(name);
        assert_eq!(p.tone(Tone::Accent, [0; 2]), 0x0055ccff);
        assert_eq!(p.role(AccentColorText), Some(0xffffffff));
        for role in [Link, LinkText] {
            assert_eq!(p.role(role), Some(0x0055ccff));
        }
    }
}
