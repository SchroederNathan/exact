//! Tables that a block aligns, with Chromium's boxes. Firefox does not align the children of a
//! block.
use super::{implicit_column::box_of, *};

/// A flex column with a block, a table in it, and a cell of 30% with 12 pixels of content.
fn page(items: AlignSelf, make: impl Fn(&mut BoxStyle)) -> Node {
    let mut cell = style(Display::Block);
    cell.size[0] = LengthValue::from_basis_points(3000);
    exact_layout_grid::set_part_sizes(BoxPart::TableCell, &CalcTable::default(), &mut cell);
    let mut table = style(Display::Table);
    exact_layout_grid::set_table_tracks(1, [2.; 2], &mut table);
    // As the driver marks a table in a flex container, a grid or a cell.
    table.part = Some(BoxPart::NestedTable);
    make(&mut table);
    let mut inner = style(Display::Block);
    inner.size = [px(12.), px(5.)];
    let table = node(table, vec![node(cell, vec![node(inner, vec![])])]);
    let mut around = style(Display::Block);
    around.grid_container.justify_items = GridAlignment::Standard(items);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    node(column, vec![node(around, vec![table])])
}

type Case = (AlignSelf, fn(&mut BoxStyle), [f32; 2]);

/// The table's left edge and width. A percentage column makes the table wider than its content,
/// also where the table fits it, and a table that stretches fills the block between its margins.
const CASES: [Case; 12] = [
    (AlignSelf::End, |_| (), [276., 44.]),
    (AlignSelf::Center, |_| (), [138., 44.]),
    (
        AlignSelf::Stretch,
        |s| s.grid_item.justify_self = GridAlignment::Standard(AlignSelf::Start),
        [0., 44.],
    ),
    (AlignSelf::Stretch, |_| (), [0., 320.]),
    (
        AlignSelf::Stretch,
        |s| s.max_size[0] = LengthValue::Percent(0.5),
        [0., 160.],
    ),
    (AlignSelf::Stretch, |s| s.max_size[0] = px(5.), [0., 16.]),
    (
        AlignSelf::Stretch,
        |s| s.min_size[0] = LengthValue::Keyword(SizeKeyword::MaxContent),
        [0., 320.],
    ),
    (
        AlignSelf::Stretch,
        |s| {
            s.min_size[0] = LengthValue::Keyword(SizeKeyword::MinContent);
            s.max_size[0] = px(90.);
        },
        [0., 90.],
    ),
    (
        AlignSelf::Stretch,
        |s| s.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent),
        [0., 16.],
    ),
    (
        AlignSelf::Stretch,
        |s| s.size[0] = LengthValue::Keyword(SizeKeyword::FitContent),
        [0., 44.],
    ),
    // An automatic margin takes the room instead (CSS Box Alignment 3 §6.1). Chromium stretches it.
    (
        AlignSelf::Stretch,
        |s| s.margin[3] = LengthValue::Auto,
        [276., 44.],
    ),
    (
        AlignSelf::Stretch,
        |s| (s.margin[1], s.margin[3]) = (px(10.), px(10.)),
        [10., 300.],
    ),
];

#[test]
fn a_block_aligns_a_table_with_percentage_columns() {
    for (items, make, [x, width]) in CASES {
        assert_boxes(
            page(items, make),
            &[
                [0., 0., 320., 9.],
                [0., 0., 320., 9.],
                [x, 0., width, 9.],
                [2., 2., width - 4., 5.],
                [0., 0., 12., 5.],
            ],
        );
    }
}

#[test]
fn a_table_follows_the_alignment_of_its_block() {
    for (from, make, _) in CASES {
        for (to, _, _) in CASES {
            let edited = page(to, |_| ()).2[0].0.clone();
            assert_edit(page(from, make), &[0], edited);
        }
    }
}

const fn keyword(size: SizeKeyword) -> LengthValue {
    LengthValue::Keyword(size)
}

/// Checks a table with a ratio, whose cell is 48px to 96px wide. Its parent is 60px wide, or with a
/// width of its own as wide as the ratio makes the table.
fn assert_ratio_table(parent: &BoxStyle, table: &BoxStyle, ratio: f32, size: [f32; 2]) {
    assert_ratio_table_in(parent, ratio * size[1], table, ratio, size);
}

/// Checks the same table where a parent with a width of its own is `within` wide.
fn assert_ratio_table_in(
    parent: &BoxStyle,
    mut within: f32,
    table: &BoxStyle,
    ratio: f32,
    [width, height]: [f32; 2],
) {
    let mut table = table.clone();
    table.grid.columns = vec![GridTrackSize::Auto];
    table.aspect_ratio = Some(AspectRatio::new(ratio, 1.));
    let mut parent = parent.clone();
    if parent.size[0] == LengthValue::Auto {
        (parent.size[0], within) = (px(60.), 60.);
    }
    parent.align_items = AlignItems::FlexStart;
    let mut row = style(Display::Flex);
    row.flex_wrap = FlexWrap::Wrap;
    let halves = node(row, vec![box_of(48., 10.), box_of(48., 10.)]);
    let table = node(table, vec![node(style(Display::TableCell), vec![halves])]);
    let one_line = width >= 96.;
    let second = if one_line { [48., 0.] } else { [0., 10.] };
    assert_boxes(
        node(style(Display::Block), vec![node(parent, vec![table])]),
        &[
            [0., 0., 320., height],
            [0., 0., within, height],
            [0., 0., width, height],
            [0., 0., width, height],
            [0., 0., width, if one_line { 10. } else { 20. }],
            [0., 0., 48., 10.],
            [second[0], second[1], 48., 10.],
        ],
    );
}

/// The least height of a table widens it through its ratio, up to its greatest width. A keyword
/// as its least width is the width of its cells. A table with a height has the width that its ratio
/// gives instead. The sizes are those of Chromium and Firefox.
#[test]
fn a_tables_greatest_width_holds_against_the_width_from_its_least_height() {
    use SizeKeyword::{FitContent, MaxContent, MinContent};
    for display in [Display::Block, Display::Grid] {
        for (least, most, width) in [
            (MinContent, px(50.), 50.),
            (MinContent, keyword(MinContent), 48.),
            (MaxContent, px(50.), 96.),
            (MaxContent, LengthValue::Auto, 240.),
            (FitContent, px(200.), 200.),
        ] {
            let mut table = style(Display::Table);
            (table.min_size[0], table.max_size[0]) = (keyword(least), most);
            table.min_size[1] = px(120.);
            assert_ratio_table(&style(display), &table, 2., [width, 120.]);
            table.min_size[1] = LengthValue::Auto;
            table.size[1] = px(30.);
            assert_ratio_table(&style(display), &table, 2., [60., 30.]);
        }
    }
}

/// A table as wide as its cells, with a least height, widens its grid by its ratio and is not wider
/// itself. The sizes are those of Chromium. Firefox does it the other way round.
#[test]
fn a_least_height_widens_the_grid_and_not_the_table() {
    let mut grid = style(Display::Grid);
    grid.size[0] = keyword(SizeKeyword::MinContent);
    let mut table = style(Display::Table);
    table.size[0] = keyword(SizeKeyword::MaxContent);
    table.min_size[1] = px(120.);
    assert_ratio_table(&grid, &table, 2., [96., 120.]);
}

/// A keyword as the least width of a table beats a greatest width in pixels, also where a column
/// measures the table's least height. The sizes are those of Chromium and Firefox.
#[test]
fn a_column_measures_a_table_at_its_least_width() {
    use SizeKeyword::{FitContent, MaxContent};
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    for (least, ratio, size) in [
        (MaxContent, 2., [96., 48.]),
        (MaxContent, 0.5, [96., 192.]),
        (FitContent, 0.5, [60., 120.]),
    ] {
        let mut table = style(Display::Table);
        (table.min_size[0], table.max_size[0]) = (keyword(least), px(50.));
        table.size[1] = px(30.);
        assert_ratio_table(&column, &table, ratio, size);
    }
}

/// The greatest height of a table gives it its width in a column, also where its rows are higher.
/// The sizes are those of Chromium and Firefox.
#[test]
fn the_greatest_height_of_a_table_goes_through_its_ratio_in_a_column() {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    for wrap in [FlexWrap::Nowrap, FlexWrap::Wrap] {
        column.flex_wrap = wrap;
        for (most, width) in [(5., 48.), (15., 60.)] {
            let mut table = style(Display::Table);
            table.max_size[1] = px(most);
            assert_ratio_table(&column, &table, 4., [width, 20.]);
        }
        let mut table = style(Display::Table);
        table.min_size[0] = px(50.);
        (table.size[1], table.max_size[1]) = (px(15.), px(5.));
        assert_ratio_table(&column, &table, 4., [50., 20.]);
    }
}

/// A column as narrow as its content is as wide as the cells of its table. The width that the ratio
/// gives the table can be larger than its maximum, or smaller than its cells. The sizes are those of
/// Chromium and Firefox.
#[test]
fn a_column_as_narrow_as_its_content_holds_the_cells_of_a_table() {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.size[0] = keyword(SizeKeyword::MinContent);
    let auto = LengthValue::Auto;
    for (least, most, ratio, height) in [
        (auto, px(20.), 2., 30.),
        (keyword(SizeKeyword::MinContent), auto, 0.5, 96.),
    ] {
        let mut table = style(Display::Table);
        table.size[1] = px(30.);
        (table.min_size[0], table.max_size[0]) = (least, most);
        assert_ratio_table_in(&column, 48., &table, ratio, [48., height]);
    }
}
