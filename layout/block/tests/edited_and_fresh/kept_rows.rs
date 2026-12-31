//! A long scroller that is laid out twice in one turn, once with the rows it has.
use super::*;

fn line(words: i32) -> Node {
    text(style(Display::Block), words)
}

/// The first row, and fifteen of two words.
fn scroller(s: BoxStyle, first: Node) -> Node {
    let row = || block(vec![line(2)]);
    let rows = core::iter::once(first).chain((0..15).map(|_| row()));
    let s = BoxStyle {
        overflow: [Overflow::Auto; 2],
        ..s
    };
    node(s, rows.collect())
}

fn page(inside: Vec<Node>) -> Node {
    let full = BoxStyle {
        size: [LengthValue::Percent(1.), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    node(
        window(320.),
        vec![node(flex(FlexDirection::Row), vec![node(full, inside)])],
    )
}

fn window(width: f32) -> BoxStyle {
    BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..style(Display::Block)
    }
}

/// The scroller keeps its rows in the last of its two layouts. The records of the rows are of the
/// other one. An edit in a row must not take them for records of the last.
#[test]
fn an_edit_in_a_row_after_a_layout_that_kept_the_rows() {
    let list = BoxStyle {
        max_size: [px(150.), LengthValue::Auto],
        ..sized(LengthValue::Auto, LengthValue::Percent(1.))
    };
    let list = scroller(list, block(vec![line(9)]));
    let page = page(vec![list, block(vec![block(vec![line(3)])])]);
    let width = |width| Edit::Style(0, window(width));
    let edits = [
        Edit::Text(38, 9),
        width(280.),
        Edit::Undone(vec![Edit::Text(38, 14)]),
        width(200.),
        Edit::Together(vec![width(280.), Edit::Text(33, 2)]),
    ];
    assert_fresh(page, &edits);
}

/// The scroller keeps its rows in the first of its two layouts, and lays them out in the last.
#[test]
fn a_layout_that_kept_the_rows_before_one_that_lays_them_out() {
    let list = BoxStyle {
        flex_basis: px(0.),
        ..sized(px(100.), LengthValue::Percent(0.5))
    };
    let list = node(flex(FlexDirection::Column), vec![scroller(list, line(9))]);
    let page = page(vec![block(vec![block(vec![block(vec![line(2)])])]), list]);
    let edits = [
        Edit::Add(2, style(Display::Block)),
        Edit::Text(6, 14),
        Edit::Text(11, 5),
        Edit::Undone(vec![Edit::Text(6, 1)]),
        Edit::Style(0, window(200.)),
    ];
    assert_fresh(page, &edits);
}
