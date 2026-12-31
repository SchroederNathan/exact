use super::*;

const PLACE: Place = Place {
    corner: [10., 0.],
    scale: 2.,
    group: 1,
    colour: [9; 4],
};

/// Twelve letters without ink, 5 points wide and on a baseline at 20.
fn run(decorations: u8) -> ExglRun {
    let glyph = |at: u32| ExglGlyph {
        x: at as f32 * 5.,
        y: 20.,
        advance: 5.,
        source_start: at,
        source_end: at + 1,
        ..ExglGlyph::default()
    };
    ExglRun {
        size_bits: 16_f32.to_bits(),
        decorations,
        glyphs: (0..12).map(glyph).collect(),
        ..ExglRun::default()
    }
}

#[test]
fn some_words_have_lines_in_colours_and_a_place_of_their_own() {
    let inks = [
        LineInk {
            end: 4,
            ..LineInk::default()
        },
        LineInk {
            end: 8,
            under: Some([0x0102_0304, 0x0506_0708]),
            offset: Some(6.),
            ..LineInk::default()
        },
        LineInk {
            end: u32::MAX,
            through: Some([0x1112_1314, 0x1516_1718]),
            ..LineInk::default()
        },
    ];
    let seen = |quads: &[Quad]| -> Vec<_> {
        let seen = |quad: &Quad| (quad.outer.edges[0], quad.outer.edges[2], quad.colour);
        quads.iter().map(seen).collect()
    };
    let both = run(UNDERLINE | LINE_THROUGH);
    let plain = [9; 4];
    for (scheme, under, through) in [
        (Scheme::Light, [1, 2, 3, 4], [0x11, 0x12, 0x13, 0x14]),
        (Scheme::Dark, [5, 6, 7, 8], [0x15, 0x16, 0x17, 0x18]),
    ] {
        let rules = rules(&both, &[], PLACE, (&inks, scheme));
        let expected = [(60., 100., under), (20., 60., plain), (100., 140., plain)];
        assert_eq!(seen(&rules.under), expected);
        assert_eq!(rules.under[0].outer.edges[1], 40. + 12.);
        let expected = [(20., 60., plain), (60., 100., plain), (100., 140., through)];
        assert_eq!(seen(&rules.over), expected);
        assert_eq!(rules.own, [1, 1]);
    }
    let whole = rules(&both, &[], PLACE, (&[], Scheme::Light));
    assert_eq!(seen(&whole.under), [(20., 140., plain)]);
    assert_eq!(seen(&whole.over), [(20., 140., plain)]);
    assert_eq!(whole.own, [0, 0]);
    assert!(
        rules(&run(0), &[], PLACE, (&inks, Scheme::Light))
            .under
            .is_empty()
    );
}
