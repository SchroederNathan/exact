//! Boxes on their way to a new style, in a window whose clock the test steps.
use super::*;
use crate::desktop::motion::{player, Player};
use gtk4::{graphene::Point, PickFlags};

const CARD: &str = r##"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column width=400 height=300:
      column width=300 height=100 background-color="#eeeeee":
        button(testId="card", press=toggle, appearance="none", padding=0, width=100, height=40, opacity=(open ? 1 : 0), translate=(open ? "100px 50%" : "0 0"), scale=(open ? "2 1" : "1 1"), rotate=(open ? "90deg" : "0deg"), background-color=(open ? "#0000ff" : "#ff0000"), transition="all 9s, opacity 1s linear, translate 1s linear, scale 1s linear, rotate 1s linear, background-color 1s linear"):
          text "Card"
"##;

pub(super) fn boot(source: &str) -> Host<(), impl Http> {
    let plan = contract::compile(source).unwrap();
    Host::boot_product(plan, "/", (), (), (400, 300), api::desktop_links()).unwrap()
}

struct Stage {
    state: WindowState,
    player: Rc<Player>,
    frames: std::vec::IntoIter<Frame>,
    widget: Option<Widget>,
}

impl Stage {
    fn open(source: &str, id: &str, presses: usize, held: bool) -> Self {
        let host = boot(source);
        let target = super::target(&host, id);
        let press = super::target(&host, if source.contains("go\"") { "go" } else { id });
        let turns = (1..).flat_map(|n| [Action::Presented(n), Action::Press(press)]);
        let actions = turns.take(presses * 2).chain([Action::End]);
        let frames = replies_with::<true>(host, actions, Options::default());
        assert_eq!(frames.len(), presses + 1);
        let mut state = super::semantics::button_window(mpsc::channel().0);
        state.window.set_default_size(400, 300);
        let player = player(&state.window);
        player.held.set(held);
        state.motion = Some(Box::new(player.clone()));
        let mut stage = Self {
            state,
            player,
            frames: frames.into_iter(),
            widget: None,
        };
        stage.next();
        stage.widget = Some(stage.state.widgets[&target].widget.clone());
        stage.state.window.present();
        stage.wait();
        stage
    }

    fn next(&mut self) {
        let frame = self.frames.next().unwrap();
        self.state.present(frame).unwrap();
    }

    fn wait(&self) {
        composition::wait_for_editor_frame(&self.state.window);
    }

    fn at(&self, now: f64) {
        self.player.step(now);
        self.wait();
    }

    fn widget(&self) -> Widget {
        self.widget.clone().unwrap()
    }

    #[allow(deprecated)]
    fn ground(&self) -> Option<gsk::RenderNode> {
        let w = self.widget();
        let snapshot = gtk4::Snapshot::new();
        let (wide, high) = (w.width().into(), w.height().into());
        snapshot.render_background(&w.style_context(), 0., 0., wide, high);
        snapshot.to_node()
    }

    /// The opacity, the center in the page, the drawn length of the top edge and the fill.
    fn seen(&self) -> (f64, [f32; 2], f32, u32) {
        let w = self.widget();
        let (wide, high) = (w.width() as f32, w.height() as f32);
        let map = |x, y| {
            w.compute_point(&self.state.fixed, &Point::new(x, y))
                .unwrap()
        };
        let (a, b, center) = (map(0., 0.), map(wide, 0.), map(wide / 2., high / 2.));
        let fill = self
            .ground()
            .and_then(|n| n.downcast::<gsk::ColorNode>().ok())
            .map(|n| {
                let c = n.color();
                u32::from_be_bytes(
                    [c.red(), c.green(), c.blue(), c.alpha()].map(|v| (v * 255.).round() as u8),
                )
            });
        (
            w.opacity(),
            [center.x(), center.y()],
            (b.x() - a.x()).hypot(b.y() - a.y()),
            fill.unwrap_or(0),
        )
    }

    #[track_caller]
    fn expect(&self, (opacity, center, edge, fill): (f64, [f32; 2], f32, u32)) {
        let seen = self.seen();
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;
        assert!(
            near(seen.0 as f32, opacity as f32 + 0.)
                && (seen.0 - opacity).abs() < 0.01
                && near(seen.1[0], center[0])
                && near(seen.1[1], center[1])
                && near(seen.2, edge)
                && seen.3 == fill,
            "{seen:x?}, not {opacity} {center:?} {edge} {fill:x}"
        );
    }

    /// What a pointer at this place in the page would press.
    fn hits(&self, x: f64, y: f64) -> bool {
        let hit = self.state.fixed.pick(x, y, PickFlags::DEFAULT);
        hit.is_some_and(|w| w == self.widget() || w.is_ancestor(&self.widget()))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.state.window.destroy();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_transition_moves_a_box_and_its_press_together() {
    let mut stage = Stage::open(CARD, "card", 2, true);
    let start = (0., [50., 20.], 100., 0xff0000ff);
    stage.expect(start);
    assert!(stage.hits(5., 5.) && !stage.hits(150., 110.));
    let place = stage.state.fixed.child_transform(&stage.widget());
    stage.next();
    stage.wait();
    // The change waits for the first frame that shows it.
    stage.expect(start);
    stage.at(10.);
    stage.expect(start);
    stage.at(10.25);
    stage.expect((0.25, [75., 25.], 125., 0xbf0040ff));
    stage.at(10.5);
    let half = (0.5, [100., 30.], 150., 0x800080ff);
    stage.expect(half);
    // Halfway back it takes half the time, from where it is on screen.
    stage.next();
    stage.wait();
    stage.expect(half);
    stage.at(20.);
    stage.expect(half);
    stage.at(20.25);
    stage.expect((0.25, [75., 25.], 125., 0xbf0040ff));
    stage.at(20.5);
    stage.expect(start);
    assert_eq!(stage.player.step(20.5), None);
    assert_eq!(stage.state.fixed.child_transform(&stage.widget()), place);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_moved_box_takes_the_press_where_it_is_drawn() {
    let mut stage = Stage::open(CARD, "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.at(11.);
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
    // Turned upright and twice as long, it reaches past the box around it.
    assert!(stage.hits(150., 130.) && stage.hits(135., 5.));
    assert!(!stage.hits(5., 5.) && !stage.hits(125., 40.));
    // A new layout keeps it there.
    stage.state.fixed.queue_resize();
    stage.wait();
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
}

const KEYFRAMES: &str = r##"keyframes turn:
  from rotate="0deg" scale=1 translate="0 0" opacity=0 background-color="#000000"
  to rotate="180deg" scale="1.5 0.5" translate="10px 50%" opacity=1 background-color="#ffffff"

component App:
  state busy = true
  action stop:
    busy = !busy
  view:
    column width=400 height=300:
      button "Stop" testId="go" press=stop width=80 height=40
      box testId="spinner" width=40 height=20 background-color="#0000ff" animation=(busy ? "turn 1s linear COUNT" : "none")
"##;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_keyframes_play_until_the_app_stops_them() {
    let source = KEYFRAMES.replace("COUNT", "infinite");
    let mut stage = Stage::open(&source, "spinner", 1, true);
    stage.at(5.);
    stage.expect((0., [20., 50.], 40., 0x000000ff));
    for turn in [5.5, 7.5] {
        stage.at(turn);
        stage.expect((0.5, [25., 55.], 50., 0x808080ff));
    }
    stage.next();
    stage.wait();
    stage.expect((1., [20., 50.], 40., 0x0000ffff));
    assert_eq!(stage.player.step(8.), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_keyframes_take_the_colors_of_the_dark_scheme_around_the_box() {
    let source = KEYFRAMES
        .replace("COUNT", "infinite")
        .replace("\"#000000\"", "\"light-dark(#ff0000, #000000)\"")
        .replace("height=300", "height=300 color-scheme=\"dark\"");
    let stage = Stage::open(&source, "spinner", 0, true);
    stage.at(5.);
    stage.expect((0., [20., 50.], 40., 0x000000ff));
    stage.at(5.5);
    stage.expect((0.5, [25., 55.], 50., 0x808080ff));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_fill_that_fades_out_keeps_its_round_corners() {
    let source = CARD
        .replace("padding=0", "padding=0, border-radius=8")
        .replace("#0000ff", "transparent");
    let mut stage = Stage::open(&source, "card", 1, true);
    let round = |stage: &Stage| {
        let ground = stage.ground();
        ground.is_some_and(|n| n.node_type() == gsk::RenderNodeType::RoundedClipNode)
    };
    assert!(round(&stage));
    stage.next();
    stage.at(10.);
    assert!(round(&stage));
    stage.at(10.5);
    assert!(round(&stage));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_animations_off_show_the_end_at_once() {
    let settings = gtk4::Settings::default().unwrap();
    settings.set_gtk_enable_animations(false);
    let mut stage = Stage::open(CARD, "card", 1, true);
    stage.next();
    stage.wait();
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
    let end = (1., [30., 60.], 60., 0xffffffff);
    let rest = (1., [20., 50.], 40., 0x0000ffff);
    for (count, shown) in [("2 both", end), ("2", rest), ("infinite both", rest)] {
        let source = KEYFRAMES.replace("COUNT", count);
        let stage = Stage::open(&source, "spinner", 0, true);
        stage.expect(shown);
    }
    // Turning them off ends what plays, and turning them on starts it.
    settings.set_gtk_enable_animations(true);
    let source = KEYFRAMES.replace("COUNT", "infinite");
    let stage = Stage::open(&source, "spinner", 0, true);
    stage.at(5.);
    stage.at(5.5);
    settings.set_gtk_enable_animations(false);
    stage.wait();
    stage.expect(rest);
    settings.set_gtk_enable_animations(true);
    stage.at(6.);
    assert_ne!(stage.seen().3, rest.3);
}

const EXIT: &str = r##"keyframes leave:
  to opacity=0 translate="100px 50%" background-color="#0000ff"

component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=300:
      button "Next" testId="go" press=next width=80 height=40
      if step < 2:
        column transition="opacity 1s" width=200:
          if step == 0:
            button(testId="card", press=next, appearance="none", padding=0, width=100, height=40, opacity=0.8, background-color="#ff0000", -exact-exit-animation="leave 1s linear"):
              view background-color="#00ff00" height=20
              text "Card"
      text "After" testId="after"
"##;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_gone_box_plays_its_exit_out_of_the_layout() {
    let mut stage = Stage::open(EXIT, "card", 1, true);
    let card = stage.widget();
    let parent = card.parent().unwrap();
    let start = (0.8, [50., 60.], 100., 0xff0000ff);
    stage.at(5.);
    stage.expect(start);
    assert!(stage.hits(50., 60.) && card.grab_focus());
    stage.next();
    stage.wait();
    // The rest of the page has moved, and nothing reaches the box.
    let after = stage
        .state
        .widgets
        .values()
        .find(|n| n.widget.is::<Label>());
    let bounds = after.unwrap().widget.compute_bounds(&stage.state.fixed);
    assert_eq!(bounds.unwrap().y(), 40.);
    assert!(!stage.hits(50., 60.) && !card.grab_focus());
    assert!(gtk4::prelude::GtkWindowExt::focus(&stage.state.window).is_none());
    // Its container has shrunk and does not cut it off.
    assert_eq!((parent.width(), parent.height()), (200, 0));
    assert_eq!(parent.overflow(), gtk4::Overflow::Visible);
    stage.at(10.);
    stage.expect(start);
    stage.at(10.5);
    stage.expect((0.4, [100., 70.], 100., 0x800080ff));
    assert!(card.first_child().is_some_and(|face| face.is_mapped()));
    assert_eq!(stage.player.step(11.), None);
    assert!(card.parent().is_none() && parent.root().is_some());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_departing_composer_shrinks_with_its_text_and_button() {
    // "Shrink a departing box" in the guide.
    let source = r##"keyframes shrink:
  from scale=1 opacity=1
  to scale="0.4 0.55" opacity=0

component App:
  state calling = false
  action start:
    calling = true
  view:
    column:
      button "Call" testId="go" press=start
      if calling:
        box width=120 height=44:
          text "In call"
      else:
        row testId="composer" width=300 height=80 -exact-exit-animation="shrink 200ms linear both":
          text "Draft"
          button "Send" press=start
"##;
    let mut stage = Stage::open(source, "composer", 1, true);
    let composer = stage.widget();
    let mut inside: Vec<Widget> = Vec::new();
    let mut next = composer.first_child();
    while let Some(w) = next {
        next = w.next_sibling();
        inside.push(w);
    }
    assert_eq!(inside.len(), 2);
    let rest = stage.seen().1;
    stage.next();
    stage.at(10.);
    stage.at(10.1);
    stage.expect((0.5, rest, 210., 0));
    assert!(inside.iter().all(|w| w.is_mapped()));
    let pill = stage.state.fixed.pick(20., 60., PickFlags::DEFAULT);
    assert!(pill.is_none_or(|w| !w.is_ancestor(&composer)));
    for _ in 0..4 {
        stage
            .state
            .window
            .child_focus(gtk4::DirectionType::TabForward);
        let focus = gtk4::prelude::GtkWindowExt::focus(&stage.state.window);
        assert!(focus.is_none_or(|w| !w.is_ancestor(&composer)));
    }
    assert_eq!(stage.player.step(10.2), None);
    assert!(composer.root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_ends_with_the_container_it_plays_in() {
    let mut stage = Stage::open(EXIT, "card", 2, true);
    let card = stage.widget();
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    assert!(card.root().is_some());
    stage.next();
    assert!(card.root().is_none());
    assert_eq!(stage.player.step(10.6), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_element_that_returns_during_its_exit_is_a_new_box() {
    let source = EXIT
        .replace("step == 0", "step != 1")
        .replace("step < 2", "step < 9");
    let mut stage = Stage::open(&source, "card", 2, true);
    let gone = stage.widget();
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    stage.next();
    let new = gone.prev_sibling().unwrap();
    stage.wait();
    let hit = stage.state.fixed.pick(20., 60., PickFlags::DEFAULT);
    assert!(hit.is_some_and(|w| w == new || w.is_ancestor(&new)));
    stage.at(11.);
    assert!(gone.root().is_none() && new.root().is_some());
    assert_eq!(stage.player.step(12.), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_is_drawn_over_the_button_that_takes_its_place() {
    let source = EXIT.replace(
        "      text \"After\"",
        "          else:\n            button \"New\" press=next appearance=\"none\"\n      text \"After\"",
    );
    let mut stage = Stage::open(&source, "card", 2, true);
    let card = stage.widget();
    let parent = card.parent().unwrap();
    assert!(parent.last_child() == Some(card.clone()));
    stage.next();
    stage.at(10.);
    assert!(card.prev_sibling().is_some() && card.next_sibling().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_deleted_row_of_a_long_list_plays_and_leaves_the_focus_to_the_list() {
    let source = r##"keyframes leave:
  to opacity=0

component App:
  state gone = false
  action delete:
    gone = true
  view:
    list virtualized=true estimated-item-height=40 width=400 height=200:
      for n in range(80).filter(n => n > 0 || !gone) key=n:
        row height=40 -exact-exit-animation="leave 1s linear":
          button "Delete" testId=`delete${n}` press=delete
"##;
    let mut stage = Stage::open(source, "delete0", 1, true);
    let button = stage.widget();
    let port = button.ancestor(gtk4::ScrolledWindow::static_type());
    let before = button.compute_bounds(&stage.state.fixed);
    assert!(before.is_some() && stage.hits(30., 10.) && button.grab_focus());
    gtk4::prelude::GtkWindowExt::set_focus_visible(&stage.state.window, false);
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    assert_eq!(button.compute_bounds(&stage.state.fixed), before);
    assert!((button.parent().unwrap().opacity() - 0.5).abs() < 0.01);
    assert!(!button.is_focus() && !stage.hits(30., 10.));
    assert!(port.is_some_and(|port| port.is_focus()));
    assert_eq!(stage.player.step(11.), None);
    assert!(button.root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_only_the_outermost_of_two_exits_plays() {
    let around = r##"width=200 -exact-exit-animation="leave 2s linear":"##;
    let source = EXIT
        .replace("step < 2", "step == 0")
        .replace("width=200:", around);
    let mut stage = Stage::open(&source, "card", 1, true);
    let card = stage.widget();
    stage.next();
    stage.at(10.);
    stage.at(11.);
    // Halfway through the exit around it, the card moves with that box alone.
    stage.expect((0.8, [100., 70.], 100., 0xff0000ff));
    stage.at(12.);
    assert!(card.root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_box_leaves_at_once_with_animations_off_or_with_its_page() {
    let settings = gtk4::Settings::default().unwrap();
    let mut stage = Stage::open(EXIT, "card", 1, true);
    stage.next();
    stage.at(10.);
    assert!(stage.widget().root().is_some());
    settings.set_gtk_enable_animations(false);
    assert!(stage.widget().root().is_none());
    let mut stage = Stage::open(EXIT, "card", 1, true);
    stage.next();
    assert!(stage.widget().root().is_none());
    settings.set_gtk_enable_animations(true);

    let routed = EXIT
        .replace(
            "component App:",
            "routes nav:\n  home \"/\":\n    done \"/done\"\n\ncomponent App:",
        )
        .replace("step = step + 1", "nav = push(nav, path(\"done\"))")
        .replace("step == 0", "top(nav).name == \"home\"")
        // Without it, the box stands on the page itself.
        .replace(" transition=\"opacity 1s\"", "");
    let mut stage = Stage::open(&routed, "card", 1, true);
    stage.next();
    assert!(stage.widget().root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_in_a_scroller_stays_on_top_and_adds_nothing_to_its_range() {
    // Out of the scroller's view, the box leaves at once.
    for (above, plays) in [(30, true), (70, false)] {
        let source = EXIT
            .replace(
                r##"column transition="opacity 1s" width=200:"##,
                &format!("scroll height=60 width=200:\n          view height={above}"),
            )
            .replace(
                "text \"Card\"\n",
                "text \"Card\"\n          button \"Last\" press=next height=80 opacity=0.9\n",
            );
        let mut stage = Stage::open(&source, "card", 1, true);
        let card = stage.widget();
        let port = card.ancestor(gtk4::ScrolledWindow::static_type());
        let port = port.and_downcast::<gtk4::ScrolledWindow>().unwrap();
        assert_eq!(port.vadjustment().upper(), f64::from(above) + 120.);
        assert!(card.next_sibling().is_some());
        stage.next();
        stage.at(10.);
        assert_eq!(card.root().is_some(), plays);
        assert!(card.next_sibling().is_none());
        assert_eq!(port.vadjustment().upper(), f64::from(above) + 80.);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_arrow_keys_pass_over_a_tab_on_its_way_out() {
    let tab = |name: &str| format!("button \"{name}\" role=\"tab\" aria-selected=false press=next");
    let source = EXIT
        .replace(
            r##"column transition="opacity 1s" width=200:"##,
            &format!("row role=\"tablist\":\n          {}", tab("First")),
        )
        .replace(
            "testId=\"card\",",
            "testId=\"card\", role=\"tab\", aria-selected=false,",
        )
        .replace(
            "text \"Card\"\n",
            &format!("text \"Card\"\n          {}\n", tab("Last")),
        );
    let mut stage = Stage::open(&source, "card", 1, true);
    let row = stage.widget().parent().unwrap();
    stage.next();
    let (first, last) = (row.first_child().unwrap(), row.last_child().unwrap());
    assert!(last == stage.widget());
    let last = last.prev_sibling().unwrap();
    assert!(last.grab_focus());
    for keys in last.observe_controllers().iter::<glib::Object>().flatten() {
        if let Ok(keys) = keys.downcast::<gtk4::EventControllerKey>() {
            let none = gdk::ModifierType::empty();
            keys.emit_by_name::<bool>("key-pressed", &[&gdk::Key::Right, &0u32, &none]);
        }
    }
    assert!(first.is_focus());
}

fn until(stage: &Stage, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "the player never got there");
        stage.wait();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_player_ticks_only_while_a_box_moves_in_a_shown_window() {
    let quick = CARD.replace("1s linear", "60ms linear");
    let mut stage = Stage::open(&quick, "card", 1, false);
    assert!(stage.player.idle());
    stage.next();
    assert!(stage.player.ticks());
    until(&stage, || stage.player.idle());
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
    drop(stage);

    let source = KEYFRAMES.replace("COUNT", "infinite");
    let stage = Stage::open(&source, "spinner", 0, false);
    until(&stage, || stage.player.ticks());
    stage.state.window.set_visible(false);
    assert!(stage.player.idle());
    stage.state.window.present();
    assert!(stage.player.ticks());
    drop(stage);

    // A gone box runs the clock, and stops it when it is over.
    for exit in [
        "leave 60ms",
        "leave 0s",
        "leave 60ms steps(1, start) both",
        "pause 60ms",
    ] {
        let source = EXIT.replace("leave 1s linear", exit);
        let source = format!("keyframes pause:\n  to\n\n{source}");
        let mut stage = Stage::open(&source, "card", 1, false);
        stage.next();
        assert!(stage.player.ticks(), "{exit}");
        until(&stage, || stage.player.idle());
        assert!(stage.widget().root().is_none(), "{exit}");
    }

    // Between two steps the player sleeps on a timer.
    let source = KEYFRAMES.replace("linear COUNT", "steps(2) 600s infinite");
    let stage = Stage::open(&source, "spinner", 0, false);
    until(&stage, || !stage.player.ticks());
    assert!(!stage.player.idle());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_box_scaled_to_nothing_takes_no_press() {
    let source = CARD.replace("\"2 1\"", "\"0 0\"");
    let mut stage = Stage::open(&source, "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.at(11.);
    assert!(!stage.hits(150., 40.) && !stage.hits(5., 5.));
}

#[test]
fn seeded_reduced_motion_reaches_a_style_rule_and_the_viewport() {
    let source = r#"style Fade:
  opacity=0.25
  @media (prefers-reduced-motion: reduce):
    opacity=0.75

type Media = {
  prefersReducedMotion: bool,
}

component App:
  resource media = exactViewport() as shape Media
  view:
    view class=Fade testId="box" width=(media.prefersReducedMotion ? 20 : 10) height=10 transition="opacity 1s":
      text "Fade"
"#;
    let host = boot(source);
    let target = target(&host, "box");
    let system = |reduced| {
        Action::Appearance(appearance::System {
            reduced,
            ..Default::default()
        })
    };
    let actions = [
        Action::Presented(1),
        system(true),
        Action::Presented(2),
        system(false),
        Action::End,
    ];
    let frames = replies_with::<true>(host, actions, Options::default());
    let shown = |f: &Frame| {
        let c = f.controls.iter().find(|c| c.target == target).unwrap();
        (c.meta.opacity, c.rect.w)
    };
    assert_eq!(
        frames.iter().map(shown).collect::<Vec<_>>(),
        [(0.25, 10), (0.75, 20), (0.25, 10)]
    );
}

#[test]
fn seeded_label_of_a_native_button_keeps_a_widget_to_fade() {
    let source = r#"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button testId="go" press=toggle:
        text "Fade" testId="label" opacity=(open ? 1 : 0.5) transition="opacity 1s"
"#;
    let host = boot(source);
    let label = target(&host, "label");
    let frames = replies_with::<true>(host, [Action::End], Options::default());
    let c = frames[0].controls.iter().find(|c| c.target == label);
    assert!(c.is_some_and(|c| c.motion.is_some() && !c.passive));
}

#[test]
fn seeded_change_between_two_lists_with_steps_reaches_the_player() {
    let list = r#"(busy ? "turn 1s linear COUNT" : "none")"#;
    let steps = r#"(busy ? "turn 2s steps(4) infinite" : "turn 1s steps(4) infinite")"#;
    let host = boot(&KEYFRAMES.replace(list, steps));
    let press = Action::Press(target(&host, "go"));
    let spinner = target(&host, "spinner");
    let actions = [Action::Presented(1), press, Action::End];
    let frames = replies_with::<true>(host, actions, Options::default());
    assert_eq!(frames.len(), 2);
    let [slow, quick] = [0, 1].map(|n: usize| {
        let mut controls = frames[n].controls.iter();
        let spinner = controls.find(|c| c.target == spinner).unwrap();
        spinner.motion.clone()
    });
    assert!(slow != quick);
}

#[test]
fn seeded_page_without_state_plays_and_its_ground_keeps_no_copy() {
    let source = r##"component App:
  view:
    column width=400 height=300:
      box width=40 height=40 background-color="#20a040" transition="translate 1s":
        box width=10 height=10 background-color="#ff0000"
"##;
    let frames = replies_with::<true>(boot(source), [Action::End], Options::default());
    let quads: Vec<_> = match frames[0].background.as_ref().unwrap() {
        Background::Fills(quads) => quads.iter().map(|q| q.rgba).collect(),
        // One word is one colour for the whole page.
        Background::Pixels(bytes) => vec![0; bytes.len() / 4],
    };
    assert_eq!(quads.len(), 1, "{quads:x?}");
    // A page without state still says what its boxes play.
    assert!(frames[0].controls.iter().any(|c| c.motion.is_some()));
}
