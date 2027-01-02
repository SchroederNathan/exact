//! Boxes with less room than their scrollbars take.
use super::*;

const DISPLAYS: [Display; 3] = [Display::Block, Display::Flex, Display::Grid];

/// A box that always shows the scrollbar at its bottom, or the one at its right.
fn scroller(display: Display, bottom: bool, edit: fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = style(display);
    s.overflow = [Overflow::Hidden; 2];
    if bottom {
        s.overflow[0] = Overflow::Scroll;
        s.scrollbar_gutter.bottom = units(12);
    } else {
        s.overflow[1] = Overflow::Scroll;
        s.scrollbar_gutter.right = units(12);
    }
    edit(&mut s);
    s
}

/// The sizes of the box at index 3 and of the one around it, new and after its content was
/// another.
fn assert_sizes(page: impl Fn(f32) -> Node, wanted: [[i32; 2]; 2], name: &str) {
    let content = |width| Edit::Style(4, sized(px(width), px(4.)));
    let edits = [content(5.), content(60.), content(5.)];
    assert_fresh(page(40.), &edits);
    for how in [Lay::Fresh, Lay::FreshInSteps] {
        let boxes = turns(&in_width(320), &page(5.), &[], how).0.remove(0);
        let size = |i: usize| [boxes[i].2.width, boxes[i].2.height];
        assert_eq!([size(3), size(2)], wanted.map(|s| s.map(units)), "{name}");
    }
}

/// A scrollbar takes its room from the content of a box (CSS Overflow 3 §4.1), so a box is no
/// larger for it than its own size and its padding. Sizes from Chromium and Firefox.
#[test]
fn a_scrollbar_makes_no_box_larger_than_its_own_size() {
    type Case = (bool, fn(&mut BoxStyle), [i32; 2]);
    let cases: [Case; 6] = [
        (true, |s| s.size[1] = px(6.), [5, 6]),
        (true, |s| s.max_size[1] = px(6.), [5, 6]),
        (
            true,
            |s| {
                s.box_sizing = BoxSizing::BorderBox;
                (s.size[1], s.padding[2]) = (px(30.), px(24.));
            },
            [5, 30],
        ),
        (false, |s| s.size = [px(6.); 2], [6, 6]),
        (false, |s| s.max_size[0] = px(6.), [6, 4]),
        (
            false,
            |s| {
                s.box_sizing = BoxSizing::BorderBox;
                (s.size, s.padding[1]) = ([px(6.), px(30.)], px(3.));
            },
            [6, 30],
        ),
    ];
    for display in DISPLAYS {
        for around in DISPLAYS {
            for (i, &(bottom, edit, wanted)) in cases.iter().enumerate() {
                let page = |width| {
                    let content = node(sized(px(width), px(4.)), vec![]);
                    let scroller = node(scroller(display, bottom, edit), vec![content]);
                    let mut around = style(around);
                    around.align_self = AlignSelf::FlexStart;
                    let row = node(style(Display::Flex), vec![node(around, vec![scroller])]);
                    node(style(Display::Block), vec![row])
                };
                let name = format!("{display:?} in {around:?}, case {i}");
                assert_sizes(page, [wanted; 2], &name);
            }
        }
    }
}

/// A box that fills a grid area or its containing block of 8 by 8px is as large as that, or as its
/// padding. An intrinsic minimum holds the scrollbar beside the content, which is 5px wide. Sizes
/// from Chromium and Firefox.
#[test]
fn a_scrollbar_makes_no_box_larger_than_what_it_fills() {
    type Case = (bool, fn(&mut BoxStyle), [i32; 2]);
    let cases: [Case; 5] = [
        (true, |_| {}, [8, 8]),
        (true, |s| s.padding[2] = px(24.), [8, 24]),
        (false, |_| {}, [8, 8]),
        (false, |s| s.max_size[0] = px(6.), [6, 8]),
        (
            false,
            |s| {
                s.size[0] = px(6.);
                s.min_size[0] = LengthValue::Keyword(SizeKeyword::MinContent);
            },
            [17, 8],
        ),
    ];
    for display in DISPLAYS {
        for positioned in [false, true] {
            for (i, &(bottom, edit, wanted)) in cases.iter().enumerate() {
                let page = |width| {
                    let mut around = sized(px(8.), px(8.));
                    let mut s = scroller(display, bottom, edit);
                    if positioned {
                        around.position = Position::Relative;
                        (s.position, s.inset) = (Position::Absolute, [px(0.); 4]);
                    } else {
                        around.display = Display::Grid;
                        around.grid.columns = vec![GridTrackSize::Length(px(8.))].into();
                        around.grid.rows = vec![GridTrackSize::Length(px(8.))].into();
                    }
                    let scroller = node(s, vec![node(sized(px(width), px(4.)), vec![])]);
                    let line = node(style(Display::Block), vec![node(around, vec![scroller])]);
                    node(style(Display::Block), vec![line])
                };
                let name = format!("{display:?}, positioned {positioned}, case {i}");
                assert_sizes(page, [wanted, [8; 2]], &name);
            }
        }
    }
}

/// `stretch` counts no scrollbar: a box in a flex container lower than the scrollbar is as high as
/// the container. Sizes from Chromium and Firefox.
#[test]
fn a_scrollbar_makes_no_box_larger_than_a_stretch_fit() {
    type Case = fn(&mut BoxStyle, LengthValue);
    let cases: [Case; 2] = [|s, v| s.size[1] = v, |s, v| s.min_size[1] = v];
    for display in DISPLAYS {
        for (i, edit) in cases.iter().enumerate() {
            let page = |width| {
                let mut s = scroller(display, true, |_| {});
                edit(&mut s, LengthValue::Keyword(SizeKeyword::Stretch));
                let around = BoxStyle {
                    size: [px(50.), px(6.)],
                    ..style(Display::Flex)
                };
                let content = node(sized(px(width), px(4.)), vec![]);
                let line = node(around, vec![node(s, vec![content])]);
                let inner = node(style(Display::Block), vec![line]);
                node(style(Display::Block), vec![inner])
            };
            assert_sizes(page, [[5, 6], [50, 6]], &format!("{display:?}, case {i}"));
        }
    }
}

/// A text has the same size as another box. Its ratio counts the scrollbar as content (CSS Sizing
/// 4 §5.1). Sizes from Chromium and Firefox.
#[test]
fn a_scrollbar_makes_no_text_larger_than_its_own_size() {
    type Case = (bool, fn(&mut BoxStyle), [i32; 2]);
    fn square(s: &mut BoxStyle) {
        s.aspect_ratio = Some(AspectRatio::new(1., 1.));
    }
    let cases: [Case; 13] = [
        (true, |s| s.size[1] = px(6.), [80, 6]),
        (true, |s| s.max_size[1] = px(6.), [80, 6]),
        (true, |s| s.size[1] = px(30.), [80, 30]),
        (true, |_| {}, [80, 28]),
        (false, |s| s.size[0] = px(6.), [6, 32]),
        (false, |s| s.max_size[0] = px(6.), [6, 32]),
        (
            true,
            |s| {
                s.aspect_ratio = Some(AspectRatio::new(0., 1.));
                s.size[1] = px(6.);
            },
            [80, 6],
        ),
        (true, square, [80, 80]),
        (false, square, [92, 92]),
        (
            true,
            |s| {
                square(s);
                s.max_size[1] = px(6.);
            },
            [6, 6],
        ),
        (
            false,
            |s| {
                square(s);
                s.size[1] = px(6.);
            },
            [6, 6],
        ),
        (
            false,
            |s| {
                square(s);
                s.max_size[0] = px(6.);
            },
            [6, 6],
        ),
        (
            true,
            |s| {
                square(s);
                s.box_sizing = BoxSizing::BorderBox;
                (s.size[0], s.padding[2]) = (px(6.), px(24.));
            },
            [6, 24],
        ),
    ];
    for around in [Display::Block, Display::Grid] {
        for (i, &(bottom, edit, wanted)) in cases.iter().enumerate() {
            let mut around = style(around);
            around.align_self = AlignSelf::FlexStart;
            let text = text(scroller(Display::Block, bottom, edit), 5);
            let row = node(style(Display::Flex), vec![node(around, vec![text])]);
            let page = node(style(Display::Block), vec![row]);
            let edits = [Edit::Text(3, 2), Edit::Text(3, 7), Edit::Text(3, 2)];
            assert_fresh(page.clone(), &edits);
            for how in [Lay::Fresh, Lay::FreshInSteps] {
                let boxes = turns(&in_width(320), &page, &edits, how).0.remove(0);
                let size = |i: usize| [boxes[i].2.width, boxes[i].2.height];
                assert_eq!([size(3), size(2)], [wanted.map(units); 2], "case {i}");
            }
        }
    }
}

/// A ratio can give a text less height than its scrollbar takes. Sizes from Chromium and Firefox.
#[test]
fn a_ratio_gives_a_text_less_height_than_its_scrollbar() {
    let wide = |s: &mut BoxStyle| s.aspect_ratio = Some(AspectRatio::new(2., 1.));
    for padding in [LengthValue::Percent(0.05), px(16.)] {
        let mut grid = sized(LengthValue::Auto, px(60.));
        grid.display = Display::Grid;
        grid.grid.columns = vec![GridTrackSize::Fr(1.), GridTrackSize::Length(px(60.))].into();
        let mut first = scroller(Display::Block, true, |_| {});
        first.padding[0] = padding;
        let mut words = scroller(Display::Block, true, |s| {
            s.max_size = [px(60.), LengthValue::Percent(0.5)];
        });
        wide(&mut words);
        let mut last = sized(LengthValue::Auto, px(30.));
        last.margin[0] = px(5.);
        let items = vec![
            node(first, vec![]),
            node(style(Display::Block), vec![]),
            text(words, 1),
            node(last, vec![]),
        ];
        let page = node(style(Display::Block), vec![node(grid, items)]);
        let edits = [Edit::Text(4, 3), Edit::Text(4, 1)];
        assert_fresh(page.clone(), &edits);
        let boxes = turns(&in_width(320), &page, &[], Lay::Fresh).0.remove(0);
        assert_eq!(boxes[3].2.height, units(25), "the first row");
    }
    for (bottom, width, height) in [(true, 6, 3), (true, 40, 20), (false, 6, 3)] {
        let mut words = scroller(Display::Block, bottom, |s| {
            s.writing.mode = WritingMode::VerticalRl;
        });
        words.size[1] = px(width as f32);
        wide(&mut words);
        let page = node(style(Display::Block), vec![text(words, 1)]);
        let boxes = turns(&in_width(320), &page, &[], Lay::Fresh).0.remove(0);
        let size = [boxes[1].2.width, boxes[1].2.height];
        assert_eq!(size, [width, height].map(units), "a vertical text");
    }
}
