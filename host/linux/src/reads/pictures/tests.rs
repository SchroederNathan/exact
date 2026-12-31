use crate::reads::Reads;
use crate::Host;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);
pub(crate) const GRID: &str = r#"source thumb(id: string, token: string) -> Image:
  url "ORIGIN/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "one"
  state token = "ana"
  state page = 0
  derive shown = page < 20 && token != "" ? range(10).map(i => `ok-${page * 10 + i}`) : []
  resource pictures = thumb(id, token) for id in shown
  derive there = shown.filter((id, i) => (pictures.at(i)?.width ?? 0) == 3).length
  action turn:
    page = page + 1
  action leave:
    userId = ""
    token = ""
  view:
    column:
      text `${there} of page ${page}` testId="there"
      for id, i in shown key=id:
        image (pictures.at(i)?.src ?? "") alt=id width=8 height=8
      button "Next" press=turn testId="turn"
      button "Sign out" press=leave testId="leave"
"#;

const ONE: &str = r#"source thumb(id: string, token: string) -> Image:
  url "ORIGIN/{id}"
  header "Authorization" "Bearer {token}"

component App:
  resource picture = thumb("PATH", "TOKEN")
  view:
    column:
      text (match failure(picture) { case some(f) => f.code, case none => `${picture.width}` }) testId="end"
"#;

fn webp() -> Vec<u8> {
    let mut file = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut file)
        .encode(&[208; 24], 3, 2, image::ExtendedColorType::Rgba8)
        .unwrap();
    file
}

/// A PNG of 3 by 2 whose frame is whole and whose pixels are not.
fn damaged() -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 3, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[208; 24]).unwrap();
    writer.finish().unwrap();
    let pixels = file.windows(4).position(|name| name == b"IDAT").unwrap() + 4;
    file[pixels..pixels + 8].fill(0);
    file
}

/// The boxes of a HEIC of 3 by 2, without its pixels.
const HEIC: &[u8] = b"\0\0\0\x10ftypheic\0\0\0\0\
    \0\0\0\x1cmeta\0\0\0\x14ispe\0\0\0\0\0\0\0\x03\0\0\0\x02";

/// A server of pictures for the bearer of `ana`.
pub(crate) fn serve() -> String {
    counted().0
}

fn counted() -> (String, Receiver<()>) {
    let (record, requests) = mpsc::channel();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for peer in server.incoming().map_while(Result::ok) {
            let record = record.clone();
            std::thread::spawn(move || {
                let mut lines = BufReader::new(&peer).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                let head: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
                let signed = head.iter().any(|line| {
                    line.eq_ignore_ascii_case("authorization: bearer ana")
                        || line.eq_ignore_ascii_case("authorization: bearer renewed")
                });
                let path = first.split(' ').nth(1).unwrap_or_default();
                let _ = record.send(());
                let (status, body) = match path {
                    _ if !signed && path != "/public" => ("401 Unauthorized", b"{}".to_vec()),
                    "/private" => ("200 OK\r\nCache-Control: private, no-store", webp()),
                    "/expired" => ("200 OK\r\nCache-Control: private, max-age=0", webp()),
                    "/quoted" => ("200 OK\r\nCache-Control: max-age=\"0\"", webp()),
                    "/validate" => ("200 OK\r\nCache-Control: no-cache", webp()),
                    "/named" => (
                        "200 OK\r\nContent-Disposition: inline; filename=\"\u{e9}t\u{e9}.webp\"",
                        webp(),
                    ),
                    "/credential" => ("200 OK\r\nVary: Authorization", webp()),
                    "/vary" => ("200 OK\r\nVary: *", webp()),
                    "/svg" => (
                        "200 OK",
                        br#"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"/>"#
                            .to_vec(),
                    ),
                    "/html" => ("200 OK", b"<!doctype html><p>Sign in".to_vec()),
                    "/cut" => ("200 OK", webp()[..40].to_vec()),
                    "/damaged" => ("200 OK", damaged()),
                    "/heic" => ("200 OK", HEIC.to_vec()),
                    "/dot" => ("200 OK", b"DOT".to_vec()),
                    "/torn-dot" => ("200 OK", b"DOTtorn".to_vec()),
                    "/large-dot" => ("200 OK", [b"DOT".as_slice(), &[0; 8 << 20]].concat()),
                    "/large-heic" => ("200 OK", [HEIC, &vec![0; 8 << 20]].concat()),
                    "/moved" => ("302 Found\r\nLocation: /public", Vec::new()),
                    "/most" => ("200 OK", padded(super::MOST)),
                    "/more" => ("200 OK", padded(super::MOST + 2)),
                    _ => ("200 OK", webp()),
                };
                let length = body.len();
                let mut peer = &peer;
                let _ = write!(
                    peer,
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n"
                );
                let _ = peer.write_all(&body);
            });
        }
    });
    (origin, requests)
}

/// A picture of exactly `length` bytes. A reader skips the chunk that fills it.
fn padded(length: usize) -> Vec<u8> {
    let mut file = webp();
    let filling = length - file.len() - 8;
    file.extend(b"NONE");
    file.extend((filling as u32).to_le_bytes());
    file.resize(length, 0);
    file[4..8].copy_from_slice(&(length as u32 - 8).to_le_bytes());
    file
}

struct Window(Host<(), Reads>, Receiver<()>);

impl Window {
    fn open(source: &str) -> Self {
        Self::reading(contract::compile(source).unwrap(), Reads::open().unwrap())
    }

    fn reading(plan: exact_plan::Plan, http: Reads) -> Self {
        let mut host = Host::boot(plan, "/", (), http, (256, 144)).unwrap();
        let (wake, woken) = mpsc::channel();
        host.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        host.settle().unwrap();
        host.frame().unwrap();
        Self(host, woken)
    }

    /// A window of `ONE` at `path` that saves its picture below `root`.
    #[cfg(feature = "picture-cache")]
    fn one(root: &std::path::Path, origin: &str, path: &str) -> Self {
        let source = ONE
            .replace("ORIGIN", origin)
            .replace("PATH", path)
            .replace("TOKEN", "ana")
            .replace("  resource", "  state userId = \"one\"\n  resource")
            .replace("  view", "  action refetch:\n    refresh picture\n  action leave:\n    userId = \"\"\n  view")
            + "      button \"Again\" press=refetch testId=\"again\"\n      button \"Sign out\" press=leave testId=\"leave\"\n";
        let policy = exact_linux_api::PictureCache {
            account: "userId".into(),
            sources: vec!["thumb".into()],
        };
        let http = Reads::cached(root.join("pictures"), policy).unwrap();
        Self::reading(contract::compile(&source).unwrap(), http)
    }

    fn until(&mut self, what: &str, done: impl Fn(&Host<(), Reads>) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(&self.0) {
            let left = deadline.saturating_duration_since(Instant::now());
            (self.1.recv_timeout(left)).unwrap_or_else(|_| {
                panic!("{what}: {:?}, {} held", self.0.text("there"), self.held())
            });
            self.0.settle().unwrap();
            self.0.frame().unwrap();
        }
    }

    fn press(&mut self, name: &str) {
        let button = self.0.find(name).unwrap();
        self.0.press(button).unwrap();
        self.0.settle().unwrap();
        self.0.frame().unwrap();
    }

    fn held(&self) -> usize {
        self.0.pictures_held()
    }
}

#[test]
fn two_hundred_thumbnails_come_and_go() {
    let mut window = Window::open(&GRID.replace("ORIGIN", &serve()));
    all_pages(&mut window);
}

fn all_pages(window: &mut Window) {
    for page in 0..20 {
        let there = format!("10 of page {page}");
        window.until(&there, |host| host.text("there").as_deref() == Some(&there));
        assert_eq!(window.held(), 10, "page {page}");
        window.press("turn");
    }
    assert_eq!(window.held(), 0);
}

#[test]
fn signing_out_frees_the_pictures() {
    let mut window = Window::open(&GRID.replace("ORIGIN", &serve()));
    window.until("the first page", |host| {
        host.text("there").as_deref() == Some("10 of page 0")
    });
    window.press("leave");
    assert_eq!(window.held(), 0);
}

#[test]
fn a_reply_that_is_no_picture_fails_its_resource() {
    let origin = serve();
    let ends = |path: &str, token: &str, end: &str| {
        let source = ONE.replace("ORIGIN", &origin);
        let mut window = Window::open(&source.replace("PATH", path).replace("TOKEN", token));
        window.until(path, |host| {
            host.text("end").is_some_and(|text| text != "0")
        });
        assert_eq!(window.0.text("end").as_deref(), Some(end), "{path}");
        assert_eq!(window.held(), usize::from(end == "3"), "{path}");
    };
    ends("ok", "ana", "3");
    ends("most", "ana", "3");
    ends("more", "ana", "refused");
    for path in ["svg", "html", "cut", "damaged", "heic", "moved"] {
        ends(path, "ana", "error");
    }
    ends("ok", "bo", "error");
}

#[test]
fn the_codec_of_the_computer_reads_a_heic_of_at_most_8_mib() {
    for (path, end, held) in [("heic", "2", 1), ("large-heic", "error", 0)] {
        let http = Reads::open().unwrap();
        (http.pictures).decode_with(Box::new(|_| Ok((2, 3))));
        let source = ONE.replace("ORIGIN", &serve()).replace("PATH", path);
        let plan = contract::compile(&source.replace("TOKEN", "ana")).unwrap();
        let mut window = Window::reading(plan, http);
        window.until(path, |host| host.text("end").as_deref() == Some(end));
        assert_eq!(window.held(), held, "{path}");
    }
}

#[test]
#[cfg(feature = "picture-cache")]
fn a_new_token_after_restart_reuses_the_accounts_pictures() {
    use exact_linux_api as api;
    let (origin, requests) = counted();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("pictures");
    let manifest = r#"{"app":{"id":"org.example.photos","name":"Photos"},"host":{"linux":{"pictureCache":{"account":"userId","sources":["thumb"]}}}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let launch = |user: &str, token: &str, expected: usize| {
        let source = GRID
            .replace("ORIGIN", &origin)
            .replace("ana", token)
            .replace("\"one\"", &format!("\"{user}\""));
        let plan = contract::compile(&source).unwrap();
        let app = api::describe(root.path(), &plan, false).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::CachedReads);
        let (app, plan) = api::decode(&api::encode(&app, &plan).unwrap()).unwrap();
        let http = Reads::cached(dir.clone(), *app.images.cache.unwrap()).unwrap();
        let mut window = Window::reading(plan, http);
        all_pages(&mut window);
        assert_eq!(
            requests.try_iter().count(),
            expected,
            "GETs for {user} with {token}"
        );
        window
    };
    drop(launch("one", "ana", 200));
    drop(launch("one", "renewed", 0));
    let file = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|entry| entry.file_name() != "lock")
        .unwrap();
    std::fs::write(file.path(), damaged()).unwrap();
    drop(launch("one", "renewed", 1));
    drop(launch("two", "renewed", 200));
    let mut window = launch("one", "renewed", 0);
    window.press("leave");
    assert_eq!(window.held(), 0);
    drop(window);
    drop(launch("one", "ana", 200));
}

#[cfg(feature = "picture-cache")]
#[test]
fn a_server_can_forbid_reuse() {
    let (origin, requests) = counted();
    let root = tempfile::tempdir().unwrap();
    for path in [
        "private",
        "expired",
        "quoted",
        "vary",
        "validate",
        "credential",
    ] {
        for _ in 0..2 {
            let mut window = Window::one(root.path(), &origin, path);
            window.until(path, |host| host.text("end").as_deref() == Some("3"));
            assert_eq!(requests.try_iter().count(), 1, "{path}");
        }
    }
}

#[cfg(feature = "picture-cache")]
#[test]
fn an_unrelated_header_that_is_not_ascii_keeps_reuse() {
    let (origin, requests) = counted();
    let root = tempfile::tempdir().unwrap();
    for expected in [1, 0] {
        let mut window = Window::one(root.path(), &origin, "named");
        window.until("named", |host| host.text("end").as_deref() == Some("3"));
        assert_eq!(requests.try_iter().count(), expected);
    }
}

#[cfg(feature = "picture-cache")]
#[test]
fn a_refresh_asks_the_server_for_a_saved_picture() {
    let (origin, requests) = counted();
    let root = tempfile::tempdir().unwrap();
    let mut window = Window::one(root.path(), &origin, "ok");
    window.until("the picture", |host| {
        host.text("end").as_deref() == Some("3")
    });
    assert_eq!(requests.try_iter().count(), 1);
    window.press("again");
    // The refresh keeps the picture on screen, so wait for the request.
    requests.recv_timeout(WAIT).unwrap();
}

#[cfg(feature = "picture-cache")]
#[test]
fn a_second_copy_reads_without_the_store_and_still_empties_it() {
    let (origin, requests) = counted();
    let root = tempfile::tempdir().unwrap();
    let pictures = || {
        std::fs::read_dir(root.path().join("pictures"))
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().file_name() != "lock")
            .count()
    };
    let shown = |host: &Host<(), Reads>| host.text("end").as_deref() == Some("3");
    let mut first = Window::one(root.path(), &origin, "ok");
    first.until("the first copy", shown);
    let mut second = Window::one(root.path(), &origin, "ok");
    second.until("the second copy", shown);
    assert_eq!(requests.try_iter().count(), 2);
    assert_eq!(pictures(), 1);
    second.press("leave");
    assert_eq!(pictures(), 0);
}

#[test]
fn pictures_answered_during_submission_join_the_first_revision() {
    struct Immediate;
    impl crate::Http for Immediate {
        fn submit(
            &mut self,
            work: &exact_engine_api::Work<exact_core_engine::Capability>,
            answer: crate::HttpAnswer,
        ) {
            answer.give(exact_engine_api::Reply::Response {
                status: 200,
                headers: Vec::new(),
                body: format!(r#"{{"src":"{}","width":3,"height":2}}"#, work.url).into_bytes(),
            });
        }
    }
    let plan = contract::compile(&GRID.replace("ORIGIN", "https://images.example")).unwrap();
    let mut host: Host<(), Immediate> = Host::boot(plan, "/", (), Immediate, (256, 144)).unwrap();
    assert_eq!(host.text("there").as_deref(), Some("10 of page 0"));
    host.frame().unwrap();
    assert!(!host.stale());
}
