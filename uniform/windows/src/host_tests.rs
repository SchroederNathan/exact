use super::*;
use crate::view::{Part, Turned, Update, View};
use exact_uniform::{
    Bytes, Encoded, Group, Look, Other, Picture, Pose, Quad, Shape, Sheet, State, To,
};

const SIZE: Size = Size {
    width: 600,
    height: 300,
};

/// The colour of each pixel that the host draws of these, as `0xRRGGBB`.
fn look(host: &mut Host, stages: &mut [Stage]) -> impl Fn(usize, usize) -> u32 + use<> {
    look_in(host, stages, &mut [], &|_| [0; 2]).0
}

/// The same with boxes that are turned, and how many textures the frame draws into.
fn look_in(
    host: &mut Host,
    stages: &mut [Stage],
    turned: &mut [Stage],
    scrolled: &dyn Fn(u32) -> [i32; 2],
) -> (impl Fn(usize, usize) -> u32 + use<>, usize) {
    host.screens += 1;
    let into = host.screens;
    let drawn = host.draw((SIZE, 1.), stages, turned, scrolled, into);
    let (frame, lacks) = drawn.unwrap();
    assert!(lacks.iter().all(|(_, lacks)| lacks.is_empty()));
    let passes = frame.commands.iter();
    let passes = passes.filter(|it| matches!(it, Command::BeginRenderPass(_)));
    let passes = passes.count();
    let pixels = host.read(SIZE, frame, into).unwrap();
    let shown = move |x, y| {
        let at = (y * SIZE.width as usize + x) * 4;
        u32::from_be_bytes([0, pixels[at], pixels[at + 1], pixels[at + 2]])
    };
    (shown, passes)
}

fn stage(level: Level, corner: [i32; 2], ground: Option<[u8; 3]>) -> Stage {
    let mut stage = Stage::new(level);
    (stage.corner, stage.ground) = (corner, ground);
    stage
}

/// A page with one box.
fn page(edges: [f32; 4], colour: [u8; 3]) -> Page {
    let mut page = Page::of_pictures([].into_iter());
    fill(&mut page, edges, colour);
    page
}

fn fill(page: &mut Page, edges: [f32; 4], [red, green, blue]: [u8; 3]) {
    page.push_quad(Quad {
        outer: Shape {
            edges,
            ..Default::default()
        },
        hole: Shape::default(),
        group: 0,
        colour: [red, green, blue, 255],
    });
}

fn patch(edges: [i32; 4], pixels: &[u32]) -> impl Iterator<Item = ([i32; 4], &[u32])> {
    std::iter::once((edges, pixels))
}

#[test]
fn a_frame_has_the_pages_and_what_the_host_drew_in_their_order() {
    let mut host = Host::new(HWND::default(), false).unwrap();
    let size = [SIZE.width, SIZE.height];
    let [first, paper, second] = [Level::Page(7), Level::Paper(0), Level::Page(8)];
    host.keep(&[first, paper, second]).unwrap();
    let red = page([200., 200., 300., 300.], [255, 0, 0]);
    host.tiles(first).show(&red).unwrap();
    let green = page([0., 0., 10., 10.], [0, 255, 0]);
    host.tiles(second).show(&green).unwrap();

    // It touches four pieces. Its pixels have a number each, but for one line, through which half of the
    // page shows.
    let number = |x: usize, y: usize| match y {
        5 => 0x8000_0080,
        _ => 0xff00_0000 | (y << 8 | x) as u32,
    };
    let numbers = (0..20).flat_map(|y| (0..30).map(move |x| number(x, y)));
    let numbers: Vec<u32> = numbers.collect();
    host.write(paper, size, patch([240, 250, 270, 270], &numbers))
        .unwrap();
    let white = Some([255; 3]);
    let mut stages = [
        stage(first, [0; 2], white),
        stage(paper, [0; 2], None),
        stage(second, [-262, -260], None),
    ];
    let shown = look(&mut host, &mut stages);
    assert_eq!(shown(10, 10), 0xff_ffff);
    assert_eq!(shown(239, 250), 0xff_0000);
    for (x, y) in [(0, 0), (15, 6), (16, 5), (17, 7), (29, 9), (21, 19)] {
        let expected = match y {
            5 => 0x7f_0080,
            _ => (y << 8 | x) as u32,
        };
        assert_eq!(shown(240 + x, 250 + y), expected, "{x} {y}");
    }
    assert_eq!(shown(262, 260), 0x00_ff00);
    assert_eq!(shown(271, 269), 0x00_ff00);
    assert_eq!(shown(272, 269), 0xff_0000);

    // The next frame has what is written anew, and the rest as it was.
    host.write(paper, size, patch([250, 250, 260, 260], &[0; 100]))
        .unwrap();
    let shown = look(&mut host, &mut stages);
    assert_eq!(shown(255, 251), 0xff_0000);
    assert_eq!(shown(260, 251), 1 << 8 | 20);

    // A ground hides what is under it.
    stages[2].ground = Some([0, 0, 255]);
    let shown = look(&mut host, &mut stages);
    assert_eq!([shown(240, 250), shown(262, 260)], [0x00_00ff, 0x00_ff00]);

    // Another paper has none of these.
    host.keep(&[first]).unwrap();
    host.keep(&[first, paper]).unwrap();
    host.write(paper, size, [].into_iter()).unwrap();
    let shown = look(&mut host, &mut stages[..2]);
    assert_eq!(shown(241, 250), 0xff_0000);
}

/// Gives each pixel the mean of its row and the next few, and counts how often it is asked.
fn soften(pixels: Vec<u8>, [width, _]: [u32; 2], by: f32) -> Vec<u8> {
    SOFTENED.with(|times| times.set(times.get() + 1));
    let by = by as i32;
    let row = width as usize * 4;
    let mean = |(at, _): (usize, &u8)| {
        let near = (-by..=by).filter_map(|x| {
            let x = (at % row) as i32 + x * 4;
            (0..row as i32).contains(&x).then_some(x as usize)
        });
        let near: Vec<u32> = near.map(|x| pixels[at / row * row + x].into()).collect();
        (near.iter().sum::<u32>() / near.len() as u32) as u8
    };
    pixels.iter().enumerate().map(mean).collect()
}

std::thread_local!(static SOFTENED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

#[test]
fn a_level_shows_what_is_under_it_blurred_and_again_when_that_changes() {
    let mut host = Host::new(HWND::default(), false).unwrap();
    let size = [SIZE.width, SIZE.height];
    let (under, paper) = (Level::Page(7), Level::Paper(0));
    let (blurred, over) = (Level::Blurred(1), Level::Page(8));
    host.keep(&[under, paper, blurred, over]).unwrap();
    let red = page([0., 0., 100., 300.], [255, 0, 0]);
    host.tiles(under).show(&red).unwrap();
    let green = page([0., 0., 10., 10.], [0, 255, 0]);
    host.tiles(over).show(&green).unwrap();
    host.write(paper, size, patch([300, 0, 301, 1], &[0xff00_00ff]))
        .unwrap();
    let mut stages = [
        stage(under, [0; 2], Some([255; 3])),
        stage(paper, [0; 2], None),
        stage(blurred, [0; 2], Some([0; 3])),
        stage(over, [-95, 0], None),
    ];
    stages[2].blur = Some(crate::Blur {
        by: 10.,
        with: soften,
    });
    let times = || SOFTENED.with(std::cell::Cell::get);

    let shown = look(&mut host, &mut stages);
    // Half of what is near the edge is red and half is white. The page over it has a sharp edge.
    assert_eq!([shown(80, 20), shown(120, 20)], [0xff_0000, 0xff_ffff]);
    let [_, red, green, blue] = shown(100, 20).to_be_bytes();
    assert!(red == 255 && green == blue && (100..155).contains(&green));
    assert_eq!([shown(95, 5), shown(104, 5)], [0x00_ff00; 2]);
    assert!(shown(300, 0) != 0xff_ffff && shown(300, 1) == 0xff_ffff);

    // What is over it changes nothing of it, and what is under it does.
    stages[3].corner = [-200, 0];
    stages[3].version += 1;
    assert_eq!(look(&mut host, &mut stages)(200, 5), 0x00_ff00);
    assert_eq!(times(), 1);
    host.write(paper, size, patch([300, 0, 301, 1], &[0]))
        .unwrap();
    stages[1].version += 1;
    assert_eq!(look(&mut host, &mut stages)(300, 0), 0xff_ffff);
    assert_eq!(times(), 2);
}

struct NoPicture;

impl Encoded for NoPicture {
    fn decode(&self) -> Picture {
        Picture {
            size: [1; 2],
            pixels: Bytes::from(vec![0; 4]),
        }
    }
}

#[test]
fn a_page_shows_the_states_of_its_elements_until_they_end() {
    let mut view = View::<NoPicture>::open(0, false, || ()).unwrap();
    let mut shown = |page: Option<Page>, states: &[(State, u32)], played: &[Look]| {
        let sheet = page.map(sheet);
        let part = Part {
            name: 1,
            sheet,
            corner: [0; 2],
            ground: Some([255; 3]),
            within: None,
        };
        let update = Update {
            size: [SIZE.width, SIZE.height],
            storeys: vec![crate::Storey {
                blur: None,
                parts: vec![part],
                over: vec![],
                raised: vec![],
            }],
            turned: vec![],
            scale: 1.,
            scrolled: vec![],
            states: states.to_vec(),
            played: played.to_vec(),
        };
        view.update(update).unwrap();
        let (width, pixels) = view.picture().unwrap().unwrap();
        assert_eq!((width, pixels.len()), (600, 600 * 300 * 4));
        let at = (50 * 600 + 50) * 4;
        u32::from_be_bytes([0, pixels[at], pixels[at + 1], pixels[at + 2]])
    };
    let red = || {
        let mut page = page([0., 0., 100., 100.], [255, 0, 0]);
        let look = Look {
            state: State::Over,
            ..background(0x0000_ffff)
        };
        page.changes.push(exact_uniform::Change {
            look,
            to: To::Colour(0..1, [0, 0, 255, 255]),
        });
        Some(page)
    };
    let over = [(State::Over, 7)];
    assert_eq!(shown(red(), &[], &[]), 0xff0000);
    assert_eq!(shown(None, &over, &[]), 0x0000ff);
    assert_eq!(shown(red(), &over, &[]), 0x0000ff);
    assert_eq!(shown(None, &[(State::Held, 7)], &[]), 0xff0000);
    // What plays covers a state, until it is over.
    let green = [background(0x00ff_00ff)];
    assert_eq!(shown(None, &over, &green), 0x00ff00);
    assert_eq!(shown(None, &over, &[]), 0x0000ff);
}

fn background(colour: u32) -> Look {
    Look::played(7, Other::Background([colour; 2]))
}

fn sheet(page: Page) -> Sheet<NoPicture> {
    Sheet {
        page,
        pictures: vec![],
        gone: vec![],
    }
}

/// The page of the window with the box 5 in it, and the boxes that are turned.
struct Boxes {
    view: View<NoPicture>,
    scrolled: Vec<(u32, [i32; 2])>,
}

impl Boxes {
    fn update(&mut self, page: Option<Page>, turned: Vec<Turned<NoPicture>>) {
        let part = Part {
            name: 1,
            sheet: page.map(sheet),
            corner: [0; 2],
            ground: Some([255; 3]),
            within: None,
        };
        let storey = crate::Storey {
            blur: None,
            parts: vec![part],
            over: vec![],
            raised: vec![],
        };
        let update = Update {
            size: [SIZE.width, SIZE.height],
            storeys: vec![storey],
            turned,
            scale: 1.,
            scrolled: self.scrolled.clone(),
            states: vec![],
            played: vec![],
        };
        self.view.update(update).unwrap();
    }

    fn look(&mut self) -> (impl Fn(usize, usize) -> u32 + use<>, usize) {
        let by = self.scrolled.clone();
        let by = move |node| {
            let by = by.iter().find(|(scroller, _)| *scroller == node);
            by.map_or([0; 2], |(_, by)| *by)
        };
        let (host, stages, turned) = self.view.parts();
        look_in(host, stages, turned, &by)
    }
}

fn turned(node: u32, page: Option<(Page, f32)>, pose: [f64; 6]) -> Turned<NoPicture> {
    let scale = page.as_ref().map_or(1., |(_, scale)| *scale);
    Turned {
        node,
        sheet: page.map(|(page, _)| sheet(page)),
        scale,
        by: [0.; 2],
        pose: Pose(pose),
    }
}

/// A red box of 40 by 20 pixels at 100, 100, whose left top corner is green.
fn flag(scale: f32) -> Page {
    let mut flag = page(
        [100., 100., 140., 120.].map(|edge| edge * scale),
        [255, 0, 0],
    );
    let corner = [100., 100., 110., 110.].map(|edge| edge * scale);
    fill(&mut flag, corner, [0, 255, 0]);
    flag
}

const WHITE: u32 = 0xff_ffff;
const RED: u32 = 0xff_0000;
const GREEN: u32 = 0x00_ff00;

#[test]
fn a_page_shows_a_box_turned_moved_and_scaled() {
    let view = View::open(0, false, || ()).unwrap();
    let mut boxes = Boxes {
        view,
        scrolled: vec![],
    };
    // A quarter turn round the middle. The page of the box has two pixels for one of the window.
    let quarter = [0., 1., -1., 0., 230., -10.];
    let around = || Some(Page::of_posed(5, 1.));
    boxes.update(around(), vec![turned(5, Some((flag(2.), 2.)), quarter)]);
    let (shown, passes) = boxes.look();
    assert_eq!(passes, 3);
    for (x, y, colour) in [
        (121, 91, GREEN),
        (129, 99, GREEN),
        (111, 91, RED),
        (129, 101, RED),
        (111, 129, RED),
        (109, 110, WHITE),
        (131, 110, WHITE),
        (120, 88, WHITE),
        (120, 131, WHITE),
    ] {
        assert_eq!(shown(x, y), colour, "{x} {y}");
    }
    // Nothing is drawn again but the window, and only the turn of a box that turns on.
    boxes.update(None, vec![turned(5, None, quarter)]);
    assert_eq!(boxes.look().1, 1);
    boxes.update(None, vec![turned(5, None, [0., -1., 1., 0., 10., 230.])]);
    let (shown, passes) = boxes.look();
    assert_eq!((passes, shown(111, 129), shown(129, 91)), (2, GREEN, RED));

    // One that is only moved needs no turn, and none to move on.
    let to = |x, y| [1., 0., 0., 1., x, y];
    boxes.update(None, vec![turned(5, Some((flag(1.), 1.)), to(-50., 30.))]);
    let (shown, passes) = boxes.look();
    assert_eq!((passes, shown(50, 130), shown(89, 149)), (2, GREEN, RED));
    assert_eq!([shown(49, 130), shown(90, 149)], [WHITE; 2]);
    boxes.update(None, vec![turned(5, None, to(-60., 30.))]);
    let (shown, passes) = boxes.look();
    assert_eq!((passes, shown(40, 130), shown(80, 149)), (1, GREEN, WHITE));

    // Half of a pixel to the right, its edges are between two pixels.
    boxes.update(None, vec![turned(5, None, to(0.5, 0.))]);
    let shown = boxes.look().0;
    assert_eq!([shown(101, 105), shown(99, 105)], [GREEN, WHITE]);
    assert!([0x7f_ff7f, 0x80_ff80].contains(&shown(100, 105)));
    assert!([0xff_7f7f, 0xff_8080].contains(&shown(140, 105)));
}

#[test]
fn a_turned_box_fades_scrolls_and_is_clipped_with_the_page_around_it() {
    let view = View::open(0, false, || ()).unwrap();
    let mut boxes = Boxes {
        view,
        scrolled: vec![],
    };
    let double = [2., 0., 0., 2., -100., -100.];
    let mut page = Page::of_posed(5, 0.5);
    page.groups.push(Group {
        node: 9,
        clip: [0., 0., 600., 130.],
        scrolls: true,
        ..page.groups[0]
    });
    page.images[0].group = 1;
    boxes.update(Some(page), vec![turned(5, Some((flag(2.), 2.)), double)]);
    let shown = boxes.look().0;
    let half = |colour: u32| [0x7f7f7f | colour, 0x808080 | colour];
    assert!(half(GREEN).contains(&shown(119, 119)));
    assert!(half(RED).contains(&shown(179, 129)));
    assert_eq!([shown(99, 119), shown(179, 130)], [WHITE; 2]);
    // A scroll draws none of it again.
    boxes.scrolled = vec![(9, [0, -20])];
    boxes.update(None, vec![turned(5, None, double)]);
    let (shown, passes) = boxes.look();
    assert!(
        half(RED).contains(&shown(179, 119)),
        "{:x}",
        shown(179, 119)
    );
    assert_eq!(shown(179, 120), WHITE);
    assert_eq!(passes, 2);
}

#[test]
fn a_turned_box_is_in_another_one_and_its_scroller_moves() {
    let view = View::open(0, false, || ()).unwrap();
    let mut boxes = Boxes {
        view,
        scrolled: vec![],
    };
    // The outer one is moved, and the inner one, which is over its background, is twice as large.
    let mut outer = page([90., 90., 200., 200.], [0, 0, 255]);
    let mut inner = Page::of_posed(6, 1.);
    inner.groups.push(Group {
        node: 9,
        clip: [100., 100., 300., 300.],
        scrolls: true,
        ..inner.groups[0]
    });
    inner.images[0].group = 1;
    (outer.posed, outer.images, outer.groups) = (inner.posed, inner.images, inner.groups);
    outer.items.extend(inner.items);
    let by = [1., 0., 0., 1., 100., 0.];
    let double = [2., 0., 0., 2., -100., -100.];
    let all = vec![
        turned(5, Some((outer, 1.)), by),
        turned(6, Some((flag(2.), 2.)), double),
    ];
    boxes.update(Some(Page::of_posed(5, 1.)), all);
    let shown = boxes.look().0;
    let colours = [
        shown(219, 119),
        shown(221, 121),
        shown(279, 139),
        shown(281, 139),
    ];
    assert_eq!(colours, [GREEN, RED, RED, 0xff]);
    assert_eq!([shown(191, 91), shown(189, 91)], [0xff, WHITE]);
    boxes.scrolled = vec![(9, [-10, 0])];
    let all = vec![turned(5, None, by), turned(6, None, double)];
    boxes.update(None, all);
    let (shown, passes) = boxes.look();
    assert_eq!([shown(209, 119), shown(211, 121)], [GREEN, RED]);
    // The inner one is as it was, and the outer one and the window are drawn.
    assert_eq!(passes, 2);
}

#[test]
fn parts_side_by_side_end_at_their_boxes_and_leave_the_rest_clear() {
    let mut view = View::<NoPicture>::open(0, true, || ()).unwrap();
    let [width, height] = [SIZE.width as i32, SIZE.height as i32];
    let part = |name, shown, corner, ground, within| Part {
        name,
        sheet: Some(sheet(shown)),
        corner: [corner, 0],
        ground,
        within: Some(within),
    };
    // Each has a box that goes on into the other one.
    let red = page([-20., 0., 50., 50.], [255, 0, 0]);
    let green = page([180., 20., 260., 50.], [0, 255, 0]);
    let right = [200, 0, width, height];
    let storey = crate::Storey {
        blur: None,
        parts: vec![
            part(1, red, -200, Some([255; 3]), right),
            part(2, green, 0, None, [0, 0, 199, height]),
        ],
        over: vec![],
        raised: vec![],
    };
    view.update(Update {
        size: [SIZE.width, SIZE.height],
        storeys: vec![storey],
        turned: vec![],
        scale: 1.,
        scrolled: vec![],
        states: vec![],
        played: vec![],
    })
    .unwrap();
    let (row, pixels) = view.picture().unwrap().unwrap();
    let shown = |x: usize, y: usize| {
        let at = (y * row as usize + x) * 4;
        u32::from_be_bytes([0, 1, 2, 3].map(|i| pixels[at + i]))
    };
    let clear = 0;
    assert_eq!([shown(185, 10), shown(199, 30)], [clear; 2]);
    assert_eq!([shown(185, 30), shown(198, 30)], [0x00ff_00ff; 2]);
    assert_eq!([shown(200, 30), shown(249, 49)], [0xff00_00ff; 2]);
    assert_eq!([shown(250, 30), shown(599, 299)], [u32::MAX; 2]);
}
