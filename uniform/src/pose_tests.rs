use super::*;
use crate::{
    Page, Pictures, RasterKey, Scheme, Vectors, lower,
    tests::{boxed, faded},
};
use exact_painted::{Clipper, Drawing, POSED};
use exact_scene::Paint;

const QUARTER: Pose = Pose([0., 1., -1., 0., 0., 0.]);

#[test]
fn poses_follow_each_other_and_have_a_way_back() {
    let right = Pose::moved([10., 0.]);
    // Moved to the right and then turned, a place is below.
    assert_eq!(QUARTER.after(right).at([1., 0.]), [0., 11.]);
    assert_eq!(right.after(QUARTER).at([1., 0.]), [10., 1.]);
    let there = Pose([2., 1., -1., 3., 5., -7.]);
    let back = there.inverse().unwrap().after(there);
    assert_eq!(back.shift(), Some([0, 0]));
    assert_eq!(Pose([1., 2., 2., 4., 0., 0.]).inverse(), None);
    assert_eq!(Pose::scaled(0.).inverse(), None);
}

#[test]
fn a_box_reaches_the_pixels_that_it_touches() {
    assert_eq!(QUARTER.around([0, 0, 30, 10]), [-10, 0, 0, 30]);
    let half = Pose::moved([0.5, 0.]);
    assert_eq!(half.around([0, 0, 30, 10]), [0, 0, 31, 10]);
    let far = Pose::scaled(1e30).around([1, 1, 2, 2]);
    assert!(far.iter().all(|edge| edge.abs() <= FAR as i32));
}

#[test]
fn only_a_move_by_whole_pixels_is_a_shift() {
    assert_eq!(Pose::moved([3., -4.0001]).shift(), Some([3, -4]));
    assert_eq!(Pose::moved([3.5, 0.]).shift(), None);
    assert_eq!(Pose::scaled(1.001).shift(), None);
    assert_eq!(QUARTER.shift(), None);
}

#[test]
fn a_box_is_drawn_as_dense_as_it_is_shown() {
    let density = |pose: Pose| [true, false].map(|rests| pose.density(rests));
    assert_eq!(density(Pose::moved([0.5, 0.])), [1., 1.]);
    assert_eq!(density(Pose::scaled(1.2)), [1.2, 2.]);
    assert_eq!(density(Pose::scaled(0.7)), [0.7, 1.]);
    assert_eq!(density(QUARTER), [2., 2.]);
    // A mirror image is upright too, but its pixels are not those of the page.
    assert_eq!(density(Pose([-1., 0., 0., 1., 0., 0.])), [2., 2.]);
    assert_eq!(density(Pose::scaled(1000.)), [MOST, MOST]);
}

#[test]
fn a_page_has_a_place_for_each_turned_box() {
    let filled = || {
        boxed(Paint {
            background_light: 0x0a141eff,
            ..Paint::default()
        })
    };
    let posed = Drawing {
        node: 9,
        unread: Some(POSED),
        within: Some(5),
        faded: faded(9, 0.5, None),
        ..filled()
    };
    let list = Clipper {
        node: 5,
        within: None,
        clip: (0., 100., 256., 200.),
        content: Some((256., 900.)),
    };
    let (pictures, vectors) = (Pictures::default(), Vectors::default());
    let all = [filled(), posed, filled()];
    let page = lower(&all, &[list], &pictures, &vectors, Scheme::Light, 1.);
    let mut page: Page = page.unwrap();
    let place = page.posed[0];
    assert_eq!((page.posed.len(), place.node, page.items.len()), (1, 9, 3));
    assert_eq!(
        (page.fades[0].items.clone(), page.fades[0].opacity),
        (1..2, 128)
    );
    // It moves with the list, and shows only there.
    let scrolled = |node| [0, if node == 5 { -30 } else { 0 }];
    let there = page.place(&place, [10, 0], [0, 0, 200, 640], scrolled);
    assert_eq!(there, ([10, -30], [10, 100, 200, 300]));
    let shown = Some((RasterKey::whole(1, [64, 32]), [-5, 120]));
    assert!(page.set_posed(0, shown));
    assert_eq!(page.images[0].shape.edges, [-5., 120., 59., 152.]);
    assert!(!page.set_posed(0, shown));
    assert!(page.set_posed(0, None));
    assert!(page.images[0].shape.is_empty());
}
