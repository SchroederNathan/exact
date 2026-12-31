//! The window's own copies of the pictures that a declared source answers (LLP 1162.003).
use super::*;
use crate::reads::pictures::tests::{serve, GRID};
use crate::reads::Reads;
use crate::Host;
use std::time::{Duration, Instant};

struct Window {
    host: Host<(), Reads>,
    http: Reads,
    cache: Cache,
    events: mpsc::Receiver<Action>,
    woken: mpsc::Receiver<()>,
}

impl Window {
    fn open(page: &str) -> Self {
        let plan = contract::compile(&page.replace("ORIGIN", &serve())).unwrap();
        let app = api::describe(std::path::Path::new("/"), &plan, false).unwrap();
        let http = Reads::open().unwrap();
        let links = api::desktop_links();
        let host = Host::boot_product(plan, "/", (), http.clone(), (360, 240), links).unwrap();
        let (wake, woken) = mpsc::channel();
        host.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        let (send, events) = mpsc::channel();
        let cache = Cache::new(app.images, send);
        Self {
            host,
            http,
            cache,
            events,
            woken,
        }
    }

    /// One turn of the window. How many images it draws.
    fn turn(&mut self) -> usize {
        for event in self.events.try_iter() {
            let Action::Image(url, serial, image) = event else {
                panic!("expected a picture")
            };
            self.cache.finish(url, serial, image);
        }
        self.host.settle().unwrap();
        self.host.frame().unwrap();
        let rows = self.host.engine.image_and_vector_rows().unwrap().0;
        let scene = self.host.snapshot();
        let (photos, _) = self.cache.resolve(&self.http, scene, &rows, 16.);
        photos
            .values()
            .filter(|photo| photo.asset.is_some())
            .count()
    }

    fn until(&mut self, page: usize) {
        let there = format!("10 of page {page}");
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.turn() != 10 || self.host.text("there").as_deref() != Some(&there) {
            assert!(Instant::now() < deadline, "{there}");
            // A picture arrives by either way, so neither wait can be long.
            let _ = self.woken.recv_timeout(Duration::from_millis(2));
        }
    }

    fn press(&mut self, name: &str) {
        let button = self.host.find(name).unwrap();
        self.host.press(button).unwrap();
    }

    /// The decoded pictures that the window keeps.
    fn kept(&self) -> usize {
        let ours = |url: &&String| url.starts_with(api::SOURCE_PICTURE);
        self.cache.current.keys().filter(ours).count()
    }
}

#[test]
fn a_window_draws_two_hundred_thumbnails_and_keeps_none() {
    let mut window = Window::open(GRID);
    for page in 0..20 {
        window.until(page);
        assert_eq!(window.kept(), 10, "page {page}");
        window.press("turn");
    }
    assert_eq!(window.turn(), 0);
    assert_eq!((window.kept(), window.host.pictures_held()), (0, 0));
}

/// The image stays in the page here, so only the released picture can empty it.
#[test]
fn an_image_does_not_outlive_the_picture_that_its_resource_let_go() {
    let source = GRID.replace(
        "for id, i in shown key=id:\n        image (pictures.at(i)?.src ?? \"\") alt=id",
        "for i in range(10) key=i:\n        image (pictures.at(i)?.src ?? \"\") alt=\"\"",
    );
    assert_ne!(source, GRID);
    let mut window = Window::open(&source);
    window.until(0);
    window.press("leave");
    assert_eq!(window.turn(), 0);
    assert_eq!((window.kept(), window.host.pictures_held()), (0, 0));
}

/// The app's module answers for what the computer cannot read, before the resource has its size.
#[test]
#[cfg(all(feature = "providers", not(feature = "uniform")))]
fn a_module_decodes_what_a_source_answers() {
    const PAGE: &str = r#"source thumb(id: string, token: string) -> Image:
  url "ORIGIN/{id}"
  header "Authorization" "Bearer {token}"

component App:
  resource dot = thumb("dot", "ana")
  resource heic = thumb("heic", "ana")
  resource torn = thumb("torn-dot", "ana")
  resource large = thumb("large-dot", "ana")
  resource html = thumb("html", "ana")
  resource damaged = thumb("damaged", "ana")
  resource webp = thumb("ok", "ana")
  view:
    column:
      text `${dot.width}x${dot.height} ${heic.width}x${heic.height} ${webp.width}x${webp.height}`
      text `${failed(torn)} ${failed(large)} ${failed(html)} ${failed(damaged)}`
      if !pending(dot):
        image dot.src alt="Dot" width=8 height=6
"#;
    let plan = contract::compile(&PAGE.replace("ORIGIN", &serve())).unwrap();
    let mut images = api::describe(std::path::Path::new("/"), &plan, false)
        .unwrap()
        .images;
    let (asked, asks) = mpsc::channel();
    let decoder: api::providers::Decoder = Arc::new(move |file, cover| {
        let reader = thread::current().name() == Some("exact-picture");
        asked.send((file.to_vec(), cover, reader)).unwrap();
        if api::heif(file) {
            return Some(Ok((dot((1, 1)), (3, 2))));
        }
        match file.strip_prefix(b"DOT")? {
            b"torn" => Some(Err("the rows end early".into())),
            _ => Some(Ok((dot(cover), (400, 300)))),
        }
    });
    images.folder = Some(Box::new(api::providers::Saved {
        reads: None,
        root: None,
        decoders: [("still".into(), decoder)].into(),
    }));

    let (send, mut frames) = unbounded();
    let (input, presenter) = mpsc::channel();
    let app = thread::spawn(move || {
        let size = [Action::Size(320, 240)];
        worker::tests::worker_frames(Options::default(), size, |mut channels| {
            channels.frames = send;
            input.send(channels.input.clone()).unwrap();
            let font = text::Font {
                row: 20.,
                edges: 0.,
                slider: 0.,
                round: true,
                theme: None,
            };
            let open = move |_: &exact_plan::Plan| Ok((images, (), Reads::open()?));
            worker::work::<false, _, _>(plan, false, Default::default(), open)(font, channels)
        })
        .map(drop)
    });
    let presenter = presenter.recv().unwrap();
    let (mut texts, mut shown) = (Vec::new(), None);
    // Each resource ends, so the wait does too.
    loop {
        let next = futures_util::StreamExt::next(&mut frames);
        let frame = glib::MainContext::new().block_on(next).unwrap().unwrap();
        let said = |c: &Control| (c.kind == Kind::Text).then(|| c.title.clone());
        texts = Some(frame.controls.iter().filter_map(said).collect())
            .filter(|said: &Vec<String>| !said.is_empty())
            .unwrap_or(texts);
        for photo in frame.controls.iter().filter_map(|c| c.photo.as_ref()) {
            if let Some(Asset::Pixels(image)) = &photo.asset {
                shown = Some(image.clone());
            }
        }
        presenter.send(Action::Presented(frame.receipt.id)).unwrap();
        let ended = texts.len() == 2 && texts[1] == "true true true true";
        let sized = ended && !texts[0].contains("0x0");
        if sized && shown.is_some() || ended && texts[0] == "0x0 0x0 3x2" {
            break;
        }
    }
    presenter.send(Action::End).unwrap();
    app.join().unwrap().unwrap();
    assert_eq!(texts[0], "400x300 3x2 3x2");
    let shown = shown.unwrap();
    assert_eq!(shown.natural, (400, 300));
    assert_eq!(saved::painted(&shown), [0, 0, 255]);

    // The workers of the pictures ask for the size alone. The window then asks for its box.
    let mut asks: Vec<_> = asks.try_iter().collect();
    asks.sort();
    let mut names: Vec<_> = asks
        .iter()
        .map(|(file, ..)| &file[..4.min(file.len())])
        .collect();
    names.dedup();
    assert_eq!(names, [b"\0\0\0\x10".as_slice(), b"<!do", b"DOT", b"DOTt"]);
    let dots = asks.iter().filter(|(file, ..)| file == b"DOT");
    let dots: Vec<_> = dots.map(|(_, cover, reader)| (*cover, *reader)).collect();
    assert_eq!(dots, [((1, 1), true), ((8, 6), false)]);
}

#[cfg(all(feature = "providers", not(feature = "uniform")))]
fn dot((width, height): (u32, u32)) -> api::Raster {
    let rgba = [0, 0, 255, 255].repeat((width * height) as usize);
    api::Raster {
        width,
        height,
        rgba,
    }
}
