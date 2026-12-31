use super::*;

const RED: [u8; 4] = [255, 0, 0, 128];
const GREEN: [u8; 4] = [0, 255, 0, 128];
const BLUE: [u8; 4] = [0, 0, 255, 128];
const BLACK: [u8; 4] = [0, 0, 0, 128];
const CLEAR: [u8; 4] = [0; 4];

fn rounded(edges: [f32; 4], x: [f32; 4], y: [f32; 4]) -> Shape {
    Shape {
        edges,
        corners: Corners { x, y },
    }
}

/// The border of a box with one radius, and sides of these widths.
fn border(edges: [f32; 4], radius: f32, widths: [f32; 4], colours: [[u8; 4]; 4]) -> Border {
    let [top, right, bottom, left] = widths;
    let [l, t, r, b] = edges;
    let less = |widths: [f32; 4]| widths.map(|width| (radius - width).max(0.));
    Border {
        outer: rounded(edges, [radius; 4], [radius; 4]),
        inner: rounded(
            [l + left, t + top, r - right, b - bottom],
            less([left, right, right, left]),
            less([top, top, bottom, bottom]),
        ),
        colours,
        patterns: [Pattern::Solid; 4],
        group: 0,
    }
}

/// How much of a pixel is in a box, along one axis.
fn part(at: usize, from: f32, to: f32) -> f64 {
    let at = at as f32;
    f64::from((to.min(at + 1.) - from.max(at)).max(0.))
}

/// What the parts leave on nothing in a square of pixels, premultiplied.
fn drawn(border: &Border, side: usize) -> Vec<[f64; 4]> {
    let mut out = vec![[0.; 4]; side * side];
    let mut blend = |x: usize, y: usize, colour: [u8; 4], covered: f64| {
        let alpha = f64::from(colour[3]) / 255. * covered;
        let own = [colour[0], colour[1], colour[2], 255].map(|part| f64::from(part) / 255.);
        let pixel = &mut out[y * side + x];
        *pixel = std::array::from_fn(|i| pixel[i] * (1. - alpha) + own[i] * alpha);
    };
    for part_of in border.parts() {
        match part_of {
            Part::Box(quad) => {
                assert_eq!((quad.hole, quad.outer.corners), Default::default());
                let [left, top, right, bottom] = quad.outer.edges;
                for (x, y) in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
                    let covered = part(x, left, right) * part(y, top, bottom);
                    blend(x, y, quad.colour, covered);
                }
            }
            Part::Mask(from, colour, covering) => {
                let Some(mask) = covering.mask() else {
                    continue;
                };
                for (nth, covered) in mask.coverage.iter().enumerate() {
                    let x = from[0] + mask.left + nth as i32 % mask.width as i32;
                    let y = from[1] + mask.top + nth as i32 / mask.width as i32;
                    blend(x as usize, y as usize, colour, f64::from(*covered) / 255.);
                }
            }
        }
    }
    out
}

fn holds(shape: &Shape, x: f32, y: f32) -> bool {
    let [left, top, right, bottom] = shape.edges;
    let ends = [[left, top], [right, top], [right, bottom], [left, bottom]];
    let within = (left..right).contains(&x) && (top..bottom).contains(&y);
    within
        && (0..4).all(|i| {
            let radii = [shape.corners.x[i], shape.corners.y[i]];
            let into = [(x - ends[i][0]).abs(), (y - ends[i][1]).abs()];
            let short = [0, 1].map(|axis| 1. - into[axis] / radii[axis]);
            radii.contains(&0.)
                || short.iter().any(|short| *short <= 0.)
                || short[0] * short[0] + short[1] * short[1] <= 1.
        })
}

/// The same by points in each pixel. One is on the side whose width it is the least part across, if that
/// side's pattern has it, or if that of one beside it with its colour does.
fn sampled(border: &Border, side: usize, has: &dyn Fn(usize, [f32; 2]) -> bool) -> Vec<[f64; 4]> {
    // Spread evenly: each has a row of its own, a golden section of the pixel from the last.
    const POINTS: usize = 256;
    let point = |nth: usize| {
        let nth = nth as f32 + 0.5;
        [(nth * 0.618_034).fract(), nth / POINTS as f32]
    };
    let [left, top, right, bottom] = border.outer.edges;
    let widths = border.widths();
    let mut out = vec![[0.; 4]; side * side];
    for nth in 0..side * side * POINTS {
        let (pixel, within) = (nth / POINTS, point(nth % POINTS));
        let x = (pixel % side) as f32 + within[0];
        let y = (pixel / side) as f32 + within[1];
        if !holds(&border.outer, x, y) || holds(&border.inner, x, y) {
            continue;
        }
        let across = [y - top, right - x, bottom - y, x - left];
        let least = (0..4).min_by(|a, b| {
            let part = |side: usize| across[side] / widths[side];
            part(*a).total_cmp(&part(*b))
        });
        let colour = border.colours[least.unwrap()];
        let mut alike = (0..4).filter(|side| border.colours[*side] == colour);
        if !alike.any(|side| has(side, [x, y])) {
            continue;
        }
        let alpha = f64::from(colour[3]) / 255. / POINTS as f64;
        let own = [colour[0], colour[1], colour[2], 255].map(|part| f64::from(part) / 255.);
        let pixel = &mut out[pixel];
        *pixel = std::array::from_fn(|i| pixel[i] + own[i] * alpha);
    }
    out
}

fn assert_drawn(name: &str, border: &Border, has: &dyn Fn(usize, [f32; 2]) -> bool) {
    let pixels = drawn(border, 48).into_iter().zip(sampled(border, 48, has));
    for (nth, (drawn, sampled)) in pixels.enumerate() {
        let apart = |i: usize| (drawn[i] - sampled[i]).abs();
        assert!(
            (0..4).all(|i| apart(i) < 0.02),
            "{name} at {:?}: {drawn:.3?}, not {sampled:.3?}",
            (nth % 48, nth / 48)
        );
    }
}

/// Where colours meet each covers its own part of a pixel, and together they are as opaque as one: no
/// seam shows, and nothing is painted twice.
#[test]
fn each_side_covers_its_own_part_of_a_pixel() {
    let four = [RED, GREEN, BLUE, BLACK];
    let whole = [2., 3., 42., 38.];
    let pages = [
        ("even", border(whole, 0., [6.; 4], four)),
        ("widths", border(whole, 0., [3., 9., 7., 2.], four)),
        ("round", border(whole, 12., [6.; 4], four)),
        ("round widths", border(whole, 12., [3., 9., 5., 2.], four)),
        (
            "between pixels",
            border([2.25, 3.5, 41.7, 38.1], 9., [1.5, 4., 2.75, 3.], four),
        ),
        ("a circle", border([1., 1., 41., 41.], 20., [5.; 4], four)),
        ("a pill", border([1., 4., 43., 24.], 10., [2.; 4], four)),
        (
            "a triangle",
            border(
                [4., 4., 36., 20.],
                0.,
                [0., 16., 16., 16.],
                [RED, CLEAR, BLUE, CLEAR],
            ),
        ),
        (
            "no gap inside",
            border([4., 4., 36., 7.], 0., [1.4, 2., 1.4, 2.], four),
        ),
        (
            "two sides",
            border(whole, 12., [4., 0., 0., 4.], [RED, CLEAR, CLEAR, BLUE]),
        ),
        ("a leaf", {
            let radii = [30., 0., 30., 0.];
            let mut leaf = border(whole, 0., [3., 4., 3., 4.], four);
            leaf.outer = rounded(leaf.outer.edges, radii, radii);
            leaf.inner = rounded(leaf.inner.edges, [26., 0., 26., 0.], [27., 0., 27., 0.]);
            leaf
        }),
    ];
    for (name, border) in pages {
        assert_drawn(name, &border, &|_, _| true);
    }
}

/// Dashes of one colour go on over a square corner, those of two are cut there, and round ones follow the
/// line in the middle of the border from the top left. A corner that two dashes share is painted once.
#[test]
fn each_dash_and_dot_covers_its_own_part_of_a_pixel() {
    let patterned = |border: Border, pattern| Border {
        patterns: [pattern; 4],
        ..border
    };
    let four = [RED, GREEN, BLUE, BLACK];
    // How far along its side a point is, and how far from its middle line.
    let along = |edges: [f32; 4], side: usize, at: [f32; 2]| {
        let [from, across] = [side % 2, (side + 1) % 2];
        let edge = edges[[1, 2, 3, 0][side]];
        (
            at[from] - edges[from],
            ((at[across] - edge).abs() - 2.).abs(),
        )
    };
    for colours in [[RED; 4], four] {
        // Four dashes of 8 and gaps of 4 fill 44, and three fill 32.
        let edges = [2., 3., 46., 35.];
        let dashed = patterned(border(edges, 0., [4.; 4], colours), Pattern::Dashed);
        assert_drawn("dashes", &dashed, &|side, at| {
            let (along, across) = along(edges, side, at);
            along % 12. < 8. && across < 2.
        });
        let edges = [2., 3., 46., 31.];
        let dotted = patterned(border(edges, 0., [4.; 4], colours), Pattern::Dotted);
        assert_drawn("dots", &dotted, &|side, at| {
            let (along, across) = along(edges, side, at);
            (along % 8. - 2.).hypot(across) < 2.
        });
    }
    // The angle of a point clockwise from the top, in ninths of a circle.
    let ninths = |[x, y]: [f32; 2]| {
        let angle = (x - 22.).atan2(22. - y);
        angle.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * 9.
    };
    let circle = |width| border([2., 2., 42., 42.], 20., [width; 4], [RED; 4]);
    let dashed = patterned(circle(4.), Pattern::Dashed);
    assert_drawn("round dashes", &dashed, &|_, at| {
        ninths(at) % 1. < 8. / (18. * std::f32::consts::TAU / 9.)
    });
    let dotted = patterned(circle(6.), Pattern::Dotted);
    assert_drawn("round dots", &dotted, &|_, at| {
        let nearest = ninths(at).round() * std::f32::consts::TAU / 9.;
        let middle = [22. + 17. * nearest.sin(), 22. - 17. * nearest.cos()];
        (at[0] - middle[0]).hypot(at[1] - middle[1]) < 3.
    });
    // Beside a solid side, dashes end where that begins.
    let mut one = border([2., 3., 46., 35.], 0., [4.; 4], [RED, BLUE, BLUE, BLUE]);
    one.patterns[0] = Pattern::Dashed;
    assert_drawn("one side", &one, &|side, at| {
        side != 0 || along(one.outer.edges, 0, at).0 % 12. < 8.
    });
}

/// The pixels that Chrome fills of a line, by its width and its length.
#[test]
fn a_line_is_filled_as_in_chrome() {
    let filled = |pattern, width: f32, length: f32| -> String {
        let mut line = border([0., 0., length, 40.], 0., [width, 0., 0., 0.], [BLACK; 4]);
        line.patterns[0] = pattern;
        let row = drawn(&line, length.max(40.) as usize);
        let part = |x: usize| match row[x][3] / (128. / 255.) {
            part if part > 0.99 => '#',
            part if part < 0.01 => '.',
            _ => '-',
        };
        (0..length as usize).map(part).collect()
    };
    for (pattern, width, line) in [
        (Pattern::Dotted, 1., "#.#.#.#.#"),
        (Pattern::Dotted, 1., "##.#.#.#.#"),
        (Pattern::Dotted, 2., "##.##..##..##"),
        (Pattern::Dotted, 2., "##..##..##..##"),
        (Pattern::Dotted, 2., "##...##..##..##"),
        (Pattern::Dotted, 2., "##.##..##..##.##"),
        (Pattern::Dotted, 3., "###..###...###..###"),
        (Pattern::Dotted, 3., "###..###...###...###"),
        (Pattern::Dotted, 3., "###...###...###...###"),
        (Pattern::Dotted, 3., "###....###...###...###"),
        (Pattern::Dotted, 3., "###....###...###....###"),
        (Pattern::Dotted, 3., "####...###...###....####"),
        (Pattern::Dashed, 1., "###..###..###"),
        (Pattern::Dashed, 2., "######....######....######"),
        // The gaps are 4.5 pixels long.
        (Pattern::Dashed, 2., "######....-#####-....######"),
        (
            Pattern::Dashed,
            5.,
            "##########....##########....##########",
        ),
        // Too short for a gap.
        (Pattern::Dashed, 5., "####################"),
        (Pattern::Dotted, 3., "###"),
    ] {
        assert_eq!(
            filled(pattern, width, line.len() as f32),
            line,
            "{width} wide"
        );
    }
    // Longer than a mask, of which each starts with the dash that is there.
    let dashes = "########....".repeat(44);
    let dashes = dashes.trim_end_matches('.');
    assert_eq!(filled(Pattern::Dashed, 4., dashes.len() as f32), dashes);
    let dots = format!("##.{}##.##", "##..".repeat(130));
    assert_eq!(filled(Pattern::Dotted, 2., dots.len() as f32), dots);
}

#[test]
fn a_border_of_one_colour_is_one_box() {
    let widths = [1., 0., 3., 0.];
    let alike = border([0., 0., 40., 40.], 8., widths, [RED, CLEAR, RED, BLUE]);
    let [Part::Box(quad)] = &alike.parts()[..] else {
        panic!("more than one box");
    };
    assert_eq!(
        (quad.outer, quad.hole, quad.colour),
        (alike.outer, alike.inner, RED)
    );
    let clear = border([0., 0., 40., 40.], 8., [1.; 4], [CLEAR; 4]);
    assert_eq!(clear.parts().len(), 0);
}

/// So a page of cards with a coloured edge has a few masks, however large its cards are.
#[test]
fn boxes_with_the_same_corners_have_the_same_masks() {
    let masks = |edges| {
        let border = border(edges, 8., [1., 1., 1., 4.], [RED, RED, RED, BLUE]);
        let parts = border.parts().into_iter();
        let masks: Vec<_> = parts
            .filter_map(|part| match part {
                Part::Mask(_, _, covering) => Some(covering),
                Part::Box(_) => None,
            })
            .collect();
        masks
    };
    let [one, other] = [[8., 8., 300., 90.], [50., 700., 900., 1900.]].map(masks);
    assert_eq!(one.len(), 6);
    assert_eq!(one, other);
}

/// A mask as large as a box of a poster would be larger than the atlas.
#[test]
fn no_mask_is_larger_than_the_atlas_holds() {
    let four = [RED, GREEN, BLUE, BLACK];
    let circle = border([0., 0., 5000., 5000.], 2500., [40.; 4], four);
    let parts = circle.parts();
    assert!(parts.len() > 4);
    for part in parts {
        let Part::Mask(_, _, covering) = part else {
            panic!("a box in a circle");
        };
        assert!(covering.size.iter().all(|side| *side <= LONGEST));
    }
}
