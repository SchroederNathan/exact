//! `intersect` from the worker, at the offsets a scroller reports.
use super::*;
use exact_engine_api::ScrollPosition;

const ROWS: &str = r#"component App:
  state log = ""
  state shown = true
  state tick = 0
  action seen(name: string, e: IntersectionObserverEntry):
    log = `${log} ${name}${e.isIntersecting ? "+" : "-"}${e.intersectionRatio}`
  action beat:
    tick = tick + 1
  action drop:
    shown = false
  view:
    column width=200 height=200:
      text log testId="log"
      button "Beat" press=beat
      button "Drop" press=drop
      text `Tick ${tick}`
      LIST
"#;

const LIST: &str = r#"list id="rows" virtualized=true estimated-item-height=20 height=60 flex-shrink=0:
        for n in range(200) key=n:
          row height=20 flex-shrink=0:
            if n == 3 && shown:
              column width=40 height=20 MARGIN intersect=seen("r"):
                text "Row""#;

fn open(plan: exact_plan::Plan) -> Host {
    let links = api::window_links(&plan);
    Host::boot_product(plan, "/", (), (), (200, 200), links).unwrap()
}

struct Watched {
    host: Host,
    watch: crate::desktop::worker::intersect::Watch,
}

impl Watched {
    fn new(list: &str, margin: &str) -> Self {
        let source = ROWS.replace("LIST", list).replace("MARGIN", margin);
        let plan = contract::compile(&source).unwrap();
        let root = tempfile::tempdir().unwrap();
        api::describe(root.path(), &plan, false).unwrap();
        let mut watched = Self {
            host: open(plan),
            watch: Default::default(),
        };
        watched.draw();
        watched
    }

    /// Present a frame and deliver what crossed, as the worker does.
    fn draw(&mut self) {
        loop {
            self.host.frame().unwrap();
            self.watch.report(&mut self.host, 0, [0.; 2]).unwrap();
            if !self.host.stale() {
                break;
            }
        }
    }

    fn scroll(&mut self, offset: f64) {
        let list = self.host.find("rows").unwrap();
        let maximum = 200. * 20. - 60.;
        let position = ScrollPosition { offset, maximum };
        self.host.report_scroll(list, position).unwrap();
        self.draw();
    }

    fn press(&mut self, name: &str) {
        let node = named_control(&self.host, name);
        self.host.press(node).unwrap();
        self.draw();
    }

    fn log(&self) -> String {
        self.host.text("log").unwrap()
    }
}

fn named_control(host: &Host, name: &str) -> u32 {
    let shown = host.presented().unwrap();
    let mut controls = shown.controls.iter().map(|c| c.node);
    controls
        .find(|&node| host.snapshot().content_name(node).as_deref() == Some(name))
        .unwrap()
}

/// Row 3 takes the pixels from 60 to 80 of the list, below a port of 60 pixels.
#[test]
fn a_row_reports_each_crossing_once_and_nothing_after_its_removal() {
    let mut list = Watched::new(LIST, "");
    // An edge that only touches the port is inside.
    assert_eq!(list.log(), " r+0");
    list.scroll(5.);
    list.press("Beat");
    list.scroll(15.);
    assert_eq!(list.log(), " r+0");
    list.scroll(81.);
    assert_eq!(list.log(), " r+0 r-0");
    list.scroll(82.);
    list.press("Beat");
    assert_eq!(list.log(), " r+0 r-0");
    list.scroll(75.);
    assert_eq!(list.log(), " r+0 r-0 r+0.25");
    list.press("Drop");
    list.scroll(200.);
    list.scroll(70.);
    assert_eq!(list.log(), " r+0 r-0 r+0.25");
}

#[test]
fn a_margin_moves_the_edges_of_the_port() {
    // Percentages of all four sides count from the width of the port.
    for (margin, first) in [
        ("0px 0px -20px 0px", " r-0"),
        ("0px 0px 10px 0px", " r+0.5"),
        ("0px 0px 5% 0px", " r+0.5"),
        ("0px -50%", " r-0"),
    ] {
        let margin = format!("intersect-margin=\"{margin}\"");
        assert_eq!(Watched::new(LIST, &margin).log(), first, "{margin}");
    }
}

/// The row starts 40 pixels below the shortened port, so it touches the port at 40.
#[test]
fn seeded_one_pixel_scrolls_reach_a_row_that_stays_mounted() {
    let mut list = Watched::new(LIST, r#"intersect-margin="0px 0px -40px 0px""#);
    list.scroll(39.);
    let rows = list.host.find("rows").unwrap();
    let mounted = |list: &Watched| list.host.snapshot().item(rows).unwrap().children.clone();
    let before = mounted(&list);
    assert_eq!(list.log(), " r-0");
    list.scroll(40.);
    assert_eq!(list.log(), " r-0 r+0");
    list.scroll(39.);
    assert_eq!(list.log(), " r-0 r+0 r-0");
    assert_eq!(mounted(&list), before);
}

#[test]
fn a_box_reports_in_a_plain_scroller_a_clip_and_the_window() {
    let row = |name: &str, width: u32| {
        format!("column width={width} height=40 flex-shrink=0 intersect=seen(\"{name}\"):\n            text \"{name}\"")
    };
    let across = format!(
        "scroll id=\"rows\" overflow-x=\"auto\" overflow-y=\"hidden\" width=100 height=40 flex-shrink=0:\n        row width=160 height=40 flex-shrink=0:\n          {}\n          {}",
        row("a", 40),
        row("b", 120)
    );
    let mut strip = Watched::new(&across, "");
    assert_eq!(strip.log(), " a+1 b+0.5");
    strip.scroll(40.);
    assert_eq!(strip.log(), " a+1 b+0.5");
    strip.scroll(41.);
    strip.scroll(40.);
    assert_eq!(strip.log(), " a+1 b+0.5 a-0 a+0");
    // A box that hides its overflow is a viewport too, and does not scroll.
    let hidden = "column height=20 overflow=\"hidden\" flex-shrink=0:\n        column height=30 flex-shrink=0 intersect=seen(\"h\"):\n          text \"h\"";
    assert_eq!(Watched::new(hidden, "").log(), format!(" h+{}", 20. / 30.));
    let window = "column height=30 margin-top=400 intersect=seen(\"w\"):\n        text \"w\"";
    assert_eq!(Watched::new(window, "").log(), " w-0");
}

/// The list as the window gets it.
fn control(list: &Watched, observed: bool) -> Control {
    let node = list.host.find("rows").unwrap();
    let (_, controls, _) = project::<false>(
        &mut Vec::new(),
        &list.host.surface(),
        None,
        &Visits::default(),
        false,
        &HashMap::new(),
        Pictures {
            observed,
            ..Default::default()
        },
        #[cfg(feature = "world-trial")]
        &mut Receipt::default(),
    )
    .unwrap();
    let mut controls = controls.into_iter();
    controls.find(|c| c.target.node == node).unwrap()
}

/// The native scroll port of the list, and what it sends.
fn native(list: &Watched, observed: bool) -> (scroll::Scroll, Target, mpsc::Receiver<Action>) {
    let control = control(list, observed);
    let (sender, sent) = mpsc::channel();
    let scroll = scroll::Scroll::new(control.target, sender);
    scroll.apply(control.port.as_ref().unwrap());
    scroll.window.allocate(200, 60, -1, None);
    (scroll, control.target, sent)
}

/// The engine does not follow such a scroller. The pictures in it need to know where it is, also
/// one that appears after it moved.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_scroller_with_pictures_tells_each_quarter_of_its_view() {
    let list = Watched::new(
        r#"scroll id="rows" height=60 flex-shrink=0:
        view height=400 flex-shrink=0"#,
        "",
    );
    let (scroll, target, sent) = native(&list, false);
    assert!(sent.try_recv().is_err());
    let mut port = control(&list, false).port.unwrap();
    port.pictured = true;
    scroll.window.vadjustment().set_value(200.);
    assert!(sent.try_recv().is_err(), "there is no picture");
    scroll.apply(&port);
    let steps = [
        (200., true),
        (205., false),
        (190., false),
        (215., true),
        (229., false),
        (300., true),
    ];
    for (offset, told) in steps {
        scroll.window.vadjustment().set_value(offset);
        let heard = match sent.try_recv() {
            Ok(Action::Scrolled(t, at)) => {
                assert!(t == target && at == Some([0., offset as f32]));
                true
            }
            _ => false,
        };
        assert_eq!(heard, told, "at {offset}");
        assert!(sent.try_recv().is_err());
    }
    // The port of a page that comes back starts at its top.
    let (scroll, _, sent) = native(&list, false);
    scroll.apply(&port);
    let first = sent.try_recv();
    assert!(matches!(
        first,
        Ok(Action::Scrolled(_, Some([left, top]))) if left == 0. && top == 0.
    ));
}

/// The same steps from the native scroll port, which a list with such a row reports one by one.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_native_scroller_reports_every_pixel_to_a_list_with_such_a_row() {
    let mut list = Watched::new(LIST, r#"intersect-margin="0px 0px -40px 0px""#);
    list.scroll(39.);
    let (scroll, target, sent) = native(&list, true);
    let before = list.log();
    for offset in [19., 20., 21., 40., 39.] {
        scroll.window.vadjustment().set_value(offset);
        let Ok(Action::Scroll(_, position)) = sent.try_recv() else {
            panic!("no report at {offset}")
        };
        list.scroll(position.offset);
        let at = list.host.engine().probe_window_position(target.node);
        assert_eq!(at.unwrap().offset, offset);
    }
    assert_eq!(list.log(), format!("{before} r+0 r-0"));
}

/// The worker tells an element once a frame shows it, and again only after it crosses an edge.
#[test]
fn seeded_worker_reports_a_crossing_after_the_frame_that_shows_it() {
    let source = ROWS.replace("LIST", LIST).replace("MARGIN", "");
    let host = open(contract::compile(&source).unwrap());
    let list = host.find("rows").unwrap();
    let target = Target {
        visit: 1,
        node: list,
        generation: host.snapshot().item(list).unwrap().node.generation,
    };
    let to = |offset| {
        Action::Scroll(
            target,
            ScrollPosition {
                offset,
                maximum: 3940.,
            },
        )
    };
    let frames = replies(
        host,
        [
            Action::Presented(1),
            Action::Presented(2),
            to(19.),
            to(20.),
            // The list mounts more rows below here.
            to(21.),
            Action::Presented(3),
            to(81.),
            Action::Presented(4),
            Action::Presented(5),
            Action::End,
        ],
    );
    let log = |frame: &Frame| {
        let shown = |c: &&Control| c.meta.test_id.as_deref() == Some("log");
        frame.controls.iter().find(shown).map(|c| c.title.clone())
    };
    let mut logs: Vec<_> = frames.iter().map(|f| log(f).unwrap_or_default()).collect();
    logs.dedup();
    assert_eq!(logs, ["", "r+0", "r+0 r-0"]);
    let quiet = |frame: &Frame| {
        let list = frame.controls.iter().find(|c| c.target.node == list);
        list.unwrap().port.as_ref().unwrap().quiet
    };
    assert_eq!(quiet(&frames[0]), None);
    assert!(frames[0].observed);
}

/// The window has 200 pixels, so what starts at most 400 below it is within two.
#[test]
fn seeded_a_picture_is_near_within_some_windows_or_until_it_has_a_size() {
    let photos = |sizes: &[&str]| -> String {
        let photo = |size: &&str| {
            format!("\n        image \"https://photos.example/\" width=100 {size} flex-shrink=0")
        };
        sizes.iter().map(photo).collect()
    };
    let near = |page: &Watched, at, moved: &[(u32, u32)]| -> Vec<bool> {
        let surface = page.host.surface();
        // Nobody can tell what these show.
        let moved = moved
            .iter()
            .map(|&scroller| (Some(scroller), None))
            .collect();
        let near = |row| crate::desktop::worker::intersect::near(&surface, row, at, &moved, 2.);
        surface.media.unwrap().images.iter().map(near).collect()
    };
    let sizes = [&["height=190"; 6][..], &[""]].concat();
    let list = r#"scroll id="rows" height=200 flex-shrink=0:"#.to_owned();
    let page = Watched::new(&(list + &photos(&sizes)), "");
    let shown = [true, true, true, true, false, false, true];
    assert_eq!(near(&page, [0.; 2], &[]), shown);
    let list = page.host.find("rows").unwrap();
    let list = page.host.snapshot().item(list).unwrap().node;
    let moved = [(list.node, list.generation)];
    assert_eq!(near(&page, [0.; 2], &moved), [true; 7]);
    // The window itself scrolls a page without a scroller, which is taller than it.
    let page = Watched::new(
        &format!("column flex-shrink=0:{}", photos(&["height=900"; 2])),
        "",
    );
    assert_eq!(near(&page, [0.; 2], &[]), [true, false]);
    assert_eq!(near(&page, [0., 600.], &[]), [true, true]);
    // A fixed box stays where the window has it.
    let bar = "\n        column position=\"fixed\" top=0 left=0:";
    let photo = photos(&["height=40"]).replace('\n', "\n  ");
    let page = Watched::new(
        &format!(
            "column flex-shrink=0:{}{bar}{photo}",
            photos(&["height=900"; 2])
        ),
        "",
    );
    assert_eq!(near(&page, [0., 5000.], &[]), [false, false, true]);
    // A box that cuts its content off is a viewport too, and is as far away as its own place.
    let card = "\n        column height=900 flex-shrink=0 overflow=\"hidden\":";
    let photo = photos(&["height=900"]).replace('\n', "\n  ");
    let page = Watched::new(
        &format!("column flex-shrink=0:{}", [card, &photo].concat().repeat(2)),
        "",
    );
    assert_eq!(near(&page, [0.; 2], &[]), [true, false]);
}

/// A sticky heading stays at the top of the port until its section leaves.
#[test]
fn seeded_a_pinned_heading_stays_in_view_with_what_it_holds() {
    let list = r#"scroll id="rows" height=60 flex-shrink=0:
        column height=100 flex-shrink=0:
          column position="sticky" top=0 height=20 flex-shrink=0 intersect=seen("h"):
            view width=20 height=20 intersect=seen("in")
        view height=400 flex-shrink=0"#;
    let mut page = Watched::new(list, "");
    assert_eq!(page.log(), " h+1 in+1");
    for offset in [21., 80., 99.] {
        page.scroll(offset);
        assert_eq!(page.log(), " h+1 in+1", "{offset}");
    }
    page.scroll(101.);
    assert_eq!(page.log(), " h+1 in+1 h-0 in-0");
}

/// The window scrolls a page that is taller than itself, without a scroller of the app.
#[cfg(feature = "commands")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_element_below_the_window_reports_when_the_page_scrolls_to_it() {
    let source = r#"component App:
  state log = "none"
  action seen(e: IntersectionObserverEntry):
    log = log + (e.isIntersecting ? " in" : " out")
  view:
    column width=300 height=3000:
      text log
      column width=40 height=20 margin-top=2000 intersect=seen:
        text "Mark"
      text "End" margin-top=900
"#;
    crate::desktop::layers::tests::in_window(
        "worker::tests::intersect::seeded_an_element_below_the_window_reports_when_the_page_scrolls_to_it",
        contract::compile(source).unwrap(),
        async {
            let hand = crate::desktop::layers::tests::Hand::opened("none out").await;
            let log = crate::desktop::layers::tests::labelled(hand.0.upcast_ref(), "none out");
            let page = log.unwrap().ancestor(gtk4::ScrolledWindow::static_type());
            let axis = page.and_downcast::<gtk4::ScrolledWindow>().unwrap();
            let axis = axis.vadjustment();
            axis.set_value(1900.);
            hand.shows("none out in").await;
            axis.set_value(1901.);
            axis.set_value(0.);
            hand.shows("none out in out").await;
            hand.0.close();
        },
    );
}

/// Pictures of 40 pixels each on a page, in a list of 60 pixels at its top, and in a row at the end
/// of that list.
const PICTURES: &str = r#"component App:
  view:
    column align-items="start":
      scroll id="rows" width=60 height=60 flex-shrink=0:
        column align-items="start":
          for i in range(30) key=i:
            image `row${i}` width=40 height=40 flex-shrink=0
          scroll id="across" width=60 height=40 flex-shrink=0 flex-direction="row":
            for i in range(30) key=i:
              image `item${i}` width=40 height=40 flex-shrink=0
      for i in range(30) key=i:
        image `page${i}` width=40 height=40 flex-shrink=0
      view position="sticky" top=0:
        image "pinned" width=40 height=40
      image "unsized"
"#;

struct Gallery {
    host: Host,
    images: Vec<exact_core_engine::ImageNodeRow>,
    moved: crate::desktop::worker::intersect::Moved,
    page: [f32; 2],
}

impl Gallery {
    fn open(source: &str) -> Self {
        let mut host = open(contract::compile(source).unwrap());
        host.frame().unwrap();
        let mut pictures = Self {
            images: host.engine.image_and_vector_rows().unwrap().0,
            host,
            moved: Default::default(),
            page: [0.; 2],
        };
        pictures.near(true);
        pictures
    }

    fn target(&self, name: &str) -> Target {
        let node = self.host.find(name).unwrap();
        let generation = self.host.snapshot().item(node).unwrap().node.generation;
        Target {
            node,
            generation,
            visit: 0,
        }
    }

    /// The pictures near the view, as `row0` or `page3`.
    fn near(&mut self, staged: bool) -> Vec<String> {
        let mut cache = raster::Cache::new(api::Images::default(), mpsc::channel().0);
        let surface = self.host.surface();
        self.moved
            .look(&mut cache, &surface, &self.images, self.page, staged);
        let mut near = self
            .images
            .iter()
            .map(|row| row.source.clone())
            .collect::<Vec<_>>();
        near.retain(|source| cache.nears(source));
        near.sort();
        near
    }

    /// Whether the window's worker would look again after `action`.
    fn hear(&mut self, action: Action) -> bool {
        if let Action::Page(at) = action {
            self.page = at;
        }
        self.moved.hear(&action, (200, 200)).unwrap()
    }
}

fn named(names: &[(&str, std::ops::RangeInclusive<u32>)]) -> Vec<String> {
    let each = names
        .iter()
        .flat_map(|(name, i)| i.clone().map(move |i| format!("{name}{i}")));
    let mut names = each
        .chain(["pinned".into(), "unsized".into()])
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// A picture that touches the edge of what is one window away is near.
#[test]
fn pictures_are_near_up_to_a_window_from_what_shows() {
    let mut window = Gallery::open(PICTURES);
    let start = named(&[("row", 0..=6), ("page", 0..=8)]);
    assert_eq!(window.near(true), start);
    assert!(!window.hear(Action::Page([0., 49.])));
    assert!(window.hear(Action::Page([0., 600.])));
    // The list is more than a window above the view.
    assert_eq!(window.near(false), named(&[("page", 8..=23)]));
    assert!(window.hear(Action::Page([0., 0.])));
    assert_eq!(window.near(false), start);
    let (rows, across) = (window.target("rows"), window.target("across"));
    assert!(window.hear(Action::Scrolled(rows, Some([0., 1160.]))));
    let end = [("row", 23..=29), ("item", 0..=6), ("page", 0..=8)];
    assert_eq!(window.near(false), named(&end));
    // Nobody can tell which of them this shows.
    assert!(window.hear(Action::Scrolled(across, None)));
    let all = [("row", 23..=29), ("item", 0..=29), ("page", 0..=8)];
    assert_eq!(window.near(false), named(&all));
}

/// Between two looks at every picture, a look at the closest ones finds the same.
#[test]
fn a_short_look_finds_what_a_whole_one_does() {
    let window = Gallery::open(PICTURES);
    let (rows, across) = (window.target("rows"), window.target("across"));
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) % below
    };
    let mut looks = 0;
    let mut window = Gallery::open(PICTURES);
    let mut places = [0f32; 3];
    for _ in 0..4000 {
        let i = random(3) as usize;
        let step = [30, 150, 900][random(3) as usize];
        let most = [1400, 1180, 1140][i] as f32;
        places[i] = (places[i] + random(2 * step + 1) as f32 - step as f32).clamp(0., most);
        let (scroller, at) = match i {
            0 => (None, [0., places[0]]),
            1 => (Some(rows), [0., places[1]]),
            _ => (Some(across), [places[2], 0.]),
        };
        let action = match scroller {
            None => Action::Page(at),
            Some(target) => {
                // The engine follows only some scrollers.
                if random(2) == 0 {
                    let (offset, maximum) = (places[i].into(), most.into());
                    let position = ScrollPosition { offset, maximum };
                    window.host.report_scroll(target.node, position).unwrap();
                    assert!(!window.hear(Action::Scroll(target, position)));
                }
                Action::Scrolled(target, Some(at))
            }
        };
        if window.hear(action) {
            looks += 1;
            let whole = window.moved.clone();
            let short = window.near(false);
            let kept = std::mem::replace(&mut window.moved, whole);
            assert_eq!(short, window.near(true), "at {places:?}");
            window.moved = kept;
        }
    }
    assert!(looks > 1000, "{looks}");
}

/// The window can scroll before a frame shows that some pictures are gone.
#[test]
fn a_look_after_pictures_left_finds_those_that_stay() {
    let source = r#"component App:
  state all = true
  action fewer():
    all = false
  view:
    column align-items="start":
      button press=fewer:
        text "Fewer"
      for i in range(all ? 30 : 12) key=i:
        image `page${i}` width=40 height=40 flex-shrink=0
"#;
    let mut window = Gallery::open(source);
    window.hear(Action::Page([0., 200.]));
    assert!(window.near(false).contains(&"page12".into()));
    let button = named_control(&window.host, "Fewer");
    window.host.press(button).unwrap();
    window.host.frame().unwrap();
    window.images = window.host.engine.image_and_vector_rows().unwrap().0;
    assert_eq!(window.images.len(), 12);
    window.hear(Action::Page([0., 100.]));
    assert_eq!(window.near(false).len(), 12);
    // The list can be ahead of the scene.
    window.images.truncate(3);
    window.hear(Action::Page([0., 200.]));
    assert_eq!(window.near(false).len(), 3);
}
