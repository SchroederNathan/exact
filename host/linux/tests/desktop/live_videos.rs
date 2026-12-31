//! A video in a window that a signed release replaces (LLP 1042).
use super::*;
use crate::desktop::{
    origin::tests::{channels, target, wait_for, Pages},
    updates::tests::{
        common::{Fixture, NOW},
        metadata,
    },
    video::Event as Played,
    worker::{self, Frame, Target},
    LaunchUrl,
};
use exact_plan::EventKind::Ended;

const CLIP: &str = "assets/numbers.mp4";
/// The second release shows this one too.
const SECOND: &str = "assets/second.mp4";
const NUMBERS: &[u8] =
    include_bytes!("../../../../web/tests/fixtures/video-part/assets/numbers.mp4");

/// A release with videos of the app's own files. The end of the first counts up.
fn release(label: &str, clips: &[&str]) -> Vec<u8> {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("assets")).unwrap();
    for clip in clips {
        fs::write(root.path().join(clip), NUMBERS).unwrap();
    }
    let clip = clips[0];
    let place = "      button \"Increment\"";
    let source = SOURCE.replace("Morning", label).replacen(
        place,
        &format!("      video \"{clip}\" id=\"clip\" ended=increment width=256 height=100\n      button \"Back\" press=back\n{place}"),
        1,
    );
    let source = source.replacen(
        "  action check:",
        "  action back:\n    fastSeek(\"clip\", 1)\n  action check:",
        1,
    );
    let more = clips[1..].iter();
    let more = more.map(|clip| format!("      video \"{clip}\" width=256 height=100\n"));
    let source = source + &more.collect::<String>();
    package_in(root.path(), &source, SLOTS).unwrap()
}

/// The installed app, with its clip beside it.
fn installed() -> (Fixture, Installation) {
    let (f, install) = app(api::Provider::Live, release("Morning", &[CLIP]));
    let folder = &install.config.embedded_dir;
    fs::create_dir_all(folder.join("assets")).unwrap();
    for clip in [CLIP, SECOND] {
        fs::write(folder.join(clip), NUMBERS).unwrap();
    }
    (f, install)
}

#[test]
fn seeded_an_update_needs_the_clips_that_the_installed_app_has() {
    let (f, install) = installed();
    let other = release("Evening", &["assets/other.mp4"]);
    let signed = metadata(
        &f,
        1,
        &[("app.exact", &other), ("evolution.json", EVOLUTION)],
    );
    let refused = install.install_at(&signed, &other, || Some(NOW));
    let refused = refused.unwrap_err();
    assert_eq!(refused.refusal.map(|r| r.reason), Some(Incompatible));
    assert!(
        refused.detail.contains("assets/other.mp4"),
        "{}",
        refused.detail
    );
    let opened = install.launch().unwrap();
    assert_eq!(opened.active_release(), ActiveRelease::Embedded);
    drop(opened);
    publish(&f, &install, 2, &release("Evening", &[CLIP, SECOND]));
}

struct End(mpsc::Sender<Action>);

impl Drop for End {
    fn drop(&mut self) {
        let _ = self.0.send(Action::End);
    }
}

fn clip(frame: &Frame) -> Target {
    let mut videos = frame.controls.iter().filter(|c| c.video.is_some());
    videos.next().unwrap().target
}

/// The window of an app whose clip has ended once.
struct Page {
    input: mpsc::Sender<Action>,
    frames: Pages,
}

impl Page {
    fn send(&self, action: Action) {
        self.input.send(action).unwrap();
    }

    fn ended(&self, target: Target) {
        self.send(Action::Played(Box::new(Played {
            target,
            source: CLIP.into(),
            kind: Ended,
            time: None,
        })));
    }

    fn show(&self, f: &Frame) {
        let painted = Event::Painted(f.step, f.receipt.id, Instant::now());
        self.send(Action::Live(painted));
        self.send(Action::Presented(f.receipt.id));
    }

    fn wait(&mut self, ready: impl Fn(&Frame) -> bool) -> Frame {
        wait_for(&self.input, &mut self.frames, ready)
    }

    fn press(&self, frame: &Frame, name: &str) {
        self.send(Action::Press(target(frame, name).unwrap()));
    }

    /// The next frame, which shows that the page heard none of what it was sent.
    fn counts_one(&mut self) -> Frame {
        self.send(Action::Size(520, 450));
        let still = self.wait(|f| f.size == (520, 450));
        assert!(
            target(&still, "Count 1").is_some(),
            "an old video was heard"
        );
        self.show(&still);
        still
    }
}

/// Runs `check` with the frame that froze the installed release, where its clip ended once more, and
/// with the frame that followed it, which the window has not shown.
fn updates(
    presses: Option<&'static str>,
    check: impl FnOnce(&mut Page, Frame, Frame) + Send + 'static,
) {
    let (f, install) = installed();
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (seen, measure) = (appearance::Seen::default(), Box::new(crate::font::Measurer));
    let (mut owner, host) =
        Owner::start(install, session, content, (540, 480), &seen, measure).unwrap();
    let start = Instant::now();
    publish(&f, &owner.install, 1, &release("Evening", &[CLIP, SECOND]));
    owner.painted(1, start).unwrap();
    owner.healthy(1, start + Duration::from_secs(30)).unwrap();

    let (channels, frames) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    );
    let input = channels.input.clone();
    let window = std::thread::spawn(move || {
        // The worker waits for this window, also after a failure here.
        let _end = End(input.clone());
        let mut page = Page { input, frames };
        let first = page.wait(|f| target(f, "Count 0").is_some());
        page.show(&first);
        page.ended(clip(&first));
        let heard = page.wait(|f| target(f, "Count 1").is_some());
        page.show(&heard);
        page.press(&heard, "Check");
        let offer = page.wait(|f| target(f, "Update now").is_some());
        page.show(&offer);
        page.press(&offer, "Update now");
        let frozen = page.wait(|f| f.step == Step::Freeze);
        page.ended(clip(&frozen));
        if let Some(name) = presses {
            page.press(&frozen, name);
        }
        page.show(&frozen);
        let next = page.wait(|f| matches!(f.step, Step::Replace | Step::Resume));
        let replaced = target(&next, "Evening").is_some();
        assert_eq!(replaced, presses.is_none(), "only a press ends the update");
        // Only the visit tells the two videos apart.
        let node = |t: Target| (t.node, t.generation);
        assert_eq!(node(clip(&frozen)), node(clip(&next)));
        check(&mut page, frozen, next);
    });
    let mut boundary = Boundary::default();
    let mut control = |host: &mut Host, event: Event| boundary.turn(&mut owner, host, event);
    worker::drive::<false, _>(
        host,
        Default::default(),
        Default::default(),
        api::Images::default(),
        27.,
        start,
        channels,
        Some(&mut control),
    )
    .unwrap();
    window.join().unwrap();
}

#[test]
fn seeded_a_video_of_the_last_release_cannot_reach_the_next_one() {
    updates(None, |page, last, next| {
        let videos = next.controls.iter().filter_map(|c| c.video.as_ref());
        let videos = videos.map(|v| (v.facts.source.as_str(), v.permitted));
        assert_eq!(videos.collect::<Vec<_>>(), [(CLIP, true), (SECOND, true)]);
        page.show(&next);
        page.ended(clip(&last));
        page.counts_one();
        page.ended(clip(&next));
        let heard = page.wait(|f| target(f, "Count 2").is_some());
        page.show(&heard);
        page.press(&heard, "Back");
        let moved = page.wait(|f| !f.seeks.is_empty());
        assert_eq!(moved.seeks, [(clip(&next).node, 1.)]);
    });
}

#[test]
fn seeded_a_video_of_a_release_that_failed_cannot_reach_the_restored_one() {
    updates(None, |page, last, next| {
        page.send(Action::Live(Event::Failed(next.receipt.id)));
        page.ended(clip(&last));
        page.ended(clip(&next));
        let back = page.wait(|f| target(f, "Morning").is_some());
        page.show(&back);
        let still = page.counts_one();
        page.ended(clip(&still));
        page.wait(|f| target(f, "Count 2").is_some());
    });
}

#[test]
fn seeded_a_page_that_goes_on_without_its_update_hears_its_video() {
    updates(Some("Increment"), |page, _, next| {
        page.show(&next);
        page.wait(|f| target(f, "Count 3").is_some());
    });
}
