use super::{pictures::*, *};
use exact_painted::Cast;
use exact_uniform_text::Mask;

const INK: u32 = 0x1020_3080;

fn cast(offset: [f32; 2], deviation: f32) -> Cast {
    Cast {
        offset,
        deviation,
        colours: [INK, 0xff],
    }
}

fn lowered(list: &[Drawing], pictures: &Pictures, scale: f32) -> Page {
    lower(
        list,
        &[],
        pictures,
        &Vectors::default(),
        Scheme::Light,
        scale,
    )
    .unwrap()
}

fn plain(list: &[Drawing]) -> Page {
    lowered(list, &Pictures::default(), 1.)
}

/// A text with this shadow.
fn shaded(text: &str, size: f32, cast: Cast) -> Drawing {
    let style = FontStyle {
        size,
        ..FontStyle::default()
    };
    Drawing {
        decor: Some(Box::new(Decor {
            text: Some(cast),
            ..Decor::default()
        })),
        ..written(text, &style)
    }
}

/// Drawings in a node that casts this shadow of them.
fn casting(cast: Cast, list: &[Drawing]) -> Vec<Drawing> {
    let faded = Some(Arc::new(Faded {
        node: 1,
        opacity: 1.,
        casts: vec![cast],
        within: None,
        around: None,
    }));
    let within = |drawing: &Drawing| Drawing {
        faded: faded.clone(),
        ..drawing.clone()
    };
    list.iter().map(within).collect()
}

/// What masks cover of each pixel of a square, together.
fn covered(masks: impl Iterator<Item = ([i32; 2], Mask)>, side: i32) -> Vec<f64> {
    let mut clear = vec![1.; (side * side) as usize];
    for ([left, top], mask) in masks {
        for (at, part) in (0..).zip(&mask.coverage) {
            let [x, y] = [left + at % mask.width as i32, top + at / mask.width as i32];
            if (0..side).contains(&x) && (0..side).contains(&y) {
                clear[(y * side + x) as usize] *= 1. - f64::from(*part) / 255.;
            }
        }
    }
    clear.into_iter().map(|clear| 1. - clear).collect()
}

/// The same moved and, if there is a deviation, blurred, a pixel at a time.
fn blurred(covers: &[f64], side: i32, by: i32, deviation: f64) -> Vec<f64> {
    let weight = |far: i32| match deviation > 0. {
        true => (-f64::from(far * far) / 2. / deviation / deviation).exp(),
        false => f64::from(u8::from(far == 0)),
    };
    let all: f64 = (-99..=99).map(weight).sum();
    // Rows become columns, so twice is both ways.
    let pass = |from: &[f64]| -> Vec<f64> {
        let at = |at: i32| {
            let [row, to] = [at % side, at / side - by];
            let near = (0..side).map(|x| weight(x - to) * from[(row * side + x) as usize]);
            near.sum::<f64>() / all
        };
        (0..side * side).map(at).collect()
    };
    pass(&pass(covers))
}

fn letters(page: &Page) -> impl Iterator<Item = ([i32; 2], Mask)> {
    page.items.iter().filter_map(|item| {
        let Item::Glyph(glyph) = item else {
            return None;
        };
        let mask = exact_uniform_text::rasterize(&glyph.key)?;
        Some((
            [glyph.origin[0] + mask.left, glyph.origin[1] + mask.top],
            mask,
        ))
    })
}

#[test]
fn a_shadow_of_a_text_is_its_letters_again_under_all_of_them() {
    let page = plain(&[shaded("one two", 17., cast([2., 3.], 0.))]);
    let [Item::Shade(index), rest @ ..] = &page.items[..] else {
        panic!("{:?}", page.items)
    };
    assert!(rest.iter().all(|item| matches!(item, Item::Glyph(_))));
    let shade = &page.shades[*index as usize];
    assert_eq!(shade.colour, INK.to_be_bytes());
    let places: Vec<_> = shade.masks().map(|(at, _)| at).collect();
    let moved: Vec<_> = letters(&page).map(|([x, y], _)| [x + 2, y + 3]).collect();
    assert_eq!(places, moved);
    // They show the masks of the letters.
    let mut host = Host::new();
    let bare = Drawing {
        decor: None,
        ..shaded("one two", 17., cast([0.; 2], 0.))
    };
    assert!(uploads(&host.show(&plain(&[bare]), 0)) > 0);
    assert_eq!(uploads(&host.show(&page, 0)), 0);
}

#[test]
fn a_blurred_shadow_is_what_is_over_it_blurred_by_a_gaussian() {
    const SIDE: i32 = 120;
    let mut text = shaded("Wave", 24., cast([4.; 2], 2.5));
    text.rectangle.1 = 30.;
    let page = plain(std::slice::from_ref(&text));
    let expected = blurred(&covered(letters(&page), SIDE), SIDE, 4, 2.5);
    let furthest = |page: &Page| {
        let [shade] = &page.shades[..] else {
            panic!("one shadow")
        };
        let drawn = covered(shade.masks(), SIDE);
        let far = drawn
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs() * 255.);
        assert!(drawn.iter().sum::<f64>() > 200.);
        far.fold(0., f64::max)
    };
    let most = furthest(&page);
    assert!(most < 1.5, "{most}");
    // Letters that are clear cast it too, and so does a box that has nothing else.
    text.colour = Some([0; 2]);
    assert!(furthest(&plain(std::slice::from_ref(&text))) < 1.5);
    let bare = Drawing {
        decor: None,
        colour: None,
        ..text
    };
    let page = plain(&casting(cast([4.; 2], 2.5), &[bare]));
    assert!(matches!(
        page.items[..],
        [Item::Shade(_), Item::Glyph(_), ..]
    ));
    assert_eq!(page.fades, []);
    assert!(furthest(&page) < 1.5);
}

#[test]
fn a_shadow_is_blurred_once_wherever_its_text_is() {
    let at = |y: f32| Drawing {
        rectangle: (10., y, 100., 40.),
        ..shaded("Once", 15., cast([0., 1.], 3.))
    };
    let mut host = Host::new();
    host.show(&plain(&[at(10.)]), 0);
    let kept = host.renderer.atlas.masks.len();
    assert_eq!(uploads(&host.draw(7)), 0);
    assert_eq!(uploads(&host.show(&plain(&[at(40.), at(90.)]), 0)), 0);
    assert_eq!(host.renderer.atlas.masks.len(), kept);
}

#[test]
fn an_opaque_box_casts_the_shadow_of_its_shape() {
    let card = Drawing {
        rectangle: (10., 10., 80., 60.),
        ..boxed(Paint {
            background_light: 0xffff_ffff,
            top_left_x: 9.,
            top_left_y: 9.,
            ..bordered(2.)
        })
    };
    let inside = |rectangle, colour| Drawing {
        node: 8,
        rectangle,
        ..boxed(Paint {
            background_light: colour,
            ..Paint::default()
        })
    };
    let kinds = |list: &[Drawing]| {
        let page = plain(&casting(cast([0., 2.], 4.), list));
        let kind = |item: &Item| match item {
            Item::Shadow(index) => {
                let shadow = &page.shadows[*index as usize];
                assert_eq!(shadow.deviation(), 4.);
                assert_eq!(shadow.caster().edges, [10., 12., 90., 72.]);
                'b'
            }
            Item::Shade(_) => 's',
            Item::Quad(_) => 'q',
            _ => '?',
        };
        page.items.iter().map(kind).collect::<String>()
    };
    let small = inside((12., 20., 40., 40.), 0xff00_00ff);
    assert_eq!(kinds(&[card.clone(), small.clone()]), "bqqq");
    // One that is over its edge or its corner, or a card that shows what is under it.
    let over = inside((60., 20., 40., 40.), 0xff00_00ff);
    assert_eq!(kinds(&[card.clone(), over]), "sqqq");
    let corner = inside((10., 10., 20., 20.), 0xff00_00ff);
    assert_eq!(kinds(&[card, corner]), "sqqq");
    assert_eq!(
        kinds(&[Drawing {
            rectangle: (10., 10., 80., 60.),
            ..boxed(filled())
        }]),
        "sq"
    );
}

/// What a clip cuts away casts no shadow, and what fades casts a lighter one.
#[test]
fn a_shadow_is_of_what_shows() {
    let half = |node, rectangle, within, faded| Drawing {
        node,
        rectangle,
        within,
        faded,
        ..boxed(Paint {
            background_light: 0x0000_00ff,
            ..Paint::default()
        })
    };
    let cast_all = Some(Arc::new(Faded {
        node: 1,
        opacity: 1.,
        casts: vec![cast([0.; 2], 0.)],
        within: None,
        around: None,
    }));
    let clipper = Clipper {
        node: 5,
        within: None,
        clip: (0., 0., 20., 20.),
        content: None,
    };
    let list = [
        half(6, (10., 10., 30., 30.), Some(5), cast_all.clone()),
        half(
            7,
            (40., 0., 10., 10.),
            None,
            faded(3, 0.5, cast_all.clone()),
        ),
        half(
            8,
            (45., 0., 10., 10.),
            None,
            faded(3, 0.5, cast_all.clone()),
        ),
        // A border without its right side.
        Drawing {
            rectangle: (0., 30., 20., 20.),
            faded: cast_all,
            ..boxed(Paint {
                left_light: 0xff00_00ff,
                right_light: 0,
                ..bordered(4.)
            })
        },
    ];
    let (pictures, vectors) = (Pictures::default(), Vectors::default());
    let page = lower(&list, &[clipper], &pictures, &vectors, Scheme::Light, 1.).unwrap();
    let covers = covered(page.shades[0].masks(), 64);
    let at = |x: usize, y: usize| (covers[y * 64 + x] * 255.).round() as u8;
    assert_eq!([at(15, 15), at(25, 15), at(15, 25)], [255, 0, 0]);
    let border = [at(10, 31), at(1, 40), at(10, 40), at(18, 40)];
    assert_eq!(border, [255, 255, 0, 0]);
    assert_eq!(
        [at(42, 5), at(47, 5), at(52, 5), at(57, 5)],
        [128, 128, 128, 0]
    );
}

/// A gradient that is drawn as a picture casts the shadow of its box, as one along a line does.
#[test]
fn a_gradient_casts_the_shadow_of_its_box() {
    let gradient = |form| exact_painted::Gradient {
        form,
        line: [0.5, 0.5, 1.5, 1.5],
        stops: [(); 2].map(|()| vec![(0., 0xff00_0080), (1., 0x0000_ff80)]),
    };
    let radial = gradient(exact_painted::Form::Radial);
    for (gradients, part) in [
        (vec![gradient(exact_painted::Form::Linear)], 128),
        (vec![radial.clone()], 128),
        (vec![radial.clone(), radial], 192),
    ] {
        let card = Drawing {
            decor: Some(Box::new(Decor {
                gradients,
                ..Decor::default()
            })),
            ..boxed(Paint::default())
        };
        let card = Drawing {
            rectangle: (10., 10., 40., 40.),
            ..card
        };
        let page = plain(&casting(cast([4.; 2], 0.), &[card]));
        assert_eq!(page.shades[0].images, []);
        let covers = covered(page.shades[0].masks(), 64);
        let at = |x: usize, y: usize| (covers[y * 64 + x] * 255.).round() as u8;
        assert_eq!(
            [at(13, 30), at(14, 14), at(53, 53), at(54, 30)],
            [0, part, part, 0]
        );
    }
}

/// The clear parts of a picture cast nothing, and neither does what its corners cut away.
#[test]
fn a_picture_casts_the_shadow_of_its_pixels() {
    const SIDE: i32 = 170;
    let row = [[9, 9, 9, 255].repeat(20), [0; 4].repeat(20)].concat();
    let photo = Picture {
        size: [40, 40],
        pixels: row.repeat(40).into(),
    };
    let known = having(&photo);
    // The shader enlarges the large one.
    for (deviation, side) in [(0., 40.), (3., 40.), (9., 40.), (3., 130.)] {
        let round = Drawing {
            paint: Some(Paint {
                bottom_left_x: 12.,
                bottom_left_y: 12.,
                ..Paint::default()
            }),
            ..image((10., 10., side, side), 1)
        };
        let page = lowered(&casting(cast([4.; 2], deviation), &[round]), &known, 1.);
        let [Item::Shade(_), Item::Image(_)] = page.items[..] else {
            panic!("{:?}", page.items)
        };
        assert_eq!(page.images[0].enlarged.is_some(), side > 40.);
        assert_eq!(page.shades[0].masks().count(), 0);
        let shadow = page.shades[0].images[0];
        assert_eq!(shadow.tint, Some(INK.to_be_bytes()));
        let raster = shadow.key.resample(&photo);
        let columns = shadow.key.size[0] as i32;
        let [left, top, right, bottom] = shadow.shape.edges.map(|edge| edge as i32);
        let seen = |x: i32, y: i32| {
            let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
            let at = || ((y - top) * columns + x - left) as usize;
            f64::from(if inside { 255 - raster[at()] } else { 0 })
        };
        // The left half of its box, without the corner.
        let corner = Shape {
            edges: [0., 0., side, side],
            corners: Corners {
                x: [0., 0., 0., 12.],
                y: [0., 0., 0., 12.],
            },
        };
        let (corner, _) = Outline::of_box(&corner, &Shape::default());
        let corner = corner.rasterize().unwrap();
        let sharp = |at: i32| {
            let [x, y] = [at % SIDE - 10, at / SIDE - 10];
            if x < 0 || y < 0 || x >= side as i32 || y >= side as i32 {
                return 0.;
            }
            let part = (x as f64 + 0.5) / f64::from(side) * 40. - 0.5;
            let covers = corner.coverage[(y * side as i32 + x) as usize];
            (20. - part).clamp(0., 1.) * f64::from(covers) / 255.
        };
        let covers: Vec<f64> = (0..SIDE * SIDE).map(sharp).collect();
        let mut most = 0f64;
        for (at, expected) in (0..).zip(blurred(&covers, SIDE, 4, deviation.into())) {
            most = most.max((seen(at % SIDE, at / SIDE) - expected * 255.).abs());
        }
        let bound = if deviation < 8. { 2. } else { 0.03 * 255. };
        assert!(most < bound, "{deviation} {side}: {most}");
    }
}

/// The parts that it is drawn in cast one shadow together, which is that of its box.
#[test]
fn a_picture_larger_than_a_texture_casts_one_shadow() {
    let photo = Picture {
        size: [5000, 4],
        pixels: vec![255; 5000 * 4 * 4].into(),
    };
    let wide = image((10., 10., 5000., 4.), 1);
    let page = lowered(&casting(cast([0., 3.], 1.), &[wide]), &having(&photo), 1.);
    assert!(matches!(
        page.items[..],
        [Item::Shade(_), Item::Image(_), Item::Image(_)]
    ));
    let shade = &page.shades[0];
    assert!(shade.images.is_empty());
    let middle = |([left, top], mask): ([i32; 2], Mask)| {
        let row = (15 - top) as u32 * mask.width;
        let columns = (left..left + mask.width as i32).zip(row as usize..);
        columns
            .map(|(x, at)| (x, mask.coverage[at]))
            .collect::<Vec<_>>()
    };
    let seen: Vec<_> = shade.masks().flat_map(middle).collect();
    let inside = seen.iter().filter(|(x, _)| (13..5007).contains(x));
    let darkest = seen.iter().map(|(_, cover)| *cover).max();
    assert!(
        inside.clone().count() == 4994 && inside.into_iter().all(|(_, it)| Some(*it) == darkest)
    );
}

fn soft(blur: f32, mut drawing: Drawing) -> Drawing {
    drawing.decor.get_or_insert_default().blur = blur;
    drawing
}

/// How far two pictures are from each other, in steps.
fn furthest(a: &[f64], b: &[f64]) -> f64 {
    let far = a.iter().zip(b).map(|(a, b)| (a - b).abs() * 255.);
    far.fold(0., f64::max)
}

#[test]
fn a_blurred_text_is_its_letters_blurred_by_a_gaussian() {
    const SIDE: i32 = 120;
    let style = FontStyle {
        size: 24.,
        ..FontStyle::default()
    };
    let mut text = written("Wave", &style);
    text.rectangle.1 = 30.;
    text.colour = Some([0x1122_3344, 0]);
    let sharp = covered(letters(&plain(std::slice::from_ref(&text))), SIDE);
    let page = plain(&[soft(2.5, text)]);
    assert!(matches!(page.items[..], [Item::Shade(_)]));
    let shade = &page.shades[0];
    assert_eq!(shade.colour, [0x11, 0x22, 0x33, 0x44]);
    let most = furthest(
        &covered(shade.masks(), SIDE),
        &blurred(&sharp, SIDE, 0, 2.5),
    );
    assert!(most < 1.5, "{most}");
}

#[test]
fn a_blurred_box_is_all_of_its_shadow() {
    let round = Paint {
        top_left_x: 9.,
        top_left_y: 9.,
        ..filled()
    };
    let card = Drawing {
        rectangle: (30., 20., 80., 60.),
        ..boxed(round)
    };
    let shape = plain(std::slice::from_ref(&card)).quads[0].outer;
    let page = plain(&[soft(6., card)]);
    assert!(matches!(page.items[..], [Item::Shadow(_)]));
    let shadow = page.shadows[0];
    assert_eq!((shadow.caster(), shadow.deviation()), (shape, 6.));
    // The pixel that it is cut out of shows nothing.
    let [x, y] = shadow.origin.map(|at| at as f32);
    assert_eq!(shadow.of.edges, [x, y, x + 1., y + 1.]);
    assert_eq!(shadow.mask.mask().coverage[0], 0);
}

/// The pixels of a picture of `side` device pixels each way, as the shader shows them, by channel.
fn shown(image: &Image, photo: &Picture, side: i32) -> [Vec<f64>; 4] {
    let raster = image.key.resample(photo);
    let [columns, rows] = image.key.size;
    let mut pitched = vec![0; ((columns * 4 + 12) * rows) as usize];
    image
        .key
        .resample_into(photo, &mut pitched, columns as usize * 4 + 12);
    let row = columns as usize * 4;
    let same = pitched.chunks(row + 12).zip(raster.chunks(row));
    assert!(same.into_iter().all(|(a, b)| a[..row] == *b));
    let [left, top, right, bottom] = image.shape.edges.map(|edge| edge as i32);
    std::array::from_fn(|channel| {
        let texel =
            |x: u32, y: u32| f64::from(raster[((y * columns + x) * 4) as usize + channel]) / 255.;
        let seen = |at: i32| {
            let [x, y] = [at % side, at / side];
            if x < left || y < top || x >= right || y >= bottom {
                return 0.;
            }
            let [x, y] = [(x - left) as u32, (y - top) as u32];
            let Some(enlarged) = image.enlarged else {
                return texel(x, y);
            };
            let [(x, right), (y, down)] = [enlarged.at(0, x), enlarged.at(1, y)];
            let [right, down] = [right, down].map(|part| f64::from(part) / 2048.);
            let row = |y| texel(x[0], y) * (1. - right) + texel(x[1], y) * right;
            row(y[0]) * (1. - down) + row(y[1]) * down
        };
        (0..side * side).map(seen).collect()
    })
}

/// It is blurred together with the colour under it, and clear beyond its edges.
#[test]
fn a_blurred_picture_is_its_box_blurred_by_a_gaussian() {
    const SIDE: i32 = 200;
    let pixel = |at: u32| [(at % 50 * 5) as u8, 90, 10, 255];
    let clear = |at: u32| if at % 50 < 25 { pixel(at) } else { [0; 4] };
    let photo = Picture {
        size: [50, 50],
        pixels: (0..2500).flat_map(clear).collect(),
    };
    let known = having(&photo);
    let mut card = image((60., 60., 75., 75.), 1);
    card.paint = Some(Paint {
        background_light: 0x0000_ffff,
        bottom_right_x: 20.,
        bottom_right_y: 20.,
        ..Paint::default()
    });
    let sharp = lowered(std::slice::from_ref(&card), &known, 1.);
    let [Item::Quad(_), Item::Image(_)] = sharp.items[..] else {
        panic!("{:?}", sharp.items)
    };
    let corner = sharp.quads[0].outer;
    let (corner, at) = Outline::of_box(&corner, &Shape::default());
    let mask = corner.rasterize().unwrap();
    let cover = covered(
        [(
            std::array::from_fn(|i| at[i] + [mask.left, mask.top][i]),
            mask,
        )]
        .into_iter(),
        SIDE,
    );
    let square = Image {
        shape: Shape {
            corners: Corners::default(),
            ..sharp.images[0].shape
        },
        ..sharp.images[0]
    };
    let channels = shown(&square, &photo, SIDE);
    let whole: [Vec<f64>; 4] = std::array::from_fn(|channel| {
        let under = [0., 0., 1., 1.][channel];
        let both = channels[channel].iter().zip(&channels[3]).zip(&cover);
        both.map(|((over, alpha), cover)| (over + under * (1. - alpha)) * cover)
            .collect()
    });
    for deviation in [2.5, 7., 8., 17., 30.] {
        let page = lowered(&[soft(deviation, card.clone())], &known, 1.);
        let [Item::Image(_)] = page.items[..] else {
            panic!("{:?}", page.items)
        };
        assert_eq!(page.images[0].enlarged.is_some(), deviation >= 8.);
        let seen = shown(&page.images[0], &photo, SIDE);
        for (seen, whole) in seen.iter().zip(&whole) {
            let most = furthest(seen, &blurred(whole, SIDE, 0, deviation.into()));
            assert!(most < 3., "{deviation}: {most}");
        }
    }
    // A tinted one has a colour of its own, so its box is blurred apart.
    let mut tinted = card.clone();
    let Some(Figure::Picture(picture)) = tinted.figure.as_deref_mut() else {
        panic!("{tinted:?}")
    };
    picture.tint = Some([0x1122_33ff; 2]);
    let page = lowered(&[soft(3., tinted)], &known, 1.);
    assert!(matches!(page.items[..], [Item::Shadow(_), Item::Image(_)]));
    // The shadow of a blurred picture is blurred by both.
    let page = lowered(&casting(cast([4.; 2], 9.), &[soft(12., card)]), &known, 1.);
    let shadow = page.shades[0].images[0];
    let raster = shadow.key.resample(&photo);
    let columns = shadow.key.size[0] as i32;
    let [left, top, right, bottom] = shadow.shape.edges.map(|edge| edge as i32);
    let seen = |at: i32| {
        let [x, y] = [at % SIDE, at / SIDE];
        let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
        let at = || ((y - top) * columns + x - left) as usize;
        f64::from(if inside { 255 - raster[at()] } else { 0 }) / 255.
    };
    let seen: Vec<f64> = (0..SIDE * SIDE).map(seen).collect();
    let most = furthest(&seen, &blurred(&whole[3], SIDE, 4, 15.));
    assert!(most < 0.03 * 255., "{most}");
}

/// Its edges are repeated beyond it, so that it is whole up to the border, which stays sharp.
#[test]
fn a_blurred_picture_with_a_border_ends_at_it() {
    const SIDE: i32 = 200;
    let photo = Picture {
        size: [50, 50],
        pixels: (0..2500u32)
            .flat_map(|at| [(at % 50 * 3) as u8, (at / 50 * 3) as u8, 10, 255])
            .collect(),
    };
    let known = having(&photo);
    let mut card = image((80., 80., 41., 41.), 1);
    card.paint = Some(Paint {
        background_light: 0x0000_ffff,
        top_left_x: 10.,
        top_left_y: 10.,
        ..bordered(3.)
    });
    let sharp = lowered(std::slice::from_ref(&card), &known, 1.);
    let shape = sharp.images[0].shape;
    let own = shown(&sharp.images[0], &photo, SIDE);
    let [left, top, right, bottom] = shape.edges.map(|edge| edge as i32);
    for deviation in [2.5, 17., 25.] {
        let page = lowered(&[soft(deviation, card.clone())], &known, 1.);
        assert_eq!((&page.items, &page.quads), (&sharp.items, &sharp.quads));
        assert_eq!(page.images[0].shape, shape);
        assert_eq!(page.images[0].enlarged.is_some(), deviation >= 16.);
        let seen = shown(&page.images[0], &photo, SIDE);
        for (seen, own) in seen.iter().zip(&own).step_by(3) {
            let near = |at: i32| {
                let (x, y) = (at % SIDE, at / SIDE);
                own[(y.clamp(top, bottom - 1) * SIDE + x.clamp(left, right - 1)) as usize]
            };
            let wider: Vec<f64> = (0..SIDE * SIDE).map(near).collect();
            let mut whole = blurred(&wider, SIDE, 0, deviation.into());
            for (at, whole) in (0..).zip(&mut whole) {
                let (x, y) = (at % SIDE, at / SIDE);
                if !(left..right).contains(&x) || !(top..bottom).contains(&y) {
                    *whole = 0.;
                }
            }
            let most = furthest(seen, &whole);
            let bound = if deviation < 20. { 3. } else { 5. };
            assert!(most < bound, "{deviation}: {most}");
        }
    }
    // Its border is there before the picture is.
    let page = lowered(&[soft(8., card)], &Pictures::default(), 1.);
    assert!(matches!(page.items[..], [Item::Quad(_), ..]));
}

#[test]
fn what_a_blur_does_not_hold_is_named() {
    let photo = Picture {
        size: [5000, 4],
        pixels: vec![255; 5000 * 4 * 4].into(),
    };
    let radial = exact_painted::Gradient {
        form: exact_painted::Form::Radial,
        line: [0.5, 0.5, 1.5, 1.5],
        stops: [(); 2].map(|()| vec![(0., 0xff00_0080), (1., 0x0000_ff80)]),
    };
    let wide = |deviation| soft(deviation, image((10., 10., 5000., 4.), 1));
    let manner = Manner {
        scheme: Scheme::Light,
        scale: 1.,
        by: [0.; 2],
        looks: &[],
        lines: &[],
        colours: Default::default(),
    };
    let list = [
        soft(4., boxed(bordered(2.))),
        // The parts that the picture is drawn in, together.
        wide(4.),
        wide(9.),
        soft(
            4.,
            Drawing {
                decor: Some(Box::new(Decor {
                    gradients: vec![radial],
                    ..Decor::default()
                })),
                ..boxed(Paint::default())
            },
        ),
    ];
    let vectors = Vectors::default();
    let (page, refused) = lower_rest(&list, &[], &having(&photo), &vectors, manner);
    assert!(matches!(page.items[..], [Item::Image(_)]));
    let named = [
        "a blur of a border yet",
        "a blur of so large a picture yet",
        "a blur of a gradient yet",
    ];
    assert_eq!(refused.len(), named.len());
    for (refused, named) in refused.iter().zip(named) {
        assert!(refused.contains(named), "{refused}");
    }
}
