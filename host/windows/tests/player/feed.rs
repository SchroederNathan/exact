//! Several players on one page, with a double in place of each decoder.
#[path = "../../src/audio.rs"]
#[allow(dead_code)]
mod audio;
#[path = "../../src/opening.rs"]
mod opening;
#[path = "../../src/players.rs"]
#[allow(dead_code)]
mod players;

use super::*;
use audio::State;
use opening::{gather, Opening};
use players::{Playback, Players};
use std::{
    cell::RefCell,
    future::{pending, poll_fn, ready, Future},
    sync::{mpsc, Arc, Mutex},
    task::{Context, Poll, Waker},
};

struct Feed;

impl Calls for Feed {
    fn call(&mut self, _: &str, _: &[Value], _: Answer) {
        unreachable!()
    }
}

impl Sources for Feed {
    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;
    const COMMAND_BUTTONS: bool = true;
    const VIDEO: bool = true;
    const MEDIA_TIME: bool = true;
    fn media(&self) -> Option<MediaFiles> {
        Some(MediaFiles::Online(Default::default(), Arc::new(|_| true)))
    }
}

struct Double {
    state: Arc<Mutex<State>>,
    signal: Arc<mpsc::SyncSender<()>>,
    rung: mpsc::Receiver<()>,
}

impl Double {
    fn source(&self) -> Option<String> {
        self.state.lock().unwrap().track.clone().map(|t| t.source)
    }

    fn complete(&self, load: u64, event: AudioEvent) -> bool {
        self.state.lock().unwrap().complete(load, event)
    }

    fn load(&self) -> u64 {
        self.state.lock().unwrap().load
    }
}

#[test]
fn each_video_has_a_player_and_a_new_source_cancels_only_its_own_open() {
    let source = r#"component App:
  state url = "https://example.com/a.m3u8"
  state both = true
  state told = ""
  action swap:
    url = "https://example.com/b.mp4"
  action alone:
    both = false
  action failed(reason: string):
    told = `${told}first failed.`
  action ended:
    told = `${told}second ended.`
  view:
    column align-items="start":
      video url autoplay=true error=failed width=80 height=40
      if both:
        video "https://example.com/c.mp4" autoplay=true ended=ended width=80 height=40
      button "Swap" press=swap testId="swap"
      button "Alone" press=alone testId="alone"
      text told testId="told"
"#;
    let plan = contract::compile(source).unwrap();
    let mut app = Display::with_calls(plan, Feed, (320, 240), 96, || {}).unwrap();
    let commands = app.targets().watch_buttons();
    app.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
    let players = Players::connect(&mut app, &Feed.media().unwrap());
    let doubles = RefCell::new(Vec::<Double>::new());
    let start = || {
        let (signal, rung) = mpsc::sync_channel(1);
        let (state, signal) = (Arc::<Mutex<State>>::default(), Arc::new(signal));
        state.lock().unwrap().timed = true;
        doubles.borrow_mut().push(Double {
            state: state.clone(),
            signal: signal.clone(),
            rung,
        });
        Playback { state, signal }
    };
    let gate = audio::Admission::default();
    let version = std::sync::atomic::AtomicU64::new(1);
    let accepts = || {
        let id = commands
            .current()
            .iter()
            .find(|b| b.name == "Swap")
            .unwrap()
            .id;
        let command = commands.invoke(id).unwrap();
        let (tx, _rx) = mpsc::sync_channel(1);
        gate.submit(1, &version, || tx.try_send(command).is_ok())
    };
    let turn = |app: &mut Display<Feed>| {
        let changed = players
            .update(app, false, Some(&gate), start, || true)
            .unwrap();
        app.dispatch(Input::Tick, |frame, _| Ok(frame)).unwrap();
        changed
    };
    turn(&mut app);
    let sources = || -> Vec<_> { doubles.borrow().iter().map(Double::source).collect() };
    let site = |name: &str| Some(format!("https://example.com/{name}"));
    assert_eq!(sources(), [site("a.m3u8"), site("c.mp4")]);

    let mut opens = [None, None];
    let asked = [Arc::new(()), Arc::new(())];
    let poll = |open: &mut Option<Opening<()>>, i: usize| {
        let all = doubles.borrow();
        let double = &all[i];
        double.rung.try_recv().unwrap();
        Opening::retire(open, false);
        let held = asked[i].clone();
        let load = double.load();
        let owner = || double.state.lock().unwrap().reader(load);
        let signal = Arc::downgrade(&double.signal);
        Opening::poll(open, owner, &signal, || async move {
            let _held = held;
            pending().await
        })
    };
    for (i, open) in opens.iter_mut().enumerate() {
        assert!(poll(open, i).is_none());
    }
    let first = doubles.borrow()[0].load();
    click(&mut app, "swap");
    turn(&mut app);
    assert_eq!(sources(), [site("b.mp4"), site("c.mp4")]);
    for open in &mut opens {
        Opening::retire(open, false);
    }
    assert!(opens[0].is_none() && opens[1].is_some());
    assert_eq!(asked.each_ref().map(Arc::strong_count), [1, 2]);

    {
        let all = doubles.borrow();
        let load = all[0].load();
        let mut state = all[0].state.lock().unwrap();
        assert!(state.sample(load, audio::Sample::Duration(audio::SECOND)));
    }
    assert!(accepts());
    assert!(turn(&mut app));
    assert!(
        !accepts(),
        "the second player is idle but the first changed"
    );
    turn(&mut app);
    assert!(accepts());
    {
        let all = doubles.borrow();
        assert!(!all[0].complete(first, AudioEvent::Ended));
        for (double, event) in all.iter().zip([AudioEvent::Error, AudioEvent::Ended]) {
            assert!(double.complete(double.load(), event));
        }
    }
    assert!(turn(&mut app));
    let told = "first failed.second ended.";
    assert_eq!(app.host.text("told").as_deref(), Some(told));

    click(&mut app, "alone");
    turn(&mut app);
    assert_eq!(sources(), [site("b.mp4"), None]);
    assert_eq!(doubles.borrow().len(), 2);
}

#[test]
fn a_playing_stream_hears_of_each_new_box() {
    let (signal, rung) = mpsc::sync_channel(1);
    let player = Playback {
        state: Arc::default(),
        signal: Arc::new(signal),
    };
    let track = exact_windows::AudioTrack {
        node: 1,
        generation: 1,
        source: "https://example.com/a.m3u8".into(),
        paused: false,
    };
    let show = |room, fit| {
        let video = players::Video {
            room,
            fit,
            target: audio::Target::Painter,
            ..Default::default()
        };
        player.update(Some(&track), None, None, Some(video), false, None, || true);
        rung.try_recv().is_ok()
    };
    assert!(show((640, 360), 2));
    assert!(!show((640, 360), 2));
    assert!(show((1920, 1080), 2));
    assert!(show((1920, 1080), 3));
    let bounds = player.state.lock().unwrap().bounds();
    assert_eq!((bounds.size, bounds.fit), ((1920, 1080), 3));
}

#[test]
fn an_answer_wakes_the_player_that_opened_it() {
    let (signal, rung) = mpsc::sync_channel(1);
    let signal = Arc::new(signal);
    let owner = Arc::new(());
    let answer = Arc::new(Mutex::new((None, None::<Waker>)));
    let reply = answer.clone();
    let mut open = None;
    let mut poll = || {
        let reply = reply.clone();
        let wait = poll_fn(move |cx| {
            let mut reply = reply.lock().unwrap();
            reply.1 = Some(cx.waker().clone());
            reply.0.take().map_or(Poll::Pending, Poll::Ready)
        });
        let owner = || Arc::downgrade(&owner);
        Opening::poll(&mut open, owner, &Arc::downgrade(&signal), || wait)
    };
    assert_eq!(poll(), None);
    assert!(rung.try_recv().is_err());
    let waker = {
        let mut answer = answer.lock().unwrap();
        answer.0 = Some(7);
        answer.1.take().unwrap()
    };
    waker.wake();
    rung.try_recv().unwrap();
    assert_eq!(poll(), Some(7));
    assert!(open.is_none());
}

#[test]
fn a_playlist_that_comes_in_pieces_is_read_to_its_end() {
    let read = |cap| {
        let mut left: &[u8] = b"#EXTM3U\n";
        let mut whole = Box::pin(gather(cap, |most| {
            let (part, rest) = left.split_at(left.len().min(most).min(3));
            left = rest;
            ready(Ok::<_, ()>(part.to_vec()))
        }));
        match whole.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(bytes) => bytes.unwrap(),
            Poll::Pending => unreachable!(),
        }
    };
    assert_eq!(read(100), b"#EXTM3U\n");
    assert_eq!(read(4), b"#EXT");
}
