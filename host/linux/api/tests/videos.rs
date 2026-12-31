//! Which videos a GTK window plays, and what an app hears about the others (LLP 1042).
use exact_linux_api::{
    describe,
    videos::{
        self,
        rendition::{best, most, renditions, Rates, Room},
    },
};
use std::time::{Duration, Instant};

/// Values of `object-fit`.
const FILL: u32 = 1;
const CONTAIN: u32 = 2;
const COVER: u32 = 3;
const NONE: u32 = 4;
const SCALE_DOWN: u32 = 5;

const HEAD: &str = "component App:
  state from = 0
  state to = 2.5
  state again = true
  state second = 0
  action next:
    from = 2.5
    to = 8.1
    again = false
  action skip:
    fastSeek(\"clip\", 3)
  action failed(why: string):
    again = why == \"\"
  action tick(t: number):
    second = t
  view:
    column:
";

fn check(view: &str) -> Result<Vec<String>, String> {
    let root = tempfile::tempdir().unwrap();
    let assets = root.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    for file in [
        "character.mp4",
        "a.mp4",
        "a.webm",
        "b.mov",
        "CAMERA.MP4",
        "a.png",
    ] {
        std::fs::write(assets.join(file), "clip").unwrap();
    }
    let plan = contract::compile(&format!("{HEAD}      {view}\n")).unwrap();
    describe(root.path(), &plan, false)?;
    Ok(videos::files(&plan).into_iter().collect())
}

#[test]
fn seeded_a_window_plays_parts_of_its_own_files() {
    let parts = r#"video "assets/character.mp4" id="clip" testId="clip" muted=true autoplay=true startTime=from endTime=to loop=again ended=next play=skip playing=tick pause=skip error=failed timeupdate=tick durationchange=tick controls=false volume=0.5 currentTime=1 aria-label="Wave" width=240 height=320 object-fit="cover" border-radius=12"#;
    assert_eq!(check(parts).unwrap(), ["assets/character.mp4"]);
    let two = r#"video (again ? "assets/a.webm" : "assets/b.mov") paused=true width=20 height=20"#;
    assert_eq!(check(two).unwrap(), ["assets/a.webm", "assets/b.mov"]);
    let camera = r#"video "assets/CAMERA.MP4" width=20 height=20"#;
    assert_eq!(check(camera).unwrap(), ["assets/CAMERA.MP4"]);
}

#[test]
fn seeded_a_window_plays_a_stream_and_starts_it_sharp() {
    for view in [
        r#"video "https://example.com/a.mp4" width=20 height=20"#,
        r#"video "https://example.com/clip/master.m3u8" -exact-video-start="best" width=20 height=20"#,
        r#"video "http://127.0.0.1:8080/master.m3u8" -exact-video-start="best" width=20 height=20"#,
        r#"video "http://[::1]:8080/master.m3u8" -exact-video-start="best" width=20 height=20"#,
        r#"video "https://example.com/clip/Master.M3U8?key=1" -exact-video-start="best" startTime=from endTime=to loop=again width=20 height=20"#,
    ] {
        assert!(check(view).unwrap().is_empty(), "{view}");
    }
    let mixed = r#"video (again ? "https://example.com/a.m3u8" : "assets/a.mp4") -exact-video-start="best" width=20 height=20"#;
    assert_eq!(check(mixed).unwrap(), ["assets/a.mp4"]);
}

#[test]
fn seeded_a_video_that_a_window_cannot_play_is_refused_with_its_repair() {
    for (view, repair) in [
        (r#"video "http://example.com/a.mp4""#, "https address"),
        (
            r#"video "assets/a.mp4" -exact-video-start="best""#,
            "Remove `-exact-video-start`",
        ),
        (
            r#"video "https://example.com/a.mp4" -exact-video-start="best""#,
            "Remove `-exact-video-start`",
        ),
        (r#"video "assets/../a.mp4""#, "app's own files"),
        (r#"video "assets/a.ogv""#, "app's own files"),
        (
            r#"video `https://example.com/${second}.mp4`"#,
            "Read the list that has the address",
        ),
        (r#"video "assets/c.mp4""#, "no file `assets/c.mp4`"),
        (
            r#"video (again ? "assets/a.mp4" : "assets/c.mp4")"#,
            "no file `assets/c.mp4`",
        ),
        (r#"video "assets/a.mp4" controls=true"#, "Remove `controls`"),
        (
            r#"video "assets/a.mp4" poster="assets/none.png""#,
            "assets/none.png",
        ),
        (
            r#"video "assets/a.mp4" poster="symbol:star-fill""#,
            "cannot be a symbol",
        ),
        (
            r#"video "assets/a.mp4" poster=(again ? "symbol:heart" : "assets/a.png")"#,
            "cannot be a symbol",
        ),
        (r#"video "assets/a.mp4" ratechange=next"#, "ratechange"),
        (r#"audio "assets/a.mp3""#, "audio"),
    ] {
        let refused = check(view).unwrap_err().to_lowercase();
        assert!(
            refused.contains(&repair.to_lowercase()),
            "{view}: {refused}"
        );
    }
}

const FEED: &str = "type Clip = { id: string, url: string, poster: string }
source feed() -> Clip[]:
  url \"https://media.example.com/feed.json\"
source files() -> string:
  url \"https://cdn.example.net/list.json\"
";

#[test]
fn seeded_an_address_from_data_plays_only_from_a_server_that_the_app_names() {
    let feed = |view: &str| {
        let view = format!("for clip in clips key=clip.id:\n        {view}");
        let head =
            format!("{FEED}component App:\n  resource clips = feed()\n  resource list = files()\n");
        let source = HEAD.replacen("component App:\n", &head, 1) + "      " + &view + "\n";
        contract::compile(&source).unwrap()
    };
    let plan = feed(
        r#"video clip.url poster=clip.poster playbackRate=2 -exact-video-start="best" width=20 height=20"#,
    );
    let folder = tempfile::tempdir().unwrap();
    describe(folder.path(), &plan, false).unwrap();
    assert!(videos::files(&plan).is_empty());
    assert!(videos::remote(&plan));
    let sources = videos::Sources::read(&plan);
    for (address, plays) in [
        ("https://media.example.com/clips/1.mp4", true),
        ("https://media.example.com/clips/1.m3u8?key=1", true),
        ("https://cdn.example.net/1.mp4", true),
        ("https://media.example.com:8443/1.mp4", false),
        ("https://media.example.com.evil.example/1.mp4", false),
        ("https://media.example.com@evil.example/1.mp4", false),
        ("http://media.example.com/1.mp4", false),
        ("https://example.com/1.mp4", false),
        ("assets/a.mp4", false),
        ("", false),
    ] {
        assert_eq!(sources.permit(address), plays, "{address}");
    }
}

#[test]
fn seeded_a_poster_from_data_leaves_the_icons_of_the_app_alone() {
    let folder = tempfile::tempdir().unwrap();
    let design = "forma feed\nicons\n  icon.edit = icon(sf \"hand.tap\", role \"pencil\")\n";
    std::fs::write(folder.path().join("app.forma"), design).unwrap();
    let entry = folder.path().join("app.contract");
    for icon in [
        r#""symbol:icon.edit""#,
        r#"(clip.url == "" ? "symbol:icon.edit" : "symbol:star")"#,
    ] {
        let source = format!(
            "{FEED}component App:
  resource clips = feed()
  view:
    list:
      for clip in clips key=clip.id:
        column:
          image {icon} alt=\"Edit\" width=20 height=20
          video clip.url poster=clip.poster width=20 height=20
"
        );
        std::fs::write(&entry, source).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        assert_eq!(plan.icons.len(), 1, "{icon}");
        describe(folder.path(), &plan, false).unwrap();
    }
}

#[test]
fn seeded_the_last_four_rates_count_for_half_a_minute() {
    let (rates, start) = (Rates::default(), Instant::now());
    let after = |seconds| start + Duration::from_secs(seconds);
    assert_eq!(rates.budget(start), None);
    for (second, rate) in [
        (0, 9_000_000),
        (1, 5_000_000),
        (2, 0),
        (3, 1_000_000),
        (4, 2_000_000),
    ] {
        rates.record(after(second), rate);
    }
    assert_eq!(rates.budget(after(5)), Some(7_200_000.));
    rates.record(after(5), 1_000_000);
    assert_eq!(rates.budget(after(6)), Some(4_000_000.));
    assert_eq!(rates.budget(after(31)), Some(1_600_000.));
    assert_eq!(rates.budget(after(35)), None);
    // 500 kB in two seconds.
    rates.transfer(after(40), 500_000, Duration::ZERO);
    assert_eq!(rates.budget(after(40)), None);
    rates.transfer(after(40), 500_000, Duration::from_secs(2));
    assert_eq!(rates.budget(after(41)), Some(1_600_000.));
}

#[test]
fn seeded_a_choice_of_renditions_follows_the_box_and_the_rate() {
    let line =
        |rates: &str, size: &str| format!("#EXT-X-STREAM-INF:{rates},RESOLUTION={size}\r\nx\r\n");
    let master = [
        "#EXTM3U\r\n".into(),
        line("NAME=\"a,AVERAGE-BANDWIDTH=1\",BANDWIDTH=900000", "640x360"),
        line("AVERAGE-BANDWIDTH=4000000,BANDWIDTH=9000000", "1920x1080"),
        line("BANDWIDTH=5000000,AVERAGE-BANDWIDTH=2000000", "1280x720"),
    ];
    let all = renditions(&master.concat());
    let start = |size, fit, budget| best(&all, Room { size, fit }, budget).map(|r| r.rate);
    let limit = |size, fit| most(&all, Room { size, fit }, |r| r.rate);
    let (p360, p720, p1080) = (Some(900_000), Some(2_000_000), Some(4_000_000));

    assert_eq!(start((1920, 1080), CONTAIN, None), p1080);
    assert_eq!(start((1920, 1080), CONTAIN, Some(3_999_999.)), p720);
    assert_eq!(start((1920, 1080), CONTAIN, Some(4_000_000.)), p1080);
    assert_eq!(start((1920, 1080), CONTAIN, Some(100.)), p360);
    assert_eq!(start((1279, 720), CONTAIN, Some(9e9)), p360);
    // A picture that covers its box needs one side that fits.
    assert_eq!(start((1080, 1080), CONTAIN, None), p360);
    assert_eq!(start((1080, 1080), COVER, None), p1080);
    assert_eq!(start((1079, 1079), COVER, None), p720);
    assert_eq!(start((9, 9), COVER, None), p360);

    // A banner fits this box on one side, and the limit leaves it out.
    let wide = renditions(
        &[&master[1..], &[line("BANDWIDTH=3000000", "2560x360")]]
            .concat()
            .concat(),
    );
    let room = Room {
        size: (640, 360),
        fit: COVER,
    };
    assert_eq!(best(&wide, room, None).map(|r| r.rate), p360);

    // The limit is the first rendition that the box does not enlarge.
    assert_eq!(limit((640, 360), CONTAIN), p360);
    assert_eq!(limit((640, 900), CONTAIN), p360);
    assert_eq!(limit((640, 900), SCALE_DOWN), p360);
    assert_eq!(limit((640, 900), COVER), p1080);
    assert_eq!(limit((640, 900), FILL), p1080);
    // A picture at its own size grows with each rendition.
    assert_eq!(limit((9, 9), NONE), p1080);
    assert_eq!(limit((641, 361), CONTAIN), p720);
    assert_eq!(limit((3840, 2160), CONTAIN), p1080);
    assert_eq!(limit((0, 9), CONTAIN), None);
    assert_eq!(start((0, 9), CONTAIN, None), None);
    let media = renditions("#EXTM3U\n#EXTINF:2,\n1.ts\n");
    let room = Room {
        size: (9, 9),
        fit: CONTAIN,
    };
    assert_eq!(
        (best(&media, room, None), most(&media, room, |r| r.rate)),
        (None, None)
    );
}
