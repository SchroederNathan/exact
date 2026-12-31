//! A window that plays what a local server names: two clips, and one on a server that the app
//! does not read. Three streams follow, one after the other.
use super::{stream_tests::Server, View};
use crate::desktop::{
    layers::tests::{in_app, Hand},
    start, LaunchUrl,
};
use gtk4::{
    gdk::{self, prelude::TextureExtManual},
    prelude::*,
    subclass::prelude::*,
    ScrolledWindow, Widget,
};

const FEED: &str = r##"type Clip = { id: string, url: string, poster: string }
source feed(turn: number) -> Clip[]:
  url "SERVER/data/{turn}/OTHER"
component App:
  state turn = 1
  state paused = true
  state started = ""
  state finished = ""
  state failed = ""
  state stream = 0
  resource clips = feed(turn)
  action more:
    stream = stream + 1
  action play:
    paused = false
  action next:
    turn = 2
  action last:
    paused = true
    turn = 3
  action ran(id: string):
    started = `${started} ${id}`
  action over(id: string):
    finished = `${finished} ${id}`
  action broke(id: string, message: string):
    failed = `${failed} ${id}`
  view:
    column width=300:
      text `Started${started}`
      text `Finished${finished}`
      text `Failed${failed}`
      button "Play" press=play
      button "Next" press=next
      button "Last" press=last
      button "Stream" press=more
      list virtualized=true height=300 estimated-item-height=100:
        for clip in clips key=clip.id:
          column height=100:
            if clip.url == "":
              text clip.id
            else:
              video clip.url poster=clip.poster playbackRate=2 paused=paused muted=true -exact-video-start="best" object-fit="contain" playing=ran(clip.id) ended=over(clip.id) error=broke(clip.id) width=256 height=100
      if stream == 1:
        video "LONG/crawl/1/master.m3u8" muted=true -exact-video-start="best" width=1920 height=1080 flex-shrink=0
      if stream == 2:
        video "LONG/brisk/2/master.m3u8" muted=true -exact-video-start="best" width=1920 height=1080 flex-shrink=0
      if stream > 2:
        video "LONG/brisk/3/master.m3u8" muted=true width=(stream == 4 ? 1920 : 320) height=(stream == 4 ? 1080 : 180) flex-shrink=0
        video "LONG/brisk/4/master.m3u8" muted=true width=400 height=225 flex-shrink=0
"##;

const RED: [u8; 3] = [255, 0, 0];

/// The feed of a turn. The second clip is a stream in the second turn and a file in the others. The
/// third is on a server that the app does not read, and twenty rows of words follow.
fn data(server: &str, file: &str) -> Option<(&'static str, Vec<u8>)> {
    if file == "red.png" {
        let mut file = Vec::new();
        let mut picture = png::Encoder::new(&mut file, 2, 2);
        picture.set_color(png::ColorType::Rgb);
        let mut picture = picture.write_header().unwrap();
        picture.write_image_data(&RED.repeat(4)).unwrap();
        picture.finish().unwrap();
        return Some(("image/png", file));
    }
    let (turn, other) = file.split_once('/')?;
    let poster = format!("{server}/data/red.png");
    let row =
        |id: String, url: String| serde_json::json!({ "id": id, "url": url, "poster": poster });
    let second = match turn {
        "2" => "turned/master.m3u8",
        _ => "b/numbers.mp4",
    };
    let mut rows = vec![
        row("A".into(), format!("{server}/a/numbers.mp4")),
        row("B".into(), format!("{server}/{second}")),
        row("C".into(), format!("http://{other}/numbers.mp4")),
    ];
    rows.extend((1..=20).map(|n| row(format!("Row {n}"), String::new())));
    Some(("application/json", serde_json::to_vec(&rows).unwrap()))
}

fn below<T: IsA<Widget>>(widget: &Widget) -> Vec<T> {
    let children = std::iter::successors(widget.first_child(), Widget::next_sibling);
    let own = widget.clone().downcast().ok();
    own.into_iter()
        .chain(children.flat_map(|w| below(&w)))
        .collect()
}

/// The videos of the window from top to bottom.
fn videos(hand: &Hand) -> Vec<View> {
    let mut all = below::<View>(hand.0.upcast_ref());
    all.retain(WidgetExt::is_mapped);
    all.sort_by_key(|view| {
        let bounds = view.compute_bounds(&hand.0).unwrap();
        bounds.y() as i32
    });
    all
}

/// Whether the video shows the square poster, which leaves the sides of the box clear.
fn red(view: &View) -> bool {
    let snapshot = gtk4::Snapshot::new();
    let (w, h) = (view.width(), view.height());
    gtk4::WidgetPaintable::new(Some(view)).snapshot(&snapshot, w.into(), h.into());
    let Some(node) = snapshot.to_node() else {
        return false;
    };
    let renderer = view.native().unwrap().renderer().unwrap();
    let area = gtk4::graphene::Rect::new(0., 0., w as f32, h as f32);
    let mut pixels = vec![0; (w * h * 4) as usize];
    let texture = renderer.render_texture(node, Some(&area));
    texture.download(&mut pixels, w as usize * 4);
    let at = |x: i32| &pixels[((h / 2 * w + x) * 4) as usize..][..3];
    let red = [RED[2], RED[1], RED[0]];
    at(w / 2) == red && at(w / 8) != red
}

/// The threads that play videos in this process. Those of GStreamer have the name of the one that
/// starts them.
fn players() -> usize {
    let tasks = std::fs::read_dir("/proc/self/task").unwrap().flatten();
    let names = tasks.filter_map(|task| std::fs::read_to_string(task.path().join("comm")).ok());
    names.filter(|name| name.trim() == "exact-video").count()
}

async fn use_window(server: Server, other: Server, long: Server) {
    let hand = Hand::opened("Started").await;
    use_feed(&hand, &server, &other).await;
    use_streams(&hand, &long).await;
    hand.0.close();
}

/// The videos share what they measured, and each follows its box.
async fn use_streams(hand: &Hand, server: &Server) {
    let asks = async |stream: &str, ready: &dyn Fn(&[bool]) -> bool| {
        hand.eventually(|_| {
            let asked = server.asked.lock().unwrap();
            let segments = asked
                .iter()
                .filter(|p| p.contains(stream) && p.ends_with(".ts"));
            ready(&segments.map(|p| p.contains("/1080-")).collect::<Vec<_>>())
        })
        .await;
    };
    // The demuxer reports the rate of a segment before it asks for the next one. Four reports
    // replace those of the feed.
    hand.click("1", "Stream").await;
    asks("/1/", &|large| large.len() > 1 && large[0]).await;
    asks("/1/", &|large| large.len() > 3).await;
    asks("/1/", &|large| large.len() > 4).await;
    // The next one starts low for these rates, and goes up because its own is higher.
    hand.click("1", "Stream").await;
    asks("/2/", &|large| !large.is_empty() && !large[0]).await;
    asks("/2/", &|large| large.contains(&true)).await;
    // The third and the fourth stay low for their boxes. On a display of double density only the
    // fourth has more pixels than 360p.
    hand.click("1", "Stream").await;
    for stream in ["/3/", "/4/"] {
        asks(stream, &|large| large.len() > 2 && !large.contains(&true)).await;
    }
    scale(2);
    asks("/4/", &|large| large.contains(&true)).await;
    asks("/3/", &|large| !large.contains(&true)).await;
    scale(1);
    // The third goes up when its box grows.
    hand.click("1", "Stream").await;
    asks("/3/", &|large| large.contains(&true)).await;
}

/// Sets how many pixels of the display one of the window has along a side.
fn scale(pixels: i32) {
    unsafe extern "C" {
        fn gdk_x11_display_set_surface_scale(display: *mut gdk::ffi::GdkDisplay, scale: i32);
    }
    let display = gdk::Display::default().unwrap();
    unsafe { gdk_x11_display_set_surface_scale(display.as_ptr(), pixels) }
}

async fn use_feed(hand: &Hand, server: &Server, other: &Server) {
    let shows = async |posters: [bool; 3]| {
        hand.eventually(|_| {
            let all = videos(hand);
            all.len() == 3 && all.iter().map(red).eq(posters)
        })
        .await;
    };
    // The third address is not asked, and the app hears of it before anything plays.
    hand.shows("Failed C").await;
    shows([true; 3]).await;
    // The first picture of a paused video stays below its poster.
    hand.eventually(|_| {
        let views = videos(hand);
        views[..2]
            .iter()
            .all(|v| v.imp().picture.borrow().is_some())
    })
    .await;
    shows([true; 3]).await;
    assert!(players() > 0);

    hand.click("1", "Play").await;
    shows([false, false, true]).await;
    let both = |what: &str| {
        let said = |text: String| {
            below::<gtk4::Label>(hand.0.upcast_ref())
                .iter()
                .any(|l| l.text() == text)
        };
        said(format!("{what} A B")) || said(format!("{what} B A"))
    };
    hand.eventually(|_| both("Started")).await;
    hand.eventually(|_| both("Finished")).await;

    // Only the clip whose address changes plays again.
    hand.click("1", "Next").await;
    let again = |what: &str| {
        below::<gtk4::Label>(hand.0.upcast_ref()).iter().any(|l| {
            l.text().starts_with(what)
                && l.text().ends_with(" B")
                && l.text().split(' ').count() == 4
        })
    };
    hand.eventually(|_| again("Started")).await;
    hand.eventually(|_| again("Finished")).await;

    // A new address brings the poster back.
    shows([false, false, true]).await;
    hand.click("1", "Last").await;
    shows([false, true, true]).await;

    let first = videos(hand).remove(0);
    let port = first.ancestor(ScrolledWindow::static_type());
    let axis = port.and_downcast::<ScrolledWindow>().unwrap().vadjustment();
    drop(first);
    axis.set_value(axis.upper());
    hand.shows("Row 20").await;
    hand.eventually(|_| videos(hand).is_empty() && players() == 0)
        .await;

    // The stream lists 1080p first, which the box is too small for.
    let heights = server.heights();
    assert!(
        heights.contains(&360) && !heights.contains(&1080),
        "{heights:?}"
    );
    let asked = server.asked.lock().unwrap().clone();
    for path in ["/a/numbers.mp4", "/b/numbers.mp4"] {
        assert!(asked.iter().any(|p| p == path), "{path}: {asked:?}");
    }
    assert!(other.asked.lock().unwrap().is_empty());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_list_plays_the_addresses_of_its_data_and_stops_what_leaves() {
    let (server, other) = (Server::with(2, data), Server::with(2, data));
    let long = Server::with(14, data);
    let source = FEED.replace("SERVER", &server.address);
    let source = source.replace("LONG", &long.address);
    let source = source.replace("OTHER", other.address.strip_prefix("http://").unwrap());
    let plan = contract::compile(&source).unwrap();
    let name =
        "video::feed_tests::seeded_a_list_plays_the_addresses_of_its_data_and_stops_what_leaves";
    in_app(name, plan, use_window(server, other, long), |app, plan| {
        start::show::<false, _>(app, plan, LaunchUrl::default(), false, |_| {
            crate::reads::Reads::open()
        })
    });
}
