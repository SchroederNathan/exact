//! Plays HLS streams from a server on this computer and reads what the player asks it for. Each
//! segment is two seconds of blue at one resolution, and the smaller rendition is listed first.
use super::{
    player::{Player, Said},
    stream::{Guide, Rates, Room},
    tests::{number, part, NUMBERS},
};
use exact_core_engine::VideoFacts;
use exact_plan::EventKind::{self, *};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::{
        mpsc::{channel, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const SMALL: &str =
    "#EXT-X-STREAM-INF:CODECS=\"avc1.42c01e,mp4a.40.2\",BANDWIDTH=900000,RESOLUTION=640x360\n360.m3u8\n";
const LARGE: &str = "#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080\n1080.m3u8\n";
/// The same renditions with averages that match the files.
const SMALL_MEAN: &str =
    "#EXT-X-STREAM-INF:BANDWIDTH=900000,AVERAGE-BANDWIDTH=70000,RESOLUTION=640x360\n360.m3u8\n";
const LARGE_MEAN: &str =
    "#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=200000,BANDWIDTH=6000000,RESOLUTION=1920x1080\n1080.m3u8\n";
const WHOLE: [f64; 2] = [0., f64::INFINITY];
const CONTAIN: u32 = 2;

fn segment(height: u32) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apple/tool/tests/video");
    let file = format!("{folder}/{height}.ts.gz");
    let out = Command::new("gzip").args(["-dc", &file]).output().unwrap();
    assert!(out.status.success());
    out.stdout
}

/// Answers a file below `/data/` for the server at an address with its type and its bytes.
type Data = fn(&str, &str) -> Option<(&'static str, Vec<u8>)>;

pub(in crate::desktop) struct Server {
    pub address: String,
    pub asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Serves streams of `segments` segments. Below `/slow`, the large ones come slower than they
    /// play. Below `/late`, the fourth one comes after the others have played. Below
    /// `/second`, a player gets segments only once it has asked for the master twice. Below `/turned`, the
    /// large rendition is listed first. Below `/broken`, the fourth segment and the ones after it are missing.
    /// Below `/long`, the master is over 128 KiB. Below `/brisk` and `/crawl`, the master has averages, which
    /// the connection carries with ease below `/brisk` and not below `/crawl`.
    fn open(segments: usize) -> Self {
        Self::with(segments, |_, _| None)
    }

    pub fn with(segments: usize, data: Data) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (log, own) = (asked.clone(), address.clone());
        let files = Arc::new([segment(360), segment(1080)]);
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let (log, files, own) = (log.clone(), files.clone(), own.clone());
                std::thread::spawn(move || {
                    let data = |file: &str| data(&own, file);
                    answer(socket.unwrap(), segments, &log, &files, &data);
                });
            }
        });
        Self { address, asked }
    }

    /// The heights of the segments that the player has asked for, in order.
    pub fn heights(&self) -> Vec<u32> {
        let asked = self.asked.lock().unwrap();
        let heights = asked.iter().filter_map(|path| {
            let file = path.rsplit('/').next()?.strip_suffix(".ts")?;
            file.split('-').next()?.parse().ok()
        });
        heights.collect()
    }
}

fn answer(
    socket: TcpStream,
    segments: usize,
    log: &Mutex<Vec<String>>,
    files: &[Vec<u8>; 2],
    data: &dyn Fn(&str) -> Option<(&'static str, Vec<u8>)>,
) {
    let mut lines = BufReader::new(&socket).lines().map_while(Result::ok);
    let Some(path) = lines
        .next()
        .and_then(|line| Some(line.split(' ').nth(1)?.to_owned()))
    else {
        return;
    };
    let headers: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
    let from = headers.iter().find_map(|line| {
        let line = line.to_ascii_lowercase();
        let (from, _) = line.strip_prefix("range: bytes=")?.split_once('-')?;
        from.parse::<usize>().ok()
    });
    let masters = {
        let mut log = log.lock().unwrap();
        log.push(path.clone());
        log.iter().filter(|p| p.ends_with("master.m3u8")).count()
    };
    let file = path.rsplit('/').next().unwrap();
    let height = file.split(['-', '.']).next().unwrap();
    let (kind, body) = if let Some(found) = path.strip_prefix("/data/").and_then(data) {
        found
    } else if file == "master.m3u8" {
        let order = match path.split('/').nth(1) {
            Some("turned") => [LARGE, SMALL],
            Some("brisk" | "crawl") => [SMALL_MEAN, LARGE_MEAN],
            _ => [SMALL, LARGE],
        };
        let comment = match path.starts_with("/long/") {
            true => format!("# {}\n", "-".repeat(128 << 10)),
            false => String::new(),
        };
        let master = format!("#EXTM3U\n{}{comment}", order.concat());
        ("application/vnd.apple.mpegurl", master.into_bytes())
    } else if file.ends_with(".m3u8") {
        let mut list = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:2\n");
        for n in 0..segments {
            list += &format!("#EXT-X-DISCONTINUITY\n#EXTINF:2,\n{height}-{n}.ts\n");
        }
        list += "#EXT-X-ENDLIST\n";
        ("application/vnd.apple.mpegurl", list.into_bytes())
    } else if file.ends_with(".ts")
        && (masters > 1 || !path.starts_with("/second/"))
        && !(path.starts_with("/broken/")
            && ["-0.ts", "-1.ts", "-2.ts"]
                .iter()
                .all(|n| !file.ends_with(n)))
    {
        let file = &files[usize::from(height == "1080")];
        ("video/mp2t", file.clone())
    } else if file == "numbers.mp4" {
        ("video/mp4", std::fs::read(NUMBERS).unwrap())
    } else {
        if path.starts_with("/broken/") {
            // The player asks four times, and has to play before it gives up.
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = write!(
            &socket,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    };
    let status = match from {
        Some(from) => format!(
            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
            body.len() - 1,
            body.len()
        ),
        None => "200 OK".into(),
    };
    let body = &body[from.unwrap_or(0)..];
    let _ = write!(
        &socket,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if path.starts_with("/late/") && path.ends_with("-3.ts") {
        std::thread::sleep(Duration::from_secs(8));
    }
    // A segment that comes at once can fail in GStreamer (`RETRIES` in the player).
    let wait = Duration::from_millis(match path.split('/').nth(1) {
        Some("slow") if height == "1080" => 250,
        Some("crawl") if file.ends_with(".ts") => 100,
        _ => 10,
    });
    for piece in body.chunks(body.len().div_ceil(16)) {
        std::thread::sleep(wait);
        if (&socket).write_all(piece).is_err() {
            return;
        }
    }
}

struct Stream {
    player: Player,
    said: Receiver<Said>,
    events: Vec<(EventKind, Option<f64>)>,
    /// The sizes of the pictures, without repeats.
    sizes: Vec<(i32, i32)>,
    /// The numbers of the pictures, if the file is `numbers.mp4`.
    numbers: Vec<i32>,
}

impl Stream {
    fn open(uri: String, room: Option<(u32, u32)>, facts: VideoFacts) -> Self {
        let guide =
            room.map(|size| Guide::new(Room { size, fit: CONTAIN }, true, Rates::default()));
        Self::guided(uri, guide.unwrap_or_default(), facts)
    }

    fn guided(uri: String, guide: Guide, facts: VideoFacts) -> Self {
        let (tx, said) = channel();
        let player = Player::open(uri, guide, facts, move |said| drop(tx.send(said)));
        Self {
            player,
            said,
            events: Vec::new(),
            sizes: Vec::new(),
            numbers: Vec::new(),
        }
    }

    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            let left = Duration::from_secs(30).saturating_sub(start.elapsed());
            match self.said.recv_timeout(left) {
                Ok(Said::Event(kind, time)) => self.events.push((kind, time)),
                Ok(Said::Picture(picture)) => {
                    self.numbers.push(number(&picture));
                    if self.sizes.last() != Some(&picture.size) {
                        self.sizes.push(picture.size);
                    }
                }
                Err(_) => panic!("no {what}: {:?} {:?}", self.sizes, self.events),
            }
        }
    }

    fn heard(&self, kind: EventKind) -> usize {
        self.events.iter().filter(|event| event.0 == kind).count()
    }

    fn story(&self) -> Vec<EventKind> {
        let events = self.events.iter().map(|event| event.0);
        events
            .filter(|kind| !matches!(kind, Timeupdate | Durationchange))
            .collect()
    }
}

#[test]
fn seeded_a_stream_starts_at_the_sharpest_rendition_that_fits() {
    let full = Some((1920, 1080));
    std::thread::scope(|all| {
        for (list, room, height) in [
            ("plain", None, 360),
            ("plain", full, 1080),
            ("turned", None, 1080),
            ("turned", Some((1919, 1080)), 360),
            // The smallest one, if none fits.
            ("turned", Some((200, 100)), 360),
            // A box without a size makes no choice.
            ("turned", Some((0, 0)), 1080),
            // A master over the limit keeps the ordinary start.
            ("long", full, 360),
        ] {
            all.spawn(move || {
                let server = Server::open(2);
                let master = format!("{}/{list}/master.m3u8", server.address);
                let mut stream = Stream::open(master, room, part(WHOLE[0], WHOLE[1]));
                stream.until("end", |s| s.heard(Ended) > 0);
                // One request for each segment, so nothing loaded the first one again.
                let heights = server.heights();
                assert_eq!((heights[0], heights.len()), (height, 2), "{list} {room:?}");
                assert_eq!(stream.sizes[0].1, height as i32);
                assert_eq!(stream.story(), [Play, Playing, Pause, Ended]);
                assert!(stream.events.contains(&(Durationchange, Some(4.))));
                let asked = server.asked.lock().unwrap();
                let masters = asked.iter().filter(|path| path.ends_with("master.m3u8"));
                assert_eq!(masters.count(), 1, "{asked:?}");
            });
        }
    });
}

#[test]
fn seeded_a_stream_that_starts_sharp_still_goes_down_on_a_slow_connection() {
    let server = Server::open(3);
    let master = format!("{}/slow/master.m3u8", server.address);
    let mut stream = Stream::open(master, Some((1920, 1080)), part(WHOLE[0], WHOLE[1]));
    stream.until("end", |s| s.heard(Ended) > 0);
    // It can go up again when a small segment comes fast.
    assert_eq!(server.heights()[..2], [1080, 360]);
    assert_eq!(stream.sizes[..2], [(1920, 1080), (640, 360)]);
    assert_eq!(stream.story().last(), Some(&Ended));
    let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
    assert_eq!(last, Some(&(Timeupdate, Some(6.))));
}

/// The demuxer fails here for want of a segment. In a stream of one segment it can fail by itself.
#[test]
fn seeded_a_stream_that_fails_before_it_plays_is_opened_again() {
    let server = Server::open(1);
    let master = format!("{}/second/master.m3u8", server.address);
    let mut stream = Stream::open(master, Some((1920, 1080)), part(WHOLE[0], WHOLE[1]));
    stream.until("end", |s| s.heard(Ended) > 0);
    assert_eq!(stream.story(), [Play, Playing, Pause, Ended]);
    assert_eq!(stream.sizes, [(1920, 1080)]);
}

#[test]
fn seeded_a_stream_waits_for_its_data_and_goes_on() {
    // The player starts once it has about three seconds.
    let server = Server::open(4);
    let master = format!("{}/late/master.m3u8", server.address);
    let mut stream = Stream::open(master, None, part(WHOLE[0], WHOLE[1]));
    stream.until("end", |s| s.heard(Ended) > 0);
    assert_eq!(stream.story(), [Play, Playing, Playing, Pause, Ended]);
    let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
    assert_eq!(last, Some(&(Timeupdate, Some(8.))));
}

#[test]
fn seeded_a_stream_plays_at_double_speed_from_its_start_or_later() {
    let whole = |rate| VideoFacts {
        rate,
        ..part(WHOLE[0], WHOLE[1])
    };
    std::thread::scope(|all| {
        for first in [1., 2.] {
            all.spawn(move || {
                let server = Server::open(5);
                let master = format!("{}/plain/master.m3u8", server.address);
                let mut stream = Stream::open(master, None, whole(first));
                stream.until("start", |s| s.heard(Playing) > 0);
                let start = Instant::now();
                stream.player.follow(whole(2.));
                stream.until("end", |s| s.heard(Ended) > 0);
                assert!(start.elapsed() < Duration::from_secs(9), "{first}");
                assert_eq!(stream.heard(Ended) + stream.heard(Error), 1);
                let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
                assert_eq!(last, Some(&(Timeupdate, Some(10.))));
            });
        }
    });
}

#[test]
fn seeded_a_stream_repeats_a_part_and_goes_to_the_next() {
    let server = Server::open(2);
    let master = format!("{}/plain/master.m3u8", server.address);
    let mut facts = part(0.5, 1.);
    facts.repeats = true;
    let mut stream = Stream::open(master, None, facts);
    let rounds = |s: &Stream| {
        let times = s.events.iter().filter(|event| event.0 == Timeupdate);
        let times: Vec<_> = times.map(|event| event.1.unwrap()).collect();
        assert!(
            times.iter().all(|time| (0.5..=1.).contains(time)),
            "{times:?}"
        );
        times.windows(2).filter(|pair| pair[1] < pair[0]).count()
    };
    stream.until("third round", |s| rounds(s) > 1);
    assert_eq!(stream.heard(Ended), 0);
    // Each round loads its part again.
    assert!(stream.heard(Playing) > 1, "{:?}", stream.events);
    stream.player.follow(part(3., 3.5));
    stream.until("end", |s| s.heard(Ended) > 1);
    let last = stream.events.iter().rfind(|event| event.0 == Timeupdate);
    assert_eq!(last, Some(&(Timeupdate, Some(3.5))));
}

#[test]
fn seeded_a_stream_that_the_server_lacks_fails_once() {
    let server = Server::open(1);
    let missing = format!("{}/plain/none", server.address);
    let mut stream = Stream::open(missing, None, part(WHOLE[0], WHOLE[1]));
    stream.until("error", |s| s.heard(Error) > 0);
    assert_eq!(stream.story(), [Error]);
}

#[test]
fn seeded_a_stream_that_fails_while_it_plays_stops_and_says_so_once() {
    let server = Server::open(6);
    let master = format!("{}/broken/master.m3u8", server.address);
    let mut stream = Stream::open(master, None, part(WHOLE[0], WHOLE[1]));
    stream.until("error", |s| s.heard(Error) > 0);
    // Whatever else the failed pipeline has reported is heard by now.
    std::thread::sleep(Duration::from_secs(2));
    while let Ok(said) = stream.said.try_recv() {
        if let Said::Event(kind, time) = said {
            stream.events.push((kind, time));
        }
    }
    assert_eq!(stream.story(), [Play, Playing, Error]);
}

#[test]
fn seeded_a_file_from_the_web_shows_only_what_the_app_asks_for_while_it_opens() {
    let server = Server::open(1);
    let file = format!("{}/numbers.mp4", server.address);
    for moves in [false, true] {
        let mut stream = Stream::open(file.clone(), None, part(WHOLE[0], WHOLE[1]));
        let first = match moves {
            true => {
                stream.player.seek(3.);
                3
            }
            false => {
                stream.player.follow(part(1., 2.));
                1
            }
        };
        stream.until("end", |s| s.heard(Ended) > 0);
        assert_eq!(stream.story(), [Play, Playing, Pause, Ended]);
        assert_eq!(stream.numbers[0], first * 30, "{:?}", stream.numbers);
        let mut times = stream.events.iter().filter(|event| event.0 == Timeupdate);
        let end = f64::from(first) + 1.;
        assert!(times.all(|event| (f64::from(first)..=end).contains(&event.1.unwrap())));
    }
}

#[test]
fn seeded_a_stream_starts_at_what_the_last_one_measured() {
    let rates = Rates::default();
    let server = Server::open(3);
    let room = Room {
        size: (1920, 1080),
        fit: CONTAIN,
    };
    // Nothing is measured before the first one. The last follows a fast transfer.
    for (list, height) in [("crawl", 1080), ("brisk", 360), ("brisk", 1080)] {
        let before = server.heights().len();
        let master = format!("{}/{list}/master.m3u8", server.address);
        let guide = Guide::new(room, true, rates.clone());
        let mut stream = Stream::guided(master, guide, part(WHOLE[0], WHOLE[1]));
        // The demuxer reports a rate before it asks for the next segment.
        stream.until("second segment", |_| server.heights().len() > before + 1);
        drop(stream);
        assert_eq!(server.heights()[before], height, "{list}");
    }
}

#[test]
fn seeded_a_stream_needs_more_of_the_measured_rate_at_double_speed() {
    let room = Room {
        size: (1920, 1080),
        fit: CONTAIN,
    };
    std::thread::scope(|all| {
        // 1080p needs 200 kbit/s, which is 500 of the measured rate at double speed.
        for (rate, measured, height) in
            [(1., 300_000, 1080), (2., 300_000, 360), (2., 600_000, 1080)]
        {
            all.spawn(move || {
                let (server, rates) = (Server::open(2), Rates::default());
                rates.record(Instant::now(), measured);
                let master = format!("{}/brisk/master.m3u8", server.address);
                let facts = VideoFacts {
                    rate,
                    ..part(WHOLE[0], WHOLE[1])
                };
                let mut stream = Stream::guided(master, Guide::new(room, true, rates), facts);
                stream.until("picture", |s| !s.sizes.is_empty());
                assert_eq!(server.heights()[0], height, "{rate} {measured}");
            });
        }
    });
}

#[test]
fn seeded_a_stream_goes_no_higher_than_its_box_shows() {
    let open = |size, rate| {
        let server = Server::open(12);
        let master = format!("{}/brisk/master.m3u8", server.address);
        let guide = Guide::new(Room { size, fit: CONTAIN }, false, Rates::default());
        let facts = VideoFacts {
            rate,
            ..part(WHOLE[0], WHOLE[1])
        };
        (server, guide.clone(), Stream::guided(master, guide, facts))
    };
    let asks = |server: &Server, what: &str, ready: &dyn Fn(&[u32]) -> bool| {
        let start = Instant::now();
        while !ready(&server.heights()) {
            let heights = server.heights();
            assert!(start.elapsed().as_secs() < 30, "no {what}: {heights:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    std::thread::scope(|all| {
        all.spawn(|| {
            let (server, guide, _stream) = open((640, 360), 1.);
            asks(&server, "third segment", &|heights| heights.len() > 2);
            assert!(!server.heights().contains(&1080));
            // The window fills the screen. A box without a size changes nothing.
            guide.fit(Room {
                size: (1920, 1080),
                fit: CONTAIN,
            });
            guide.fit(Room {
                size: (0, 0),
                fit: CONTAIN,
            });
            asks(&server, "1080p", &|heights| heights.contains(&1080));
        });
        all.spawn(|| {
            // The demuxer divides the limit by the speed, which it hears of after its first segments.
            let (server, _guide, _stream) = open((1920, 1080), 2.);
            asks(&server, "sharp end", &|_| {
                let asked = server.asked.lock().unwrap();
                asked.iter().any(|path| path.ends_with("/1080-11.ts"))
            });
        });
    });
}
