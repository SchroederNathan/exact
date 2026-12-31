//! The size of an image in a block, a row, a column and a grid.
use super::*;

/// An unset `align-items` is `normal`, under which a grid keeps an image's natural size
/// (CSS Grid 2 §6.2).
#[test]
fn only_a_written_stretch_stretches_an_image_in_a_grid() {
    let image = |align: &[_]| {
        let parent = [&[GRID, (StylePropId::HEIGHT, px(60))], align].concat();
        only_child(&parent, LayoutKind::Image, &[], Some((100., 10.)))
    };
    assert_eq!(image(&[]), in_px(0, 0, 100, 10));
    let stretch = (StylePropId::ALIGN, StyleValue::Align(Align::Stretch));
    assert_eq!(image(&[stretch]), in_px(0, 0, 600, 60));
}

/// A row caps an image's automatic minimum at its maximum width. The maximum does not first
/// go through the ratio to a height and back, which rounds 96 px to 95.94.
#[test]
fn an_image_in_a_row_is_as_wide_as_its_maximum() {
    let style = [
        (StylePropId::MAX_WIDTH, px(96)),
        (StylePropId::FLEX_BASIS, px(0)),
    ];
    let image = only_child(&[FLEX], LayoutKind::Image, &style, Some((100., 10.)));
    assert_eq!(image.width, 96 * 64);
}

const COLUMN: (StylePropId, StyleValue) = (
    StylePropId::FLEX_DIRECTION,
    StyleValue::FlexDirection(FlexDirection::Column),
);

/// The content that floors an image in a column is its natural height, not the height
/// that the image asks for (CSS Flexbox 1 §4.5). The numbers are Chromium's.
#[test]
fn an_image_in_a_short_column_shrinks_to_its_natural_height() {
    let image = |align, limit| {
        let align = (StylePropId::ALIGN, StyleValue::Align(align));
        let parent = [FLEX, COLUMN, align, (StylePropId::HEIGHT, px(10))];
        let style = [
            (StylePropId::HEIGHT, px(70)),
            (StylePropId::MAX_WIDTH, px(limit)),
        ];
        only_child(&parent, LayoutKind::Image, &style, Some((40., 20.)))
    };
    assert_eq!(image(Align::Start, 60), in_px(0, 0, 40, 20));
    assert_eq!(image(Align::Start, 30), in_px(0, 0, 30, 15));
    assert_eq!(image(Align::Stretch, 60), in_px(0, 0, 60, 30));
}

/// A percentage maximum lets an image shrink with the boxes around it, also when they fit
/// their content (CSS Sizing 3 §5.2.2). The numbers are Chromium's.
#[test]
fn an_image_with_a_percentage_maximum_shrinks_with_its_container() {
    let full = (StylePropId::MAX_WIDTH, StyleValue::Percent(10_000));
    let wide = (StylePropId::WIDTH, px(62));
    for container in [&[FLEX][..], &[FLEX, COLUMN], &[GRID]] {
        for image in [&[full][..], &[full, wide]] {
            let mut s = session();
            let image = s
                .turn(|t| {
                    let space = Constraints::new(60 * 64, 400 * 64);
                    let mut parent = None;
                    for style in [&[FLEX][..], container] {
                        let style = site(style);
                        let kind = LayoutKind::Container;
                        parent = Some(t.layout_node("", parent, kind, space, style)?);
                    }
                    let image = t.layout_node("", parent, LayoutKind::Image, NONE, site(image))?;
                    t.set_intrinsic_size(image, Some((100., 40.)))?;
                    Ok(image)
                })
                .unwrap();
            assert_eq!(rect(&s, image), in_px(0, 0, 60, 24), "{container:?}");
        }
    }
}

/// `aspect-ratio: auto <ratio>` yields to a natural ratio, and holds the place of an
/// image that has not loaded (CSS Sizing 4 §5.1).
#[test]
fn an_automatic_ratio_only_replaces_a_missing_natural_one() {
    let pair = [3f32.to_bits(), 2f32.to_bits()];
    let ratio = (StylePropId::ASPECT_RATIO, StyleValue::AutoRatio(pair));
    let start = (StylePropId::ALIGN, StyleValue::Align(Align::Start));
    for parent in [&[][..], &[FLEX, start], &[GRID, start]] {
        let image = |style: &[_], natural| only_child(parent, LayoutKind::Image, style, natural);
        let loaded = Some((40., 10.));
        assert_eq!(image(&[ratio], loaded), in_px(0, 0, 40, 10));
        assert_eq!(image(&[ratio], None), in_px(0, 0, 0, 0));
        let wide = [ratio, (StylePropId::WIDTH, px(60))];
        assert_eq!(image(&wide, loaded), in_px(0, 0, 60, 15));
        assert_eq!(image(&wide, None), in_px(0, 0, 60, 40));
    }
}

/// An `svg` clips on each axis whose `overflow` is not written, so it shrinks below its content
/// until both are. Writing or removing the second one is an edit although `visible` is the
/// initial value. Chromium and Firefox give the same heights.
#[test]
fn an_svg_keeps_its_height_in_a_short_column_once_both_axes_are_visible() {
    let visible = StyleValue::Keyword(0);
    let [x, y] = [StylePropId::OVERFLOW_X, StylePropId::OVERFLOW_Y].map(|p| (p, visible));
    let styles = [(&[][..], 100), (&[x], 100), (&[y], 100), (&[x, y], 150)];
    for (first, before) in styles {
        for (then, after) in styles {
            let mut s = session();
            let svg = s
                .turn(|t| {
                    let space = Constraints::new(400 * 64, 400 * 64);
                    let column = site(&[FLEX, COLUMN, (StylePropId::HEIGHT, px(100))]);
                    let column = t.layout_node("", None, LayoutKind::Container, space, column)?;
                    t.layout_node("", Some(column), LayoutKind::Svg, NONE, site(first))
                })
                .unwrap();
            assert_eq!(rect(&s, svg), in_px(0, 0, 400, before), "{first:?}");
            s.turn(|t| t.set_layout_style(svg, site(then))).unwrap();
            assert_eq!(rect(&s, svg), in_px(0, 0, 400, after), "{first:?} {then:?}");
        }
    }
}
