//! What a window of the desktop shows, against its widgets.
use super::{
    super::{
        api,
        layers::tests::{alone, in_app, in_window, Hand},
        native, start, LaunchUrl,
    },
    Words,
};
use gtk4::{gdk, glib, graphene, prelude::*, ScrolledWindow, Widget, Window};
use std::time::Duration;

const PAGE: &str = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width="100%" background-color="#ffffff":
      button aria-label="First" press=flip appearance="none" width=101 height=51 margin-left=21 flex-shrink=0 background-color=(on ? "#b4361e" : "#5856d6")
      button "Status" -exact-menu="status" press=flip appearance="none" position="absolute" left=200 top=0 width=30 height=30 background-color="#ff00ff"
      scroll height=150 width=300 flex-shrink=0 background-color="#fde68a":
        for i in [1, 2, 3, 4, 5, 6, 7, 8, 9] key=i:
          button aria-label=`Row ${i}` press=flip appearance="none" width=(80 + i) height=40 margin=5 flex-shrink=0 background-color="#0a62d6"
      button aria-label="Ask" appearance="none" width=90 height=30 flex-shrink=0 background-color="#101010" command="show-modal" commandfor="ask"
      text "العربية 日本語 text" color="#0f766e" font-size=40
      column height=900 flex-shrink=0
      button aria-label="Last" press=flip appearance="none" width=77 height=33 flex-shrink=0 background-color="#0f766e"
      button aria-label="End" appearance="none" width=70 height=40 flex-shrink=0 background-color="#101010" popovertarget="menu"
      column id="menu" popover="auto" role="menu" aria-label="Menu" width=90 height=30:
        text "Item"
      dialog id="ask" aria-label="Question" width=200 height=100:
        column width="100%" height="100%" background-color="#e0f7ff":
          button aria-label="Inside" press=flip appearance="none" width=60 height=30 margin=10 background-color="#1c7a3c"
"##;

/// Every pixel of a window that has drawn, as red, green, blue and opacity, and how many are in a row.
fn pixels(window: &Window) -> Option<(Vec<u8>, usize)> {
    let shown = gtk4::WidgetPaintable::new(Some(window));
    rendered(window, &shown, (window.width(), window.height()))
}

/// The same of a picture of this size.
fn rendered(
    window: &Window,
    picture: &impl IsA<gdk::Paintable>,
    (width, height): (i32, i32),
) -> Option<(Vec<u8>, usize)> {
    let snapshot = gtk4::Snapshot::new();
    picture.snapshot(&snapshot, width.into(), height.into());
    let node = snapshot.to_node()?;
    let whole = graphene::Rect::new(0., 0., width as f32, height as f32);
    let texture = window
        .renderer()
        .unwrap()
        .render_texture(node, Some(&whole));
    let mut reader = gdk::TextureDownloader::new(&texture);
    reader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = reader.download_bytes();
    Some((bytes.to_vec(), stride / 4))
}

/// The kinds and sizes of the widgets that show.
fn sizes(widget: &Widget) -> Vec<(glib::Type, i32, i32)> {
    let mut all = vec![(widget.type_(), widget.width(), widget.height())];
    let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    all.extend(children.filter(|w| w.is_mapped()).flat_map(|w| sizes(&w)));
    all
}

/// The first widget that shows and that `is` wants.
fn find(widget: &Widget, is: &dyn Fn(&Widget) -> bool) -> Option<Widget> {
    if widget.is_mapped() && is(widget) {
        return Some(widget.clone());
    }
    let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    children.into_iter().find_map(|child| find(&child, is))
}

/// The widget of the box of this size, which no other box of the page has.
fn sized(window: &Window, size: (i32, i32)) -> Option<Widget> {
    find(window.upcast_ref(), &|w| (w.width(), w.height()) == size)
}

/// Where the pixels of a box are not of its colour, or those around it are.
fn misplaced(window: &Window, size: (i32, i32), colour: [u8; 3]) -> Option<String> {
    let Some(widget) = sized(window, size) else {
        return Some(format!("no widget is {size:?}"));
    };
    let bounds = widget.compute_bounds(window).unwrap();
    let Some((pixels, row)) = pixels(window) else {
        return Some("the window has not drawn".into());
    };
    // What scrolled out of the window has no colour.
    let at = |x: f32, y: f32| {
        let inside = x >= 0. && y >= 0. && x < window.width() as f32;
        let at = (y as usize * row + x as usize) * 4;
        inside && pixels.get(at..at + 3) == Some(&colour)
    };
    // The first and the last whole pixels, and the first one beyond.
    let (left, top) = (bounds.x().ceil(), bounds.y().ceil());
    let (across, down) = (bounds.x() + bounds.width(), bounds.y() + bounds.height());
    let (right, bottom) = (across.floor() - 1., down.floor() - 1.);
    let corners = [(left, top), (right, top), (left, bottom), (right, bottom)];
    let inside = corners.iter().all(|(x, y)| at(*x, *y));
    let around = [(left, down.ceil()), (across.ceil(), top)];
    let alone = around.iter().all(|(x, y)| !at(*x, *y));
    let around = std::iter::successors(scroller(&widget), |s| scroller(&s.parent()?));
    let scrolled: Vec<_> = around.map(|s| s.vadjustment().value()).collect();
    (!inside || !alone).then(|| {
        format!("{size:?} at {left} {top} of {scrolled:?}, inside {inside}, alone {alone}")
    })
}

async fn shows(window: &Window, size: (i32, i32), colour: [u8; 3]) -> Widget {
    let mut last = None;
    for _ in 0..200 {
        last = misplaced(window, size, colour);
        if last.is_none() {
            return sized(window, size).unwrap();
        }
        glib::timeout_future(Duration::from_millis(25)).await;
    }
    panic!("{}", last.unwrap());
}

fn scroller(widget: &Widget) -> Option<ScrolledWindow> {
    widget
        .ancestor(ScrolledWindow::static_type())
        .and_downcast()
}

const FIRST: (i32, i32) = (101, 51);
const LAST: (i32, i32) = (77, 33);
const ROW: [u8; 3] = [0x0a, 0x62, 0xd6];
const TEAL: [u8; 3] = [0x0f, 0x76, 0x6e];

fn row(nth: i32) -> (i32, i32) {
    (80 + nth, 40)
}

async fn window() -> Window {
    let mut open = Vec::new();
    for _ in 0..200 {
        glib::timeout_future(Duration::from_millis(25)).await;
        let windows = Window::list_toplevels();
        open = windows.iter().flat_map(sizes).collect();
        let mut windows = windows.into_iter().filter_map(|w| w.downcast().ok());
        if let Some(window) = windows.find(|w| sized(w, FIRST).is_some()) {
            return window;
        }
    }
    panic!("no window has the first box: {open:?}");
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn the_picture_is_where_the_widgets_are() {
    let name = "uniform::tests::the_picture_is_where_the_widgets_are";
    in_window(name, contract::compile(PAGE).unwrap(), async {
        let window = window().await;
        shows(&window, FIRST, [0x58, 0x56, 0xd6]).await;
        shows(&window, row(1), ROW).await;
        let (all, _) = pixels(&window).unwrap();
        let status = |pixel: &[u8]| pixel[..3] == [0xff, 0, 0xff];
        let hides = cfg!(feature = "tray");
        assert!(
            !hides || !all.chunks(4).any(status),
            "a status item is in the page"
        );
        let renderer = window.renderer().unwrap();
        assert_eq!(renderer.type_().name(), "GskVulkanRenderer");
        let list = scroller(&shows(&window, row(3), ROW).await).unwrap();
        let list = list.vadjustment();

        // The desktop's fonts write what the renderer's own do not have.
        let words = find(window.upcast_ref(), &|w| w.is::<Words>()).unwrap();
        let bounds = words.compute_bounds(&window).unwrap();
        let (all, across) = pixels(&window).unwrap();
        let inked = |x: &usize| {
            let mut column = bounds.y() as usize..(bounds.y() + bounds.height()) as usize;
            column.any(|y| all[(y * across + x) * 4..][..3] == TEAL)
        };
        let columns = bounds.x() as usize..(bounds.x() + bounds.width()) as usize;
        assert!(columns.filter(inked).count() > 80);

        // A list and the page scroll, each to where its last box shows.
        list.set_value(list.upper());
        shows(&window, row(9), ROW).await;
        shows(&window, row(7), ROW).await;
        let last = sized(&window, LAST).unwrap();
        let page = scroller(&last).unwrap().vadjustment();
        page.set_value(page.upper());
        shows(&window, LAST, TEAL).await;
        shows(&window, (70, 40), [16; 3]).await;

        // A press changes the page, which is then drawn again where it is.
        last.activate();
        page.set_value(0.);
        shows(&window, FIRST, [0xb4, 0x36, 0x1e]).await;
        shows(&window, row(9), ROW).await;

        sized(&window, (90, 30)).unwrap().activate();
        shows(&window, (60, 30), [0x1c, 0x7a, 0x3c]).await;
        std::process::exit(0);
    });
}

/// The scene of this renderer has more facts than the host's own drawing asks for.
#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_page_opens_with_what_a_row_and_a_run_hold() {
    let page = r##"component App:
  state chosen = "Small"
  action choose(size: string):
    chosen = size
  view:
    column role="radiogroup" aria-label="Size":
      row press=choose("Small") role="radio" aria-checked=(chosen == "Small") aria-label="Small":
        :active:
          #dot:
            opacity=0.7
        view#dot width=16 height=16
        text "Small"
      text:
        text "Mixed "
        image "symbol:star" width=12 height=10 aria-label="Starred"
      text:
        text "The build is "
        text background-color="-exact-fill" padding="0 6px 0 4px":
          image "symbol:star" width=12 height=10 aria-label="Starred"
          text " ready"
      button aria-label="First" appearance="none" width=101 height=51 background-color="#0a62d6"
"##;
    let name = "uniform::tests::a_page_opens_with_what_a_row_and_a_run_hold";
    in_window(name, contract::compile(page).unwrap(), async {
        shows(&window().await, FIRST, ROW).await;
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_grouped_list_has_one_line_between_two_rows() {
    let page = r##"component App:
  view:
    column:
      list listStyle="inset-grouped" width=300 height=300:
        section:
          row width=102 height=60:
            text "One"
          row width=103 height=60:
            text "Two"
      button aria-label="First" appearance="none" width=101 height=51 background-color="#0a62d6"
"##;
    let name = "uniform::tests::a_grouped_list_has_one_line_between_two_rows";
    in_window(name, contract::compile(page).unwrap(), async {
        let window = window().await;
        shows(&window, FIRST, ROW).await;
        let row = find(window.upcast_ref(), &|w| w.width() == 102).unwrap();
        let row = row.compute_bounds(&window).unwrap();
        let (all, across) = pixels(&window).unwrap();
        let (x, foot) = (
            (row.x() + row.width() / 2.) as usize,
            (row.y() + row.height()) as usize,
        );
        let greys = (foot - 3..foot + 3).map(|y| all[(y * across + x) * 4]);
        let lines: Vec<u8> = greys.filter(|grey| *grey != 255).collect();
        // The separator is a tenth of black, and two over each other are darker.
        assert!(matches!(lines[..], [220..=240]), "{lines:?}");
        std::process::exit(0);
    });
}

/// A screen whose heading has this `navigationBar`, over a list whose first row is the first box.
fn headed(name: &str, bar: &str) {
    let source = format!(
        r##"routes nav:
  home "/"
component App:
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` navigationBar="{bar}" navigationScroll="list" width="100%" height="100%" background-color="#ffffff":
          header background-color="#ff00ff" border-bottom="4px solid #ff00ff" padding=10:
            button aria-label="Head" appearance="none" width=77 height=33 background-color="#0f766e"
          scroll id="list" flex=1 min-height=0:
            for i in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] key=i:
              button aria-label=`Row ${{i}}` appearance="none" width=(i == 1 ? 101 : 80) height=51 margin=5 flex-shrink=0 background-color="#0a62d6"
"##
    );
    let hidden = bar == "none";
    in_window(name, contract::compile(&source).unwrap(), async move {
        let window = window().await;
        let first = shows(&window, FIRST, ROW).await;
        let top = first.compute_bounds(&window).unwrap().y();
        if !hidden {
            shows(&window, LAST, TEAL).await;
        }
        let (all, _) = pixels(&window).unwrap();
        let heading = all.chunks(4).any(|pixel| pixel[..3] == [0xff, 0, 0xff]);
        assert!(!heading, "the heading has its background");
        assert_eq!(top < 57., hidden, "the list begins at {top}");
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_list_takes_the_room_of_a_hidden_heading() {
    headed(
        "uniform::tests::a_list_takes_the_room_of_a_hidden_heading",
        "none",
    );
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_clear_heading_has_no_background() {
    headed("uniform::tests::a_clear_heading_has_no_background", "clear");
}

/// Opens a page as the build packages it, with these files beside it.
fn packaged(
    name: &str,
    page: &str,
    files: &[(&str, &[u8])],
    hand: impl std::future::Future<Output = ()> + 'static,
) {
    let plan = contract::compile(page).unwrap();
    alone(name, hand, |name| {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("assets")).unwrap();
        let app = br#"{"app":{"id":"org.example.page","name":"Page"},"renderer":"uniform"}"#;
        for (path, bytes) in files.iter().copied().chain([("app.json", &app[..])]) {
            std::fs::write(root.path().join(path), bytes).unwrap();
        }
        let mut app = api::describe(root.path(), &plan, false).unwrap();
        app.name = name;
        start::show::<false, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

/// A picture file of one pixel.
fn teal() -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 1, 1);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&TEAL).unwrap();
    writer.finish().unwrap();
    file
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn an_image_shows_its_stand_in_while_its_picture_is_away() {
    let page = r##"component App:
  view:
    column width="100%":
      image "https://127.0.0.1:9/lake.png" placeholder="assets/small.png" alt="" width=77 height=33
      button aria-label="First" appearance="none" width=101 height=51
"##;
    let name = "uniform::tests::an_image_shows_its_stand_in_while_its_picture_is_away";
    packaged(name, page, &[("assets/small.png", &teal())], async {
        shows(&window().await, LAST, TEAL).await;
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn an_image_keeps_its_picture_until_the_next_one_is_there() {
    // What the page reads allows it to change a picture to one from there.
    let page = r##"source word() -> string:
  url "https://127.0.0.1:9/word.json"
component App:
  state left = false
  resource name = word() as shape string else empty()
  action leave:
    left = true
  view:
    column width="100%":
      image (left ? "https://127.0.0.1:9/lake.png" : "assets/small.png") alt=name width=77 height=33
      button press=leave aria-label="First" appearance="none" width=101 height=51 background-color=(left ? "#0a62d6" : "#b4361e")
"##;
    let name = "uniform::tests::an_image_keeps_its_picture_until_the_next_one_is_there";
    packaged(name, page, &[("assets/small.png", &teal())], async {
        let window = window().await;
        shows(&window, LAST, TEAL).await;
        sized(&window, FIRST).unwrap().activate();
        shows(&window, FIRST, ROW).await;
        for _ in 0..40 {
            assert_eq!(misplaced(&window, LAST, TEAL), None);
            glib::timeout_future(Duration::from_millis(25)).await;
        }
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_symbol_of_the_theme_is_in_the_page_too() {
    let page = r##"component App:
  view:
    column width="100%" background-color="#ffffff" color="#ff00ff":
      image "symbol:search" alt="Search" width=77 height=33
      button aria-label="Find" appearance="none" width=78 height=33:
        image "symbol:search" alt="" width=30 height=30
      button aria-label="First" appearance="none" width=101 height=51 background-color="#0a62d6"
"##;
    let name = "uniform::tests::a_symbol_of_the_theme_is_in_the_page_too";
    packaged(name, page, &[], async {
        let window = window().await;
        let first = shows(&window, FIRST, ROW).await;
        let page = scroller(&first).unwrap();
        let icon = find(page.upcast_ref(), &|w| w.is::<gtk4::Image>());
        assert!(icon.is_none(), "GTK shows one");
        let (all, across) = pixels(&window).unwrap();
        for width in [77, 78] {
            let place = sized(&window, (width, 33)).unwrap();
            let place = place.compute_bounds(&window).unwrap();
            let [left, top] = [place.x(), place.y()].map(|side| side as usize);
            let rows = (top..top + 33).map(|y| &all[(y * across + left) * 4..][..77 * 4]);
            let ink = rows
                .flat_map(|row| row.chunks(4))
                .filter(|it| it[..3] == [0xff, 0, 0xff]);
            assert!(ink.count() > 40, "nothing at {place:?}");
        }
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_box_that_rests_larger_has_sharp_edges() {
    let page = r##"component App:
  view:
    column width="100%" background-color="#ffffff":
      column width=60 height=22 transform="scale(4)" transform-origin="0 0":
        button aria-label="Edge" appearance="none" width=23 height=22 margin-left=10.25 border-radius=11 background-color="#0a62d6"
      button aria-label="First" appearance="none" width=101 height=51 margin-top=78
      button aria-label="Top" appearance="none" width=120 height=36 margin-top=40 margin-left=40 scale=1.5 background-color="#0a62d6"
"##;
    let name = "uniform::tests::a_box_that_rests_larger_has_sharp_edges";
    let hand = async {
        let window = window().await;
        let edge = sized(&window, (23, 22)).unwrap();
        let place = edge.compute_bounds(&window).unwrap();
        assert_eq!(place.width(), 92.);
        let y = (place.y() + 44.) as usize;
        let top = sized(&window, (120, 36)).unwrap();
        let top = top.compute_bounds(&window).unwrap();
        let at = (top.x() + 150.) as usize;
        let mut counts = [0; 3];
        for _ in 0..200 {
            let (all, across) = pixels(&window).unwrap_or_default();
            let row = all.chunks(4).skip(y * across).take(200);
            let column = all.chunks(4).skip(at).step_by(across.max(1));
            let is = |colour: [u8; 3]| move |it: &&[u8]| it[..3] == colour;
            // The left and the right end of the first each have a pixel between the colours at most.
            let [blue, white] =
                [ROW, [0xff; 3]].map(|colour| row.clone().filter(is(colour)).count());
            counts = [blue, white, column.filter(is(ROW)).count()];
            if blue >= 90 && white >= 106 && counts[2] == 54 {
                std::process::exit(0);
            }
            glib::timeout_future(Duration::from_millis(25)).await;
        }
        panic!("the edges are not sharp: {counts:?}");
    };
    in_moving_window(name, page, hand);
}

const STATES: &str = r##"style key:
  background-color="#5856d6"
  :hover:
    background-color="#0a62d6"
  :focus-visible:
    background-color="#1c7a3c"
  :active:
    background-color="#b4361e"
style shy:
  opacity=0
  :hover:
    opacity=1

component App:
  view:
    column width="100%" background-color="#ffffff":
      button aria-label="First" appearance="none" width=101 height=51 margin=20 flex-shrink=0 style=key
      row width=77 height=33 flex-shrink=0 style=shy:
        box width=60 height=30 background-color="#0f766e"
"##;

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_widgets_states_change_the_page() {
    let name = "uniform::tests::a_widgets_states_change_the_page";
    in_window(name, contract::compile(STATES).unwrap(), async {
        use gtk4::StateFlags as Flags;
        let window = window().await;
        let first = shows(&window, FIRST, [0x58, 0x56, 0xd6]).await;
        first.set_state_flags(Flags::PRELIGHT, false);
        shows(&window, FIRST, [0x0a, 0x62, 0xd6]).await;
        first.set_state_flags(Flags::ACTIVE, false);
        shows(&window, FIRST, [0xb4, 0x36, 0x1e]).await;
        first.unset_state_flags(Flags::ACTIVE | Flags::PRELIGHT);
        shows(&window, FIRST, [0x58, 0x56, 0xd6]).await;

        first.add_css_class("exact-keyed");
        shows(&window, FIRST, [0x1c, 0x7a, 0x3c]).await;

        // What is in a box takes the box's opacity.
        let shy = sized(&window, LAST).unwrap();
        shy.set_state_flags(Flags::PRELIGHT, false);
        let bounds = shy.compute_bounds(&window).unwrap();
        let shown = || {
            let (all, across) = pixels(&window)?;
            let at = (bounds.y() as usize + 9) * across + bounds.x() as usize + 9;
            Some(all[at * 4..][..3] == TEAL)
        };
        while shown() != Some(true) {
            glib::timeout_future(Duration::from_millis(25)).await;
        }
        shy.unset_state_flags(Flags::PRELIGHT);
        while shown() != Some(false) {
            glib::timeout_future(Duration::from_millis(25)).await;
        }
        std::process::exit(0);
    });
}

/// Runs an app that has a player.
fn in_moving_window(
    name: &str,
    source: &str,
    hand: impl std::future::Future<Output = ()> + 'static,
) {
    in_app(
        name,
        contract::compile(source).unwrap(),
        hand,
        |app, plan| start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(())),
    );
}

const EASED: &str = r##"style key:
  background-color="#5856d6"
  border="8px solid #0f766e"
  transition="all 600ms linear"
  :hover:
    background-color="#0a62d6"
    border-color="#b4361e"
style shy:
  opacity=0
  transition="opacity 600ms linear"
  :hover:
    opacity=1

component App:
  view:
    column width="100%" background-color="#ffffff":
      button aria-label="First" appearance="none" width=101 height=51 margin=20 flex-shrink=0 box-sizing="border-box" style=key
      row width=77 height=33 flex-shrink=0 style=shy:
        box width=60 height=30 background-color="#0f766e"
"##;

/// The colours that a widget has at this place until it is `end`, each once.
async fn course(widget: &Widget, (x, y): (f32, f32), end: [u8; 3]) -> Vec<[u8; 3]> {
    let window = widget.root().unwrap().downcast::<Window>().unwrap();
    let bounds = widget.compute_bounds(&window).unwrap();
    let (x, y) = ((bounds.x() + x) as usize, (bounds.y() + y) as usize);
    // The window's clock tells the player of a state.
    let clock = window.frame_clock().unwrap();
    let from = clock.frame_counter();
    while clock.frame_counter() < from + 2 {
        glib::timeout_future(Duration::from_millis(2)).await;
    }
    let mut all = Vec::new();
    for _ in 0..600 {
        if let Some((pixels, across)) = pixels(&window) {
            let at = (y * across + x) * 4;
            all.push(pixels[at..at + 3].try_into().unwrap());
            all.dedup();
        }
        if all.last() == Some(&end) {
            return all;
        }
        glib::timeout_future(Duration::from_millis(10)).await;
    }
    panic!("{all:?} and not {end:?}");
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_transition_eases_what_a_state_sets() {
    let name = "uniform::tests::a_transition_eases_what_a_state_sets";
    in_moving_window(name, EASED, async {
        const OVER: gtk4::StateFlags = gtk4::StateFlags::PRELIGHT;
        const WHITE: [u8; 3] = [0xff; 3];
        let window = window().await;
        let first = shows(&window, FIRST, TEAL).await;
        let shy = sized(&window, LAST).unwrap();
        for (widget, at, from, to) in [
            (&first, (50., 25.), [0x58, 0x56, 0xd6], [0x0a, 0x62, 0xd6]),
            (&first, (50., 4.), TEAL, [0xb4, 0x36, 0x1e]),
            (&shy, (30., 15.), WHITE, TEAL),
        ] {
            widget.set_state_flags(OVER, false);
            let there = course(widget, at, to).await;
            widget.unset_state_flags(OVER);
            let back = course(widget, at, from).await;
            assert!(
                there.len() > 4 && back.len() > 4,
                "{there:02x?} {back:02x?}"
            );
        }
        std::process::exit(0);
    });
}

const MOVING: &str = r##"keyframes slide:
  from translate="0 0"
  to translate="60px 0"
keyframes leave:
  from translate="0 0"
  to translate="0 40px"
style key:
  background-color="#5856d6"
  transition="scale 80ms linear"
  :active:
    scale=0.5

component App:
  state on = false
  action flip:
    on = !on
  view:
    column width="100%" background-color="#ffffff":
      button aria-label="First" press=flip appearance="none" width=101 height=51 margin=20 flex-shrink=0 style=key
      row width=300 height=70 margin-bottom=12 flex-shrink=0:
        box width=80 height=44 flex-shrink=0 background-color="#b4361e" translate=(on ? "20px 10px" : "0 0") rotate=(on ? "90deg" : "0deg") transition="translate 90ms linear, rotate 90ms linear":
          box width=30 height=20 margin=5 background-color="#1c7a3c"
          box width=22 height=12 background-color="#101010" translate="50px -10px"
        box width=82 height=40 flex-shrink=0 margin-left=30 background-color="#0a62d6" animation="slide 90ms linear both"
      row width=300 height=60 flex-shrink=0:
        box width=60 height=41 flex-shrink=0 background-color="#000000" opacity=(on ? 0.5 : 1) transition="opacity 90ms linear"
        box width=61 height=41 flex-shrink=0 background-color=(on ? "#0f766e" : "#fde68a") transition="background-color 90ms linear"
        box width=62 height=41 flex-shrink=0 background-color="#7c2d12" visibility=(on ? "hidden" : "visible"):
          box width=20 height=21 margin=5 background-color="#f0abfc" visibility="visible"
        if !on:
          box width=63 height=41 flex-shrink=0 background-color="#a16207" -exact-exit-animation="leave 400ms linear both"
      scroll height=150 width=301 flex-shrink=0 background-color="#e5e7eb":
        column position="sticky" top=0 width=90 height=31 flex-shrink=0 background-color="#be185d"
        for i in [1, 2, 3, 4, 5, 6, 7, 8, 9] key=i:
          box width=(110 + i) height=42 flex-shrink=0 background-color="#94a3b8"
      box position="fixed" left=310 top=5 width=33 height=34 background-color="#4d7c0f"
      column height=900 flex-shrink=0
"##;

/// The colour in the middle of the box of this size.
fn inside(window: &Window, size: (i32, i32)) -> Option<[u8; 3]> {
    let bounds = sized(window, size)?.compute_bounds(window)?;
    let (pixels, row) = pixels(window)?;
    let [x, y] = [bounds.x() + bounds.width() / 2., bounds.y() + 5.].map(|side| side as usize);
    pixels[(y * row + x) * 4..][..3].try_into().ok()
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn what_moves_takes_its_drawing_along() {
    let name = "uniform::tests::what_moves_takes_its_drawing_along";
    let hand = async {
        const RED: [u8; 3] = [0xb4, 0x36, 0x1e];
        const GREEN: [u8; 3] = [0x1c, 0x7a, 0x3c];
        const PINK: [u8; 3] = [0xbe, 0x18, 0x5d];
        let next = || glib::timeout_future(Duration::from_millis(4));
        let window = window().await;
        let first = shows(&window, FIRST, [0x58, 0x56, 0xd6]).await;
        shows(&window, (80, 44), RED).await;
        // Its keyframes end 60 pixels from its place.
        let slid = sized(&window, (82, 40)).unwrap();
        while slid.compute_bounds(&window).unwrap().x() < 170. {
            next().await;
        }
        shows(&window, (82, 40), ROW).await;
        shows(&window, (63, 41), [0xa1, 0x62, 0x07]).await;

        first.set_state_flags(gtk4::StateFlags::ACTIVE, false);
        while first.compute_bounds(&window).unwrap().width() > 51. {
            next().await;
        }
        shows(&window, FIRST, [0x58, 0x56, 0xd6]).await;
        first.unset_state_flags(gtk4::StateFlags::ACTIVE);

        first.activate();
        let leaving = sized(&window, (63, 41)).unwrap();
        let (mut mixed, mut left) = (0, 0);
        while leaving.root().is_some() {
            let tint = inside(&window, (61, 41)).unwrap();
            mixed += usize::from(![TEAL, [0xfd, 0xe6, 0x8a]].contains(&tint));
            let down = |w: &Widget| w.compute_bounds(&window).unwrap().y();
            let moved = down(&leaving) - down(&sized(&window, (60, 41)).unwrap());
            let gone = misplaced(&window, (63, 41), [0xa1, 0x62, 0x07]);
            left += usize::from(moved > 2. && gone.is_none());
            next().await;
        }
        assert!(mixed > 0 && left > 0, "{mixed} mixed, {left} left");
        // The exit is over, and nothing shows it.
        while inside(&window, (61, 41)) != Some(TEAL) {
            next().await;
        }
        let turned = shows(&window, (80, 44), RED).await;
        let bounds = turned.compute_bounds(&window).unwrap();
        assert_eq!((bounds.width(), bounds.height()), (44., 80.));
        shows(&window, (30, 20), GREEN).await;
        // The picture of a box that is dragged stands by itself, and has not turned.
        let (all, across) = rendered(&window, &native::image(&turned), (80, 44)).unwrap();
        let at = |x: usize, y: usize| &all[(y * across + x) * 4..][..4];
        assert_eq!([at(79, 43), at(6, 6)].map(|at| &at[..3]), [&RED, &GREEN]);
        let row = sized(&window, (111, 42)).unwrap();
        let (all, _) = rendered(&window, &native::image(&row), (111, 42)).unwrap();
        assert_eq!(all[..4], [0x94, 0xa3, 0xb8, 255]);
        shows(&window, (22, 12), [0x10; 3]).await;
        let faded = inside(&window, (60, 41)).unwrap();
        assert!(faded.iter().all(|part| part.abs_diff(127) < 3), "{faded:?}");
        // A hidden box still has what shows in it.
        shows(&window, (20, 21), [0xf0, 0xab, 0xfc]).await;
        let hidden = sized(&window, (62, 41)).unwrap();
        let bounds = hidden.compute_bounds(&window).unwrap();
        let (all, across) = pixels(&window).unwrap();
        let at = (bounds.y() as usize + 30) * across + bounds.x() as usize + 40;
        assert_eq!(all[at * 4..][..3], [255; 3]);

        let head = shows(&window, (90, 31), PINK).await;
        let list = scroller(&head).unwrap().vadjustment();
        list.set_value(97.);
        shows(&window, (90, 31), PINK).await;
        let fixed = shows(&window, (33, 34), [0x4d, 0x7c, 0x0f]).await;
        let before = fixed.compute_bounds(&window).unwrap();
        let page = scroller(&scroller(&head).unwrap().parent().unwrap()).unwrap();
        page.vadjustment().set_value(60.);
        shows(&window, (90, 31), PINK).await;
        shows(&window, (33, 34), [0x4d, 0x7c, 0x0f]).await;
        assert_eq!(fixed.compute_bounds(&window).unwrap(), before);

        // What was hidden comes back.
        first.activate();
        shows(&window, (80, 44), RED).await;
        while inside(&window, (62, 41)) != Some([0x7c, 0x2d, 0x12]) {
            next().await;
        }
        std::process::exit(0);
    };
    in_moving_window(name, MOVING, hand);
}

#[cfg(feature = "videos")]
#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_video_shows_inside_its_border_and_under_what_covers_it() {
    let server = crate::desktop::video::stream_tests::Server::with(2, |_, _| None);
    // The left half of the clip's first frames is black.
    let source = format!(
        r##"component App:
  view:
    column width="100%" background-color="#ffffff":
      column position="relative" margin=20 flex-shrink=0:
        video "{}/a/numbers.mp4" aria-label="Numbers" autoplay=true muted=true object-fit="cover" box-sizing="border-box" width=101 height=51 border="8px solid #5856d6" border-radius=20 background-color="#b4361e"
        button aria-label="Over" appearance="none" position="absolute" left=45 top=15 width=40 height=20 background-color="#0f766e"
"##,
        server.address
    );
    let name = "uniform::tests::a_video_shows_inside_its_border_and_under_what_covers_it";
    in_moving_window(name, &source, async move {
        let window = window().await;
        shows(&window, (40, 20), TEAL).await;
        let video = sized(&window, FIRST).unwrap();
        let (border, page) = ([0x58, 0x56, 0xd6], [0xff; 3]);
        for (place, colour) in [
            ((14., 25.), [0; 3]),
            ((1., 1.), page),
            ((50., 3.), border),
            // The border is wider in its corners than between them.
            ((10., 10.), border),
        ] {
            course(&video, place, colour).await;
        }
        drop(server);
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn a_dialog_gives_its_first_focus_to_a_link() {
    let source = r##"component App:
  view:
    column width="100%":
      button aria-label="First" command="show-modal" commandfor="ask" appearance="none" width=101 height=51
      dialog id="ask" aria-label="Question" width=200 height=100:
        text "[Read](https://example.test)" markup="markdown"
        button aria-label="Inside" commandfor="ask" command="close" appearance="none" width=60 height=30
"##;
    let name = "uniform::tests::a_dialog_gives_its_first_focus_to_a_link";
    in_window(name, contract::compile(source).unwrap(), async {
        let window = window().await;
        sized(&window, FIRST).unwrap().activate();
        while sized(&window, (60, 30)).is_none() {
            glib::timeout_future(Duration::from_millis(25)).await;
        }
        let focus = gtk4::prelude::GtkWindowExt::focus(&window).unwrap();
        assert!(focus.parent().is_some_and(|w| w.is::<Words>()), "{focus:?}");
        std::process::exit(0);
    });
}

/// How many pixels in the box of a widget are darker than half.
fn dark(window: &Window, widget: &Widget) -> usize {
    let bounds = widget.compute_bounds(window).unwrap();
    let Some((pixels, row)) = pixels(window) else {
        return 0;
    };
    let [left, top] = [bounds.x(), bounds.y()].map(|side| side.max(0.) as usize);
    let rows = top..top + bounds.height() as usize;
    let inside = |y| pixels[(y * row + left) * 4..][..bounds.width() as usize * 4].chunks(4);
    let dark = |pixel: &&[u8]| pixel[..3].iter().all(|part| *part < 128);
    rows.flat_map(inside).filter(dark).count()
}

#[test]
#[ignore = "requires a Wayland display and a GPU with Vulkan"]
fn what_the_page_has_after_a_field_is_over_it() {
    let source = r##"component App:
  view:
    column width="100%" height=400 position="relative" background-color="#ffffff":
      input value="" aria-label="Note" color="#000000" position="absolute" left=20 top=20 width=200 height=40
      button aria-label="Badge" appearance="none" position="absolute" left=150 top=30 width=61 height=20 background-color="#ff00ff"
      scroll position="absolute" left=20 top=100 width=260 height=150 background-color="#fde68a":
        column height=60 flex-shrink=0
        input value="" aria-label="Far" width=201 height=40 flex-shrink=0
        column height=400 flex-shrink=0
      column role="group" aria-label="Head" position="absolute" left=0 top=90 width=301 height=51 background-color="#0f766e":
        input value="" aria-label="Find" width=202 height=36 margin=6
      column opacity=0.2 position="absolute" left=320 top=20 width=160 height=60:
        input value="" aria-label="Faded" width=160 height=40
        button aria-label="Shade" appearance="none" position="absolute" left=40 top=10 width=62 height=20 background-color="#000000"
      button aria-label="First" appearance="none" width=101 height=51 margin-top=260
"##;
    let name = "uniform::tests::what_the_page_has_after_a_field_is_over_it";
    in_window(name, contract::compile(source).unwrap(), async {
        let window = window().await;
        let shade = ([62, 20], [0xcc; 3]);
        let colours = [([61, 20], [0xff, 0, 0xff]), ([301, 51], TEAL), shade];
        let covers = async |[wide, high]: [i32; 2], colour| {
            // The page draws it, so its widget is there without a colour.
            shows(&window, (wide, high), colour).await
        };
        for (size, colour) in colours {
            covers(size, colour).await;
        }
        // It has what the person writes in it at once, and nothing of it is over the box after it.
        let note = find(window.upcast_ref(), &|w| w.is::<gtk4::Entry>()).unwrap();
        let before = dark(&window, &note);
        note.downcast_ref::<gtk4::Entry>()
            .unwrap()
            .set_text("MMMMMMMMMMMMMMMMMMMMMMMM");
        for _ in 0..80 {
            if dark(&window, &note) > before + 200 {
                break;
            }
            glib::timeout_future(Duration::from_millis(25)).await;
        }
        assert!(
            dark(&window, &note) > before + 200,
            "the letters are not there"
        );
        covers(colours[0].0, colours[0].1).await;
        // One that scrolls under the head is behind it, and the head's own field is not.
        let far = find(window.upcast_ref(), &|w| {
            w.is::<gtk4::Entry>() && *w != note
        })
        .unwrap();
        scroller(&far).unwrap().vadjustment().set_value(55.);
        glib::timeout_future(Duration::from_millis(200)).await;
        covers(colours[1].0, colours[1].1).await;
        std::process::exit(0);
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_ctrl_c_copies_the_selected_words_beside_a_field() {
    let source = r##"component App:
  view:
    column width="100%":
      button aria-label="First" appearance="none" width=101 height=51
      text "Plain words" width=200 height=30
      text "Other lines" width=201 height=30
      input value="note" aria-label="Note" width=200 height=40
"##;
    let name = "uniform::tests::seeded_ctrl_c_copies_the_selected_words_beside_a_field";
    in_window(name, contract::compile(source).unwrap(), async {
        window().await;
        let hand = Hand::opened("note").await;
        let words = |width| {
            let is = |w: &Widget| w.is::<Words>() && w.width() == width;
            find(hand.0.upcast_ref(), &is).unwrap()
        };
        let twice = ["click", "--repeat", "2", "--delay", "40", "1"];
        let select = async |width, across| hand.over(&words(width), across, &twice).await;
        hand.0.clipboard().set_text("before");
        select(200, 0.05).await;
        hand.key("ctrl+c").await;
        hand.copied("Ctrl+C", "Plain").await;

        hand.click("1", "note").await;
        hand.focused("note").await;
        select(201, 0.05).await;
        hand.key("ctrl+c").await;
        hand.copied("Ctrl+C beside a field", "Other").await;
        // What the person selects in the field ends the selection in the text.
        hand.key("ctrl+a").await;
        hand.key("ctrl+c").await;
        hand.copied("Ctrl+C in the field", "note").await;
        hand.0.clipboard().set_text("before");
        hand.key("End").await;
        hand.key("ctrl+c").await;
        hand.key("x").await;
        hand.shows("notex").await;
        hand.copied("Ctrl+C with nothing selected", "before").await;
        select(200, 0.05).await;
        hand.key("ctrl+Insert").await;
        hand.copied("Ctrl+Insert beside a field", "Plain").await;
        std::process::exit(0);
    });
}
