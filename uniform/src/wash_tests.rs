use super::*;
use crate::Item;
use std::f64::consts::TAU;

type Stops<'a> = &'a [(f32, u32)];

fn drawn(shape: Shape, form: Form, line: [f32; 4], stops: Stops) -> Page {
    let mut page = Page::default();
    wash(shape, (form, line, stops), 0, &mut page);
    page
}

fn boxed([x, y, width, height]: [f32; 4]) -> Shape {
    Shape {
        edges: [x, y, x + width, y + height],
        ..Shape::default()
    }
}

/// The colour that CSS gives a place, premultiplied. None at a step from one colour to another.
fn ideal(stops: Stops, at: f64) -> Option<[f64; 4]> {
    let stop = |(at, colour): &(f32, u32)| multiplied(&(*at, colour.to_be_bytes()));
    let near =
        |pair: &[(f32, u32)]| pair[0].0 == pair[1].0 && (f64::from(pair[0].0) - at).abs() < 1e-6;
    if stops.windows(2).any(near) {
        return None;
    }
    let next = stops.iter().position(|(stop, _)| f64::from(*stop) > at);
    Some(match next {
        Some(0) => stop(&stops[0]).1,
        None => stop(&stops[stops.len() - 1]).1,
        Some(next) => {
            let ((start, from), (end, to)) = (stop(&stops[next - 1]), stop(&stops[next]));
            std::array::from_fn(|i| from[i] + (to[i] - from[i]) * (at - start) / (end - start))
        }
    })
}

/// The largest difference between what a page's pixels show and those colours, in steps of 1/255. Each
/// pixel is to be in one part.
fn furthest(shape: Shape, form: Form, line: [f32; 4], stops: Stops) -> f64 {
    let page = drawn(shape, form, line, stops);
    let pixels: Vec<_> = page.washes.iter().map(Wash::pixels).collect();
    let edges = shape.edges.map(f64::from);
    let point = |end: usize| {
        [0, 1]
            .map(|axis| edges[axis] + f64::from(line[end + axis]) * (edges[axis + 2] - edges[axis]))
    };
    let (start, end) = (point(0), point(2));
    let [right, down] = [end[0] - start[0], end[1] - start[1]];
    let at = |x: f64, y: f64| {
        let [x, y] = [x - start[0], y - start[1]];
        match form {
            Form::Radial => (x / right).hypot(y / down),
            Form::Conic => ((y.atan2(x) - down.atan2(right)) / TAU).rem_euclid(1.),
            _ => ((x * right + y * down) / (right * right + down * down)).rem_euclid(1.),
        }
    };
    // Some hundred rows and columns of a large box.
    let each = |axis: usize| {
        let (from, to) = (edges[axis].floor() as i32, edges[axis + 2].ceil() as i32);
        (from..to).step_by(((to - from) as usize / 97).max(1))
    };
    let mut most = 0f64;
    for (x, y) in each(1).flat_map(|y| each(0).map(move |x| (x, y))) {
        let [column, row] = [x, y].map(|at| at as f32 + 0.5);
        let here = |shape: &Shape| {
            let [left, top, right, bottom] = shape.edges;
            let [left, top] = [left.floor(), top.floor()];
            (left..right.ceil()).contains(&column) && (top..bottom.ceil()).contains(&row)
        };
        let mut shows = page.items.iter().filter_map(|item| match item {
            Item::Quad(index) => {
                let quad = &page.quads[*index as usize];
                here(&quad.outer).then(|| multiplied(&(0., quad.colour)).1)
            }
            Item::Image(index) => {
                let image = &page.images[*index as usize];
                let [left, top] = [image.shape.edges[0], image.shape.edges[1]];
                let [x, y] = [x - left.floor() as i32, y - top.floor() as i32];
                here(&image.shape).then(|| {
                    let nth = page.washes.iter().position(|wash| wash.key == image.key);
                    let texel = |x: u32, y: u32, i: usize| {
                        let at = (y * image.key.size[0] + x) as usize * 4 + i;
                        f64::from(pixels[nth.unwrap()][at])
                    };
                    let Some(enlarged) = image.enlarged else {
                        return std::array::from_fn(|i| texel(x as u32, y as u32, i));
                    };
                    let ([one, other], right) = enlarged.at(0, x as u32);
                    let ([upper, lower], down) = enlarged.at(1, y as u32);
                    let [right, down] = [right, down].map(|part| f64::from(part) / 2048.);
                    std::array::from_fn(|i| {
                        let row = |y| texel(one, y, i) * (1. - right) + texel(other, y, i) * right;
                        row(upper) * (1. - down) + row(lower) * down
                    })
                })
            }
            _ => panic!("neither a picture nor a box"),
        });
        let shown = shows.next().unwrap_or([0.; 4]);
        assert!(shows.next().is_none(), "two parts at {x}, {y}");
        let place = [f64::from(column), f64::from(row)];
        // The start of a turn has every colour.
        let ideal = ideal(stops, at(place[0], place[1])).filter(|_| place != start);
        let Some(ideal) = ideal else {
            continue;
        };
        for (shown, ideal) in shown.into_iter().zip(ideal) {
            most = most.max((shown - ideal).abs());
        }
    }
    most
}

#[test]
fn a_washes_pixels_hold_the_colours_at_their_middles() {
    let two = [(0., 0x000000ff), (1., 0xffffffff)];
    let glow = [(0., 0xffd6f3cc), (0.4, 0x0a62d640), (1., 0x0a62d600)];
    let hard = [
        (0., 0xd62a0aff),
        (0.3, 0xd62a0aff),
        (0.3, 0x0a62d6ff),
        (1., 0x0a62d6ff),
    ];
    let boxes = [
        [0., 0., 172., 80.],
        [12.5, 7.25, 173.5, 61.],
        [3., 4., 9., 7.],
    ];
    let forms = [
        // To a corner, and from a place outside the box.
        (Form::Radial, [0.5, 0.5, 1.2, 1.2]),
        (Form::Radial, [-0.1, 0.3, 0.6, 0.5]),
        (Form::Conic, [0.5, 0.5, 0.5, -0.5]),
        (Form::Conic, [0.25, 1.1, 0.75, 1.3]),
        (Form::Repeating, [0., 0.5, 0.17, 0.5]),
        (Form::Repeating, [0.5, 1., 0.5, 0.83]),
        (Form::Repeating, [0.2, 0.1, 0.33, 0.21]),
    ];
    for ((form, line), stops) in forms
        .iter()
        .flat_map(|form| [&two[..], &glow, &hard].map(|stops| (*form, stops)))
    {
        for size in boxes {
            let most = furthest(boxed(size), form, line, stops);
            assert!(most < 2., "{size:?} {form:?} {line:?} {stops:x?}: {most}");
        }
    }
    // In several parts, of which some are smooth.
    for (stops, (form, line)) in [(&glow[..], forms[1]), (&hard, forms[0]), (&hard, forms[6])] {
        let most = furthest(boxed([12.5, 40., 1200., 1300.]), form, line, stops);
        assert!(most < 2., "{form:?}: {most}");
    }
}

#[test]
fn a_turn_is_that_of_the_angle() {
    for nth in 0..4096 {
        let angle = f64::from(nth) / 4096.;
        let (sine, cosine) = (angle * TAU).sin_cos();
        let apart = (turn(cosine * 40., sine * 40.) - angle).abs();
        assert!(apart.min(1. - apart) < 1e-10, "{nth}: {apart}");
    }
    assert_eq!(turn(0., 0.), 0.);
}

/// What a glow over a long page takes is little, and rows with one background share a picture.
#[test]
fn a_wash_is_no_larger_than_it_has_to_be() {
    let texels = |page: &Page| -> i64 { page.washes.iter().map(|wash| wash.key.pixels()).sum() };
    let glow = [(0., 0x0a62d680), (1., 0x0a62d600)];
    let page = drawn(
        boxed([0., 0., 1290., 20000.]),
        Form::Radial,
        [0.5, 0., 1.4, 0.05],
        &glow,
    );
    assert!(texels(&page) < 100_000, "{}", texels(&page));
    // Below the glow is nothing.
    assert!(page.quads.is_empty());

    let stripes = [
        (0., 0xff0000ff),
        (0.5, 0xff0000ff),
        (0.5, 0xffffffff),
        (1., 0xffffffff),
    ];
    let page = drawn(
        boxed([0., 0., 1000., 600.]),
        Form::Repeating,
        [0., 0.5, 0.02, 0.5],
        &stripes,
    );
    assert_eq!(texels(&page), 1000);

    let conic = |y| {
        let line = [0.5, 0.5, 0.5, 0.];
        drawn(boxed([16.5, y, 120., 120.]), Form::Conic, line, &glow).washes
    };
    assert_eq!(conic(8.25), conic(5000.25));
    assert_ne!(conic(8.25), conic(8.5));
}

/// The corners of a box stay whole, and the colours meet at whole pixels.
#[test]
fn a_box_is_cut_between_its_corners() {
    let radii = [1500., 0., 30., 1030.];
    let shape = Shape {
        corners: Corners { x: radii, y: radii },
        ..boxed([0.5, 0.25, 4000., 5000.5])
    };
    let parts = parts(shape);
    let edges = |axis: usize| {
        let mut edges: Vec<f32> = parts.iter().map(|part| part.edges[axis]).collect();
        edges.dedup();
        edges
    };
    assert_eq!(edges(0)[..3], [0.5, 2048., 3072.]);
    assert_eq!(edges(1), [0.25, 2048., 3072.]);
    let area = |shape: &Shape| {
        let [left, top, right, bottom] = shape.edges.map(f64::from);
        (right - left) * (bottom - top)
    };
    assert_eq!(parts.iter().map(area).sum::<f64>(), area(&shape));
    let held = parts.iter().map(|part| part.corners.x);
    let held = held.reduce(|sum, x| std::array::from_fn(|i| sum[i] + x[i]));
    assert_eq!(held, Some(radii));
}

#[test]
fn what_repeats_within_a_pixel_shows_its_mean() {
    let stops = [
        (0., 0xff0000ff),
        (0.25, 0xff0000ff),
        (0.25, 0xff000000),
        (1., 0xff000000),
    ];
    let page = drawn(
        boxed([0., 0., 400., 300.]),
        Form::Repeating,
        [0., 0., 0.002, 0.],
        &stops,
    );
    let [quad] = &page.quads[..] else {
        panic!("more than one box");
    };
    assert_eq!((quad.colour, page.items.len()), ([255, 0, 0, 64], 1));
}

/// The middles of these pixels are on the ray where the turn starts, and ends.
#[test]
fn a_turn_starts_with_the_first_colour() {
    let hard = [
        (0., 0x0a62d6ff),
        (0.3, 0x0a62d6ff),
        (0.3, 0xffffffff),
        (1., 0xffffffff),
    ];
    let line = [0.4, 0.5, 0.4 + 0.707_106_77, 0.5 - 0.707_106_77];
    let page = drawn(boxed([58., 58., 40., 40.]), Form::Conic, line, &hard);
    let pixels = page.washes[0].pixels();
    for nth in 0..20 {
        let at = (19 - nth) * 40 + 16 + nth;
        assert_eq!(pixels[at * 4..at * 4 + 4], [0x0a, 0x62, 0xd6, 255], "{nth}");
        assert_eq!(pixels[at * 4 - 4..at * 4], [255; 4], "{nth}");
    }
}
