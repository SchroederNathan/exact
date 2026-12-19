//! Conditional transitions must retain their channels while the canvas settles them.
#![cfg(all(exact_native, exact_android_canvas))]

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

fn mount(source: &str) -> Session {
    let plan = contract::compile(source).unwrap();
    Session::boot(
        &plan.encode(),
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap()
}

fn motion(session: &mut Session) -> impl Fn(usize) -> u32 {
    let delta = session.take_and_acknowledge_delta().unwrap();
    let start = delta.windows(4).position(|s| s == b"MOTN").unwrap();
    let word =
        move |i: usize| u32::from_le_bytes(delta[start + i..start + i + 4].try_into().unwrap());
    assert_eq!(word(4), 1);
    word
}

fn press(session: &mut Session, id: u32, ms: u64) {
    let scene = session.snapshot();
    let generation = scene.item(id).unwrap().node.generation;
    assert!(session.press(scene.header.revision, id, generation, ms));
}

#[test]
fn scale_pivot_survives_disabling_and_restoring_playback() {
    let mut session = mount(
        r#"component App:
  state phase = 0
  action next:
    phase = phase + 1
  view:
    button width=80 height=32 press=next aria-label="Next" transform-origin="left center"
      scale=(phase > 0 ? 1.5 : 1) transition=(phase == 2 ? "none" : "scale 1s ease-in")
"#,
    );
    let mut node = 0;
    // The second press disables the running scale 10 ms later, with no new target.
    for phase in 0..=3 {
        if phase > 0 {
            press(&mut session, node, phase * 10);
        }
        let word = motion(&mut session);
        if phase == 0 {
            node = word(8);
        }
        assert_eq!(word(8), node);
        assert_eq!(word(36), 1 | 4);
        let pose = (f32::from_bits(word(24)), f32::from_bits(word(32)));
        assert_eq!(pose, if phase == 0 { (0., 1.) } else { (20., 1.5) });
        let timing = (word(40), f32::from_bits(word(44)), f32::from_bits(word(48)));
        assert_eq!(timing, if phase == 2 { (0, 0., 0.) } else { (2, 1., 0.) });
    }

    let mut fixed = mount(
        "component App:\n  view:\n    view width=80 height=32 scale=1.5 transition=\"none\"\n",
    );
    let word = motion(&mut fixed);
    assert_eq!((word(36), f32::from_bits(word(32))), (0, 1.5));
}

#[cfg(all(exact_transforms, exact_layout_motion))]
#[test]
fn translate_and_opacity_keep_independent_clocks_when_playback_resumes() {
    let mut session = mount(
        r#"component App:
  state still = true
  action toggle:
    still = !still
  view:
    button width=80 height=32 press=toggle aria-label="Toggle" opacity=0.5 translate="24px 0px"
      transition=(still ? "none" : "translate 1s ease-out, opacity 250ms linear 50ms")
"#,
    );
    let mut node = 0;
    for phase in 0..=2 {
        if phase > 0 {
            press(&mut session, node, phase * 10);
        }
        let word = motion(&mut session);
        if phase == 0 {
            node = word(8);
        }
        assert_eq!(word(8), node);
        assert_eq!(word(36), 8 | 16);
        assert_eq!(f32::from_bits(word(24)), 24.);
        let timing = |i| {
            (
                word(i),
                f32::from_bits(word(i + 4)),
                f32::from_bits(word(i + 8)),
            )
        };
        let off = (0, 0., 0.);
        assert_eq!(timing(40), off);
        assert_eq!(timing(64), if phase == 1 { (3, 1., 0.) } else { off });
        assert_eq!(timing(88), if phase == 1 { (0, 0.25, 0.05) } else { off });
    }
}
