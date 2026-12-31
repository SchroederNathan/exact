//! The symbols of an image, Android's own and the app's. The engine's library has their outlines.
use exact_vector::{
    record::{Align, Cap, Geometry, Join, Node, Paint, Record, Seg, Shape, try_encode},
    shapes::Drawing,
};
#[cfg(all(target_os = "android", exact_canvas_images))]
use std::ffi::c_void;

#[cfg(all(target_os = "android", exact_canvas_images))]
unsafe extern "C" {
    fn exact_uniform_symbol(
        name: *const u8,
        length: usize,
        out: *mut c_void,
        give: unsafe extern "C" fn(*mut c_void, *const u8, usize),
    );
}

/// The drawing of a symbol by its name in the scene, if there is one.
#[cfg(all(target_os = "android", exact_canvas_images))]
pub fn of(name: &str) -> Option<Drawing> {
    unsafe extern "C" fn take(out: *mut c_void, text: *const u8, length: usize) {
        // SAFETY: Both live as long as the call, and `out` is the list below.
        let (out, text) = unsafe {
            let out = &mut *out.cast::<Vec<u8>>();
            (out, std::slice::from_raw_parts(text, length))
        };
        out.extend_from_slice(text);
    }
    let mut text: Vec<u8> = vec![];
    // SAFETY: The engine's library keeps none of these. As a link dependency it stays loaded.
    unsafe { exact_uniform_symbol(name.as_ptr(), name.len(), (&raw mut text).cast(), take) };
    read(std::str::from_utf8(&text).ok()?)
}

/// Reads a symbol as the engine's library writes it for the host: `exact-vec:`, the view box and the flags,
/// and then each segment.
fn read(text: &str) -> Option<Drawing> {
    let (header, path) = text.strip_prefix("exact-vec:")?.split_once(':')?;
    let [x, y, width, height, flags] = numbers(header)?;
    let segment = |text: &str| {
        let (verb, at) = text.split_at_checked(1)?;
        match verb {
            "M" => numbers(at).map(|[x, y]| Seg::Move(x, y)),
            "L" => numbers(at).map(|[x, y]| Seg::Line(x, y)),
            "C" => numbers(at).map(|[a, b, c, d, x, y]| Seg::Cubic(a, b, c, d, x, y)),
            _ => (text == "Z").then_some(Seg::Close),
        }
    };
    let path = path.split_terminator(';').map(segment);
    let flags = flags as u8;
    let (fill, stroke) = match flags & 1 {
        0 => (Paint::None, Paint::Current),
        _ => (Paint::Current, Paint::None),
    };
    let shape = Shape {
        geometry: Geometry::Path(path.collect::<Option<_>>()?),
        fill,
        fill_opacity: 1.,
        even_odd: flags & 2 != 0,
        stroke,
        stroke_opacity: 1.,
        width: 2.,
        cap: Cap::Round,
        join: Join::Round,
        miter: 4.,
        dashes: vec![],
        dash_offset: 0.,
    };
    let node = Node {
        parent: None,
        transform: None,
        opacity: 1.,
        shape: Some(shape),
    };
    let record = Record {
        view_box: Some([x, y, width, height]),
        align: Align::Fit(1, 1),
        nodes: vec![node],
        ..Record::default()
    };
    Drawing::read(&try_encode(&record).ok()?).ok()
}

fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let numbers = text.split(',').map(|number| number.parse().ok());
    numbers.collect::<Option<Vec<_>>>()?.try_into().ok()
}

#[cfg(test)]
#[test]
fn a_symbol_is_the_outline_that_the_host_draws() {
    let of = |text| {
        let drawing = read(text)?;
        let record = drawing.now(&[]).record;
        assert_eq!(record.view_box, Some([0., 0., 8., 8.]));
        assert_eq!((record.align, record.slice), (Align::Fit(1, 1), false));
        record.nodes[0].shape.clone()
    };
    let filled = of("exact-vec:0,0,8,8,3:M0,0;L8,0;C8,1,8,2,8,8;Z;").unwrap();
    let path = vec![
        Seg::Move(0., 0.),
        Seg::Line(8., 0.),
        Seg::Cubic(8., 1., 8., 2., 8., 8.),
        Seg::Close,
    ];
    assert_eq!(filled.geometry, Geometry::Path(path));
    assert_eq!((filled.fill, filled.stroke), (Paint::Current, Paint::None));
    assert!(filled.even_odd);
    let lined = of("exact-vec:0,0,8,8,0:M0,0;L8,8;").unwrap();
    assert_eq!((lined.fill, lined.stroke), (Paint::None, Paint::Current));
    assert_eq!(
        (lined.width, lined.cap, lined.join),
        (2., Cap::Round, Join::Round)
    );
    for wrong in [
        "",
        "symbol:none",
        "exact-vec:0,0,8,8,0:M0;",
        "exact-vec:0,0,8,8:M0,0;",
    ] {
        assert!(read(wrong).is_none(), "{wrong}");
    }
}

#[cfg(all(test, exact_canvas_images, exact_scene_admission))]
#[test]
fn a_symbol_has_the_colour_of_a_text_unless_it_has_its_own() {
    use exact_painted::{Figure, Roles, read};
    use exact_scene::{
        ColourRole, ColourRoles, ImageSource, ImageStyle, Item, Kind, Node, Producer, Side,
        Snapshot, Tables, TextColour,
    };
    const TEXT: [u32; 2] = [0x1122_33ff, 0x4455_66ff];
    const OWN: [u32; 2] = [0x7788_99ff, 0xaabb_ccff];
    let (link, label) = (ColourRole::LinkText as u32, ColourRole::CanvasText as u32);
    // Of a symbol: its own colour by its number and as a pair, and that of a text in the same two ways.
    let shown = |kind,
                 own: (u32, Option<[u32; 2]>),
                 text: (Option<ColourRole>, Option<[u32; 2]>)| {
        let mut tables = Tables::default();
        tables.roots.push(1);
        tables.items.push(Item {
            node: Node::new(1, 1, Kind::Image as u32, 0, 0., 0., 24., 24.),
            children: vec![],
        });
        let sides = &mut tables.sides;
        ImageSource::of_mut(sides).insert(1, (ImageSource::new(1, kind), "heart".into()));
        if let Some(style) = ImageStyle::for_image(1, 0, 0, own.1, own.0, (0, 0, &[])) {
            ImageStyle::of_mut(sides).insert(1, (style, String::new()));
        }
        if let Some(symbol_tint) = text.0 {
            let roles = ColourRoles {
                node: 1,
                symbol_tint,
                ..ColourRoles::default()
            };
            ColourRoles::of_mut(sides).insert(1, (roles, String::new()));
        }
        if let Some([light, dark]) = text.1 {
            TextColour::of_mut(sides).insert(1, (TextColour::new(1, light, dark), String::new()));
        }
        let whole = Producer::new(1, 1).unwrap().next(tables).unwrap().unwrap();
        let mut scene = Snapshot::default();
        scene.apply(&whole).unwrap();
        let read = read(&scene).unwrap();
        let drawing = &read.display[0];
        let Some(Figure::Picture(picture)) = drawing.figure.as_deref() else {
            panic!()
        };
        let Roles { tint, .. } = drawing.roles;
        (u32::from(tint), picture.tint)
    };
    let symbol = |own, text| shown(2, own, text);
    assert_eq!(symbol((0, None), (None, None)), (0, None));
    assert_eq!(symbol((0, None), (None, Some(TEXT))), (0, Some(TEXT)));
    assert_eq!(symbol((0, Some(OWN)), (None, Some(TEXT))), (0, Some(OWN)));
    let role = Some(ColourRole::CanvasText);
    assert_eq!(symbol((0, None), (role, None)).0, label);
    assert_eq!(symbol((0, Some(OWN)), (role, None)), (0, Some(OWN)));
    assert_eq!(symbol((link, None), (role, Some(TEXT))).0, link);
    // The number has a place to be replaced in.
    assert!(symbol((link, None), (None, None)).1.is_some());
    // A photo has the colour of a text no more than a box does.
    assert_eq!(shown(1, (0, None), (None, Some(TEXT))), (0, None));
}
