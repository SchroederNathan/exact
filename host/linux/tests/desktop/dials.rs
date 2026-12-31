use super::*;

#[path = "../support/dial.rs"]
mod dial;

/// A drag of a slider paints the window at each value that it reaches.
#[test]
fn a_dragged_slider_moves_the_colours_that_follow_its_dial() {
    use exact_core_engine::forms::ControlEdit::{Adjust, Commit};
    // A page of one colour comes as one pixel, and a frame that keeps the last one has none.
    let colour = |frame: &Frame| {
        frame.background.as_ref().map(|ground| match ground {
            Background::Pixels(pixel) => <[u8; 4]>::try_from(&pixel[..]).unwrap(),
            Background::Fills(_) => panic!("expected a page of one colour"),
        })
    };
    let open = |plan| -> Host { Host::boot(plan, "/", (), (), (320, 100)).unwrap() };
    let host = open(dial::app());
    let slider = target(&host, "hue");
    let drag = |value| {
        let commit = false;
        Action::Control(slider, Adjust { value, commit })
    };
    let frames = replies(
        host,
        [
            Action::Presented(1),
            drag(120.),
            Action::Presented(2),
            drag(7.),
            Action::Presented(3),
            Action::Control(slider, Commit(7.)),
            Action::End,
        ],
    );
    let [first, second, third] = [295, 120, 7].map(|hue| {
        let still = replies(open(dial::fixed(hue)), [Action::Presented(1), Action::End]);
        colour(&still[0])
    });
    assert!(first.is_some() && first != second && second != third);
    // The release keeps the colour of the last value.
    let seen: Vec<_> = frames.iter().map(colour).collect();
    assert_eq!(seen, [first, second, third, None]);
}
