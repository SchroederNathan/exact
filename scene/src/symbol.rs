use crate::ImageStyle;

impl ImageStyle {
    /// Shared by direct scene publication and the image host's snapshot bridge.
    pub fn for_image(
        node: u32,
        fit: u32,
        extend: u32,
        tint: Option<[u32; 2]>,
        symbol_ink: u32,
        (rendering, value, palette): (u32, u32, &[[u32; 3]]),
    ) -> Option<Self> {
        if fit == 0
            && extend == 0
            && tint.is_none()
            && symbol_ink == 0
            && rendering == 0
            && value == 0
        {
            return None;
        }
        let [light, dark] = tint.unwrap_or_default();
        let mut row = Self {
            node,
            fit,
            extend,
            tint: tint.is_some().into(),
            light,
            dark,
            symbol_ink,
            symbol_rendering: rendering,
            palette_count: palette.len() as u32 | (value << 2),
            ..Self::default()
        };
        if let [a, ..] = palette {
            [row.palette_1_light, row.palette_1_dark, row.palette_1_role] = *a;
        }
        if let [_, b, ..] = palette {
            [row.palette_2_light, row.palette_2_dark, row.palette_2_role] = *b;
        }
        if let [_, _, c] = palette {
            [row.palette_3_light, row.palette_3_dark, row.palette_3_role] = *c;
        }
        Some(row)
    }
}

#[test]
fn a_snapshot_accepts_draw_and_gradient_together() {
    use crate::{Item, Kind, Node, Producer, Sides, Snapshot, Tables};

    let modes = (2 << 5) | (2 << 7);
    let style =
        ImageStyle::for_image(1, 0, 0, None, 0, (modes, 0.5f32.to_bits() + 1, &[])).unwrap();
    let mut sides = Sides::default();
    sides.imagery.insert(1, (style, String::new()));
    let node = Node::new(1, 1, Kind::Image as u32, 0, 0., 0., 32., 32.);
    let tables = Tables { roots: vec![1], items: vec![Item { node, children: vec![] }], sides };
    let revision = Producer::new(1, 1).unwrap().walked(tables).unwrap().unwrap();
    let mut scene = Snapshot::default();
    scene.apply(&revision).unwrap();
    assert_eq!(scene.row::<ImageStyle>(1).unwrap().0.symbol_rendering, modes);
}
