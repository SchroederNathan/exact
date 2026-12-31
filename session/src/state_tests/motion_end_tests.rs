//! The end of a motion in the record of a desktop session, and its replay.
use super::*;
use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::{native_tables::NativeTables, Links, StyleColumn};
use exact_engine_api::{Metrics, DEFAULT_VIEWPORT};

const APP: &str = r#"component App
  state away = false
  state ended = 0
  action go
    away = true
    motion("card", then=count)
  action undo
    away = false
  action count
    ended = ended + 1
  view
    column
      button "Go" testId="go" press=go
      button "Undo" testId="undo" press=undo
      text `${ended}` testId="ended"
      column id="card" width=9 height=9 opacity=(away ? 0 : 1)
"#;

struct Measure;

impl exact_scene::text::StyledPlatform for Measure {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics {
            width: 16.,
            height: 16.,
            baseline: 16.,
        }
    }
}

fn desktop() -> Result<CoreEngine, String> {
    let links = Links {
        native: Some(&NativeTables::GTK),
        ..exact_core_link::dynamic_window(StyleColumn::Neutral, true)
    };
    let host = HostInputs {
        viewport: DEFAULT_VIEWPORT,
        platform: Box::new(Measure),
        column: StyleColumn::Neutral,
    };
    let plan = contract::compile(APP).map_err(|e| e.to_string())?;
    CoreEngine::selected(plan, 7, host, links)
}

fn press(state: &mut State<CoreEngine>, name: &str) {
    let find = Question::Find {
        test_id: name.into(),
    };
    let Ok(Answered::Node(Some(node))) = state.engine.sync(find) else {
        panic!("no {name}");
    };
    let input = Op::Input(Event::Press { node });
    assert_eq!(wired_verdict(state, input), Verdict::Accepted);
}

/// The window takes the next frame and shows it.
fn show(state: &mut State<CoreEngine>, window: &mut exact_scene::Snapshot) -> u64 {
    let Answer::Revision(Ok(Some(revision))) = state.handle(Op::TakeRevision).unwrap() else {
        panic!("no frame");
    };
    window.apply(&revision).unwrap();
    let h = revision.header;
    let shown = Acknowledgement::new(h.session, h.revision, h.generation);
    let verdict = wired_verdict(state, Op::Acknowledge(shown));
    assert_eq!(verdict, Verdict::Accepted);
    h.revision
}

fn page(state: &mut State<CoreEngine>) -> Vec<String> {
    let Answer::Screen(page) = state.handle(Op::Screen).unwrap() else {
        panic!("no page");
    };
    page.unwrap()
}

fn records(state: &mut State<CoreEngine>) -> Vec<crate::api::Recorded> {
    let Answer::Record(records) = state
        .handle(Op::Record(crate::api::Range::Since(None)))
        .unwrap()
    else {
        panic!("no record");
    };
    records
}

#[test]
fn a_recording_keeps_and_replays_the_end_of_a_motion() {
    for (finished, undone, input, verdict, ended) in [
        (true, false, "motion finished", Verdict::Accepted, "1"),
        (false, true, "motion cancelled", Verdict::Dropped, "0"),
    ] {
        let mut state = State::new(desktop().unwrap(), Box::new(desktop), None, String::new());
        let mut window = exact_scene::Snapshot::default();
        state.handle(Op::Open("/".into())).unwrap();
        show(&mut state, &mut window);
        press(&mut state, "go");
        let mut revision = show(&mut state, &mut window);
        let [(ticket, 1..)] = state.engine.take_awaited_motions()[..] else {
            panic!("the action awaits one motion");
        };
        if undone {
            press(&mut state, "undo");
            revision = show(&mut state, &mut window);
        }
        let end = Event::MotionEnd {
            revision,
            ticket,
            finished,
        };
        assert_eq!(wired_verdict(&mut state, Op::Input(end.clone())), verdict);
        if finished {
            show(&mut state, &mut window);
        }

        let shown = page(&mut state);
        assert!(shown.iter().any(|text| text == ended), "{shown:?}");
        let recorded = records(&mut state);
        let turns = state.engine.turns(0);
        assert_eq!(turns.last().unwrap().cause, Cause::Event(end));
        let last = recorded.last().unwrap();
        let kind = input.to_owned();
        assert_eq!(last.input, crate::api::Input::Other { kind });

        let checkpoint = state.checkpoint();
        let reopened = state.handle(Op::Reopen(checkpoint)).unwrap();
        assert!(matches!(reopened, Answer::Url(_)));
        assert_eq!(state.engine.turns(0), turns);
        assert_eq!(records(&mut state), recorded);
        assert_eq!(state.engine.state(&["ended".into()]).unwrap(), [ended]);
        assert_eq!(page(&mut state), shown);
    }
}
