//! A box that gets another display, or comes into the flow or leaves it, has the content width of
//! what it is now.
use super::*;

/// A row with a panel that holds an empty box and a text. As a block or a grid the panel is as wide
/// as the wider of them, and as a row as wide as both.
fn scene(panel: BoxStyle) -> Node {
    let start = BoxStyle {
        align_items: AlignItems::FlexStart,
        ..column()
    };
    let words = node(style(Display::Block), vec![text(style(Display::Block), 6)]);
    let inside = vec![node(sized(px(10.), LengthValue::Auto), vec![]), words];
    let row = node(style(Display::Flex), vec![node(panel, inside)]);
    node(start, vec![row])
}

/// The width that the panel had as an absolute block does not count for a row in the flow, though
/// both ask for it in the same words.
#[test]
fn a_box_with_another_display_and_position_has_the_width_of_its_new_content() {
    use Display::{Block, Contents, Flex, Grid, None};
    let kinds = [Block, Flex, Grid, Contents, None];
    let panels: Vec<_> = (kinds.iter())
        .flat_map(|&display| {
            [Position::Static, Position::Absolute].map(|position| BoxStyle {
                position,
                size: [LengthValue::Auto, px(30.)],
                ..style(display)
            })
        })
        .collect();
    for before in &panels {
        for after in &panels {
            let there_and_back = [after, before].map(|s| Edit::Style(2, s.clone()));
            assert_fresh(scene(before.clone()), &there_and_back);
        }
    }
}

/// A text with a ratio fills a table cell, as it does any other block container. It fits its content
/// in a flex box or a grid, and follows what its container becomes or where it is moved. A
/// `display: contents` box is no container: the text in one stands in the box around it.
#[test]
fn a_text_with_a_ratio_has_the_width_for_the_display_of_its_container() {
    use Display::{Block, Contents, Flex, FlowRoot, Grid, Table, TableCell};
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..style(Block)
    };
    let kinds = [Block, FlowRoot, TableCell, Contents, Table, Flex, Grid];
    for before in kinds {
        for after in kinds {
            let inside = vec![
                node(style(before), vec![text(ratio.clone(), 1)]),
                node(style(after), vec![]),
            ];
            let page = node(style(Block), vec![node(style(Block), inside)]);
            let size = |page: &Node, at: usize| {
                let (_, keys, boxes, _) = job_after(&in_width(320), page, &[], Lay::Fresh);
                let of = boxes[0].iter().find(|of| of.0 == keys[at]).unwrap().2;
                [of.width, of.height]
            };
            let filled = [units(320), units(160)];
            if matches!(before, Block | FlowRoot | TableCell | Contents) {
                assert_eq!(size(&page, 3), filled);
            }
            let there_and_back = [after, before].map(|d| Edit::Style(2, style(d)));
            assert_fresh(page.clone(), &there_and_back);
            assert_fresh(page, &[Edit::Move(3, 4, 0), Edit::Move(3, 2, 0)]);
            let inside = vec![text(ratio.clone(), 1), text(style(Block), 1)];
            let contents = node(style(Contents), inside);
            let page = node(style(Block), vec![node(style(before), vec![contents])]);
            if matches!(before, Block | FlowRoot | TableCell | Contents) {
                assert_eq!(size(&page, 3), filled);
                assert_eq!(size(&page, 4)[0], units(320), "without a ratio");
            }
            let there_and_back = [after, before].map(|d| Edit::Style(1, style(d)));
            assert_fresh(page, &there_and_back);
        }
    }
}
