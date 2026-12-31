//! Pictures in wider colours than sRGB, as the windows draw them (LLP 1231.000 D3).
use exact_linux_api::{describe, raster, Raster};
use image::{codecs, ExtendedColorType::Rgb8, ImageEncoder};

/// The primaries of Display P3, of Adobe RGB (1998) and of sRGB, in the light of D50.
const P3: [[f64; 3]; 3] = [
    [0.51512, 0.2412, -0.00105],
    [0.29198, 0.69225, 0.04189],
    [0.1571, 0.06657, 0.78407],
];
const ADOBE: [[f64; 3]; 3] = [
    [0.60974, 0.31111, 0.01947],
    [0.20528, 0.62567, 0.06087],
    [0.14919, 0.06322, 0.74457],
];
const SRGB: [[f64; 3]; 3] = [
    [0.43607, 0.22249, 0.01392],
    [0.38515, 0.71687, 0.09708],
    [0.14307, 0.06061, 0.7141],
];

fn fixed(n: f64) -> [u8; 4] {
    ((n * 65536.).round() as i32).to_be_bytes()
}

/// A curve of the numbers `given`, in the form `kind` (ICC.1:2022, 10.18).
fn parametric(kind: u16, given: &[f64]) -> Vec<u8> {
    let mut tag = [&b"para\0\0\0\0"[..], &kind.to_be_bytes(), &[0; 2]].concat();
    tag.extend(given.iter().flat_map(|&n| fixed(n)));
    tag
}

/// A curve through `points` (10.6).
fn table(points: &[u16]) -> Vec<u8> {
    let count = (points.len() as u32).to_be_bytes();
    let mut tag = [&b"curv\0\0\0\0"[..], &count].concat();
    tag.extend(points.iter().flat_map(|n| n.to_be_bytes()));
    tag
}

/// The curve of sRGB and of Display P3.
fn usual() -> Vec<u8> {
    let [a, c] = [1. / 1.055, 1. / 12.92];
    parametric(3, &[2.4, a, 0.055 * a, c, 0.04045])
}

fn profile(primaries: [[f64; 3]; 3], curve: &[u8]) -> Vec<u8> {
    let xyz = |part: [f64; 3]| [b"XYZ \0\0\0\0", part.map(fixed).as_flattened()].concat();
    let [r, g, b] = primaries.map(xyz);
    let tags = [
        (b"rXYZ", &r[..]),
        (b"gXYZ", &g),
        (b"bXYZ", &b),
        (b"rTRC", curve),
        (b"gTRC", curve),
        (b"bTRC", curve),
    ];
    let mut file = vec![0; 128];
    file[16..24].copy_from_slice(b"RGB XYZ ");
    file.extend((tags.len() as u32).to_be_bytes());
    let mut at = 132 + 12 * tags.len();
    for (name, tag) in tags {
        file.extend_from_slice(name);
        file.extend((at as u32).to_be_bytes());
        file.extend((tag.len() as u32).to_be_bytes());
        at += tag.len();
    }
    file.extend(tags.map(|(_, tag)| tag).concat());
    file
}

fn shown(profile: &[u8], pixel: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = pixel;
    let raster = Raster {
        width: 1,
        height: 1,
        rgba: vec![r, g, b, 7],
    };
    let shown = raster.in_srgb(Some(profile)).rgba;
    assert_eq!(shown[3], 7);
    [shown[0], shown[1], shown[2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
}

const COLOUR: [u8; 3] = [62, 130, 127];

/// The wide ones are `COLOUR` by the matrices of CSS Color 4, section 10.
#[test]
fn a_wide_colour_is_shown_as_the_closest_of_srgb() {
    let p3 = profile(P3, &usual());
    let adobe = profile(ADOBE, &table(&[563]));
    assert!(near(shown(&p3, [80, 128, 126]), COLOUR));
    assert!(near(shown(&adobe, [89, 129, 126]), COLOUR));
    assert_eq!(shown(&p3, [255; 3]), [255; 3]);
    assert_eq!(shown(&p3, [0; 3]), [0; 3]);
    // The green of Display P3 is outside sRGB.
    assert_eq!(shown(&p3, [0, 255, 0]), [0, 255, 0]);
}

#[test]
fn every_form_of_a_curve_gives_the_same_light() {
    let light = |v: f64| ((v + 0.055) / 1.055).powf(2.4);
    let points: Vec<_> = (0..1024)
        .map(|i| {
            let v = f64::from(i) / 1023.;
            let light = if v <= 0.04045 { v / 12.92 } else { light(v) };
            (light * 65535.).round() as u16
        })
        .collect();
    let (a, c) = (1. / 1.055, 1. / 12.92);
    let longest = parametric(4, &[2.4, a, 0.055 * a, c, 0.04045, 0., 0.]);
    for x in (0..=255).step_by(3) {
        let pixel = [x, 255 - x, x / 2];
        let expected = shown(&profile(P3, &usual()), pixel);
        assert!(near(shown(&profile(P3, &table(&points)), pixel), expected));
        assert_eq!(shown(&profile(P3, &longest), pixel), expected);
        // The same power in four forms.
        let power = |curve: Vec<u8>| shown(&profile(P3, &curve), pixel);
        let expected = power(table(&[512]));
        assert_eq!(power(parametric(0, &[2.])), expected);
        assert_eq!(power(parametric(1, &[2., 1., 0.])), expected);
        assert_eq!(power(parametric(2, &[2., 1., 0., 0.])), expected);
    }
}

#[test]
fn the_colours_of_srgb_and_of_an_unknown_profile_stay() {
    let srgb = profile(SRGB, &usual());
    let whole = profile(P3, &usual());
    let mut printer = whole.clone();
    printer[16..20].copy_from_slice(b"CMYK");
    for x in 0..=255 {
        let pixel = [x, 255 - x, x / 2];
        assert_eq!(shown(&srgb, pixel), pixel);
        assert_eq!(shown(&printer, pixel), pixel);
    }
    // One that is cut off anywhere, or has a wrong place or number, breaks nothing.
    for end in 0..whole.len() {
        shown(&whole[..end], COLOUR);
        let mut damaged = whole.clone();
        damaged[end] = 0xff;
        shown(&damaged, COLOUR);
    }
}

/// Each kind of file, from the network and from the package.
#[test]
fn a_file_is_shown_in_the_colours_of_its_profile() {
    const SIDE: u32 = 16;
    let pixels = [80, 128, 126].repeat((SIDE * SIDE) as usize);
    let p3 = profile(P3, &usual());
    let write = |encoder: &mut dyn FnMut(&mut Vec<u8>)| {
        let mut file = Vec::new();
        encoder(&mut file);
        file
    };
    let jpeg = write(&mut |file| {
        let mut encoder = codecs::jpeg::JpegEncoder::new_with_quality(file, 100);
        encoder.set_icc_profile(p3.clone()).unwrap();
        encoder.write_image(&pixels, SIDE, SIDE, Rgb8).unwrap();
    });
    let webp = write(&mut |file| {
        let mut encoder = codecs::webp::WebPEncoder::new_lossless(file);
        encoder.set_icc_profile(p3.clone()).unwrap();
        encoder.write_image(&pixels, SIDE, SIDE, Rgb8).unwrap();
    });
    let png = write(&mut |file| {
        let mut info = png::Info::with_size(SIDE, SIDE);
        info.color_type = png::ColorType::Rgb;
        info.icc_profile = Some(p3.clone().into());
        let encoder = png::Encoder::with_info(file, info).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
    });
    for (name, file) in [("a.jpg", jpeg), ("a.webp", webp), ("a.png", png)] {
        let check = |raster: Raster, from: &str| {
            let pixels = raster.rgba.as_chunks::<4>().0;
            // A JPEG rounds its own colours too.
            let right = |pixel: &[u8; 4]| {
                let [r, g, b] = COLOUR;
                pixel
                    .iter()
                    .zip([r, g, b, 255])
                    .all(|(a, b)| a.abs_diff(b) <= 2)
            };
            assert!(pixels.iter().all(right), "{name} {from}: {:?}", pixels[0]);
        };
        check(raster(&file).unwrap(), "from the network");
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("assets")).unwrap();
        std::fs::write(root.path().join("assets").join(name), &file).unwrap();
        let source = format!("component App:\n  view:\n    image \"assets/{name}\"\n");
        let plan = contract::compile(&source).unwrap();
        let images = describe(root.path(), &plan, false).unwrap().images;
        check(
            raster(&images.files[&format!("assets/{name}")]).unwrap(),
            "from the package",
        );
    }
}
