//! Boxes asked for their content widths by a box around them, where the answer leaves no record
//! of what is inside.
use super::*;

/// The root asks itself for its widths, and no record holds that question.
#[test]
fn an_edit_shows_in_the_width_that_the_root_asked_itself() {
    let tree = block(vec![block(vec![text(style(Display::Block), 1)])]);
    let edits = [5, 2].map(|words| Edit::Text(2, words));
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// After the first edit the wide block finds the widths of the block in it in the cache.
#[test]
fn an_edit_shows_in_widths_that_were_found_again() {
    let mut fitted = style(Display::Block);
    fitted.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    let words = block(vec![text(style(Display::Block), 1)]);
    let tree = block(vec![node(fitted, vec![hidden(vec![]), words])]);
    let mut other = style(Display::None);
    other.flex_basis = px(30.);
    let edits = [Edit::Style(2, other), Edit::Text(4, 5), Edit::Text(4, 2)];
    assert_fresh(tree, &edits);
}

/// Whether the column may be narrower depends on all that is in it. The first edit in a row
/// takes no frame for each of its buttons.
#[test]
fn the_first_edit_in_a_row_costs_little_for_its_buttons() {
    let words = |n| text(style(Display::Block), n);
    let button = || row(vec![words(1)]);
    let work = |buttons: usize| {
        let mut growing = style(Display::Block);
        (growing.flex_grow, growing.flex_basis) = (1., px(0.));
        let rows = (0..3).map(|_| {
            let buttons = row((0..buttons).map(|_| button()).collect());
            row(vec![node(growing.clone(), vec![words(6), buttons])])
        });
        let inside = 4 + 2 * buttons;
        let edits = [0, 1, 2].map(|row| Edit::Text(3 + row * inside, 9));
        let [work, _] = assert_fresh(block(rows.collect()), &edits);
        work
    };
    for work in [work(4), work(12)] {
        assert!(work[1..].iter().all(|edit| edit * 3 < work[0]), "{work:?}");
    }
}

/// An automatic column reads the width given to its item, not what the item answers for its
/// content. An edit in the item stops there, however many rows the grid has.
#[test]
fn an_edit_stays_in_a_grid_item_of_a_given_width() {
    let words = |n| text(style(Display::Block), n);
    let work = |rows: usize| {
        let mut buttons = grid(Display::Grid, 1);
        buttons.grid.columns = [GridTrackSize::Auto].into();
        let given = node(sized(px(99.), px(20.)), vec![words(1)]);
        let mut inside = vec![given];
        inside.extend((0..rows).map(|_| words(2)));
        let tree = block(vec![node(buttons, inside)]);
        assert_fresh(tree, &[2, 1, 2].map(|n| Edit::Text(3, n)))[0][2..].to_vec()
    };
    assert_eq!(work(2), work(20));
}

/// A row fitted to its content asks itself for its widths, and its record does not hold that. An
/// edit inside that leaves the height shows in its width.
#[test]
fn an_edit_shows_in_the_width_that_a_box_asked_itself() {
    let mut fitted = flex(FlexDirection::Row);
    fitted.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    let words = block(vec![text(style(Display::Block), 3)]);
    let tree = block(vec![block(vec![node(fitted, vec![words])])]);
    assert_fresh(tree, &[2, 4, 1, 3, 2].map(|n| Edit::Text(4, n)));
}

/// A word wider than the grid makes the column as wide as itself. Its minimum then counts, though
/// the column has room for the whole line.
#[test]
fn an_edit_shows_in_the_column_that_a_long_word_widened() {
    let page = |width| sized(px(width), LengthValue::Auto);
    let mut columns = grid(Display::Grid, 1);
    columns.grid.columns = [GridTrackSize::Auto].into();
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    let words = |n| block(vec![text(style(Display::Block), n)]);
    let tree = node(
        page(320.),
        vec![node(columns, vec![words(1), words(unbroken)])],
    );
    let edits = [
        Edit::Text(5, broken),
        Edit::Text(5, unbroken),
        Edit::Style(0, page(100.)),
    ];
    let again = [broken, unbroken, broken].map(|n| Edit::Text(5, n));
    assert_fresh(tree, &edits.into_iter().chain(again).collect::<Vec<_>>());
}

/// The nearest box around the words is still in its limits. The row around that shares another
/// row by its content width.
#[test]
fn an_edit_shows_in_the_width_of_a_box_around_one_that_is_in_its_limits() {
    let mut growing = style(Display::Block);
    (growing.flex_grow, growing.flex_basis) = (1., px(0.));
    let mut wide = flex(FlexDirection::Row);
    wide.flex_grow = 1.;
    let words = |n| vec![text(style(Display::Block), n)];
    let left = node(wide.clone(), vec![node(growing.clone(), words(4))]);
    let right = node(wide, vec![node(growing, words(1))]);
    let tree = block(vec![row(vec![left, right])]);
    assert_fresh(tree, &[3, 4, 3, 2, 1].map(|n| Edit::Text(4, n)));
}

/// A box wider than the column around it has the width of its widest word. An edit of a line
/// beside that word leaves the width, and lays out neither the box nor the column again.
#[test]
fn an_edit_stays_in_a_box_as_wide_as_its_longest_word() {
    let mut fitted = flex(FlexDirection::Column);
    fitted.margin = [px(0.), LengthValue::Auto, px(0.), LengthValue::Auto];
    let words = |n| block(vec![text(style(Display::Block), n)]);
    let [few, many] = [2, 40].map(|count| {
        let mut lines = vec![node(sized(px(400.), px(10.)), vec![]), words(4)];
        lines.extend((0..count).map(|_| words(2)));
        let tree = block(vec![node(
            flex(FlexDirection::Column),
            vec![node(fitted.clone(), lines)],
        )]);
        assert_fresh(tree, &[3, 5, 2, 4].map(|n| Edit::Text(5, n)))[0].clone()
    });
    assert_eq!(few[1..], many[1..]);
}

/// A turn rolled back drops what was known of its text, and with it that a box around the text
/// has read its minimum. The last text is as wide on one line and has a lower minimum.
#[test]
fn an_edit_shows_in_a_minimum_that_was_read_before_a_rollback() {
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    let mut empty = style(Display::Block);
    empty.flex_basis = px(0.);
    let mut held = flex(FlexDirection::Row);
    held.max_size[0] = LengthValue::Percent(1.);
    held.margin[1] = px(-3.);
    let inside = row(vec![text(style(Display::Block), 6), node(empty, vec![])]);
    let page = BoxStyle {
        size: [px(200.), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let edits = [
        Edit::Text(4, unbroken),
        Edit::Undone(vec![Edit::Text(4, 12)]),
        Edit::Style(0, page),
        Edit::Text(4, broken),
    ];
    let tree = row(vec![row(vec![node(held, vec![inside])])]);
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// The box around the text is as wide as the text beside it, so the many blocks beside that box
/// are not read again. The general solver lays out the row, which asks its item for its widths.
#[test]
fn an_edit_in_a_box_that_keeps_its_widths_does_not_read_the_blocks_beside_it() {
    let words = |n| text(style(Display::Block), n);
    let work = |blocks: usize| {
        let mut list = vec![block(vec![words(1), words(6)])];
        list.extend((0..blocks).map(|_| words(9)));
        let mut general = style(Display::Block);
        general.min_size[1] = LengthValue::Keyword(SizeKeyword::MinContent);
        let page = block(vec![row(vec![block(vec![block(list)]), text(general, 1)])]);
        SPENT.take();
        assert_fresh(page, &[2, 3, 1, 2, 3].map(|n| Edit::Text(5, n)));
        // The last two of the runs, in whole turns and in steps.
        let runs: Vec<_> = SPENT
            .take()
            .rchunks(6)
            .map(|run| run[1..].to_vec())
            .collect();
        runs[..2].to_vec()
    };
    assert_eq!(work(4), work(40));
}

/// The column that wraps is asked for its widths at the height it gets, which it cannot tell
/// alone. The box around the text is as wide as before, whatever that answer is.
#[test]
fn an_edit_below_a_column_that_wraps_ends_at_a_box_that_keeps_its_widths() {
    let words = |n| text(style(Display::Block), n);
    let wide = block(vec![words(1), words(6)]);
    let mut wraps = style(Display::Flex);
    wraps.flex_direction = FlexDirection::Column;
    wraps.flex_wrap = FlexWrap::Wrap;
    let mut page = wraps.clone();
    page.flex_wrap = FlexWrap::Nowrap;
    page.align_items = AlignItems::FlexStart;
    page.size[1] = px(400.);
    let inside = block(vec![block(vec![wide])]);
    let tree = node(page, vec![node(wraps, vec![inside])]);
    assert_fresh(tree, &[2, 3, 1].map(|n| Edit::Text(5, n)));
}

/// The row asks the item that may shrink to nothing only how wide it would be, while the records
/// hold the least width of a box around the edited text too. Only that changes.
#[test]
fn an_edit_of_a_least_width_shows_where_a_row_asked_only_for_the_widest() {
    let words = |n| text(style(Display::Block), n);
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    let mut shrinks = style(Display::Flex);
    shrinks.min_size[0] = px(0.);
    let beside = block(vec![words(6), row(vec![])]);
    let list = block(vec![block(vec![words(unbroken), beside])]);
    let item = node(shrinks, vec![block(vec![hidden(vec![list])])]);
    let tree = row(vec![block(vec![row(vec![hidden(vec![]), item])])]);
    let shown = |at| Edit::Style(at, style(Display::Block));
    let mut narrow = tree.0.clone();
    narrow.size[0] = px(50.);
    let edits = [
        shown(6),
        shown(3),
        Edit::Text(9, broken),
        Edit::Style(0, narrow),
    ];
    assert_fresh(tree, &edits);
}

/// The row gives its item less than the width set for it, and records what the content allows.
/// The set width is over that, and tells nothing of an edit that leaves the content as wide.
#[test]
fn an_edit_ends_below_an_item_that_is_narrower_than_its_set_width() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| {
        let mut page = style(Display::Flex);
        page.size[0] = px(width);
        page
    };
    let mut item = style(Display::Block);
    item.size[0] = px(120.);
    item.flex_basis = px(4.);
    item.flex_grow = 1.;
    let keeps = block(vec![words(1), block(vec![words(6)])]);
    let tree = node(
        page(400.),
        vec![node(item, vec![block(vec![keeps])]), words(5)],
    );
    let edits = [160., 200., 240.].map(|width| Edit::Style(0, page(width)));
    for resize in edits {
        assert_fresh(tree.clone(), &[resize, Edit::Text(4, 2), Edit::Text(4, 3)]);
    }
}

/// The turn that narrows the page asks the box around the text only how wide it would be. The next
/// one needs its least width, 60px, as the column is asked again for the text beside it.
#[test]
fn a_least_width_that_was_not_asked_for_is_not_kept() {
    let words = |display, n| text(style(display), n);
    let mut narrow = style(Display::Flex);
    narrow.max_size[0] = px(30.);
    for around in [Display::Block, Display::Grid] {
        for beside in [Display::None, Display::Block] {
            let mut list = flex(FlexDirection::Column);
            (list.size[0], list.align_items) = (px(150.), AlignItems::FlexStart);
            let mut long = style(around);
            long.grid.columns = vec![GridTrackSize::Auto];
            let long = node(
                long,
                vec![words(Display::Block, wrapping_columns::UNEVEN[1])],
            );
            let page = block(vec![node(list, vec![long, words(beside, 1)])]);
            assert_fresh(page, &[Edit::Style(0, narrow.clone()), Edit::Text(4, 2)]);
        }
    }
}

/// The edit makes the row around its text wider. That row is in a grid's column of a given width,
/// so the grid and what is around it are as wide as before. The climb ends below the grid, however
/// many rows that has. In the other column, every box around the row follows it.
#[test]
fn an_edit_stops_below_a_box_that_does_not_follow_a_wider_one_inside() {
    let words = |n| text(style(Display::Block), n);
    let mut columns = style(Display::Grid);
    columns.grid.columns = vec![GridTrackSize::Length(px(200.)), GridTrackSize::MinContent];
    let mut fitted = flex(FlexDirection::Column);
    fitted.align_items = AlignItems::FlexStart;
    let mut centred = style(Display::Block);
    centred.margin = [px(0.), LengthValue::Auto, px(0.), LengthValue::Auto];
    let page = |rows: usize, column: usize| {
        let mut items: Vec<_> = (0..2 * rows).map(|_| words(2)).collect();
        items[column] = node(fitted.clone(), vec![row(vec![words(1)]), words(2)]);
        let grid = node(columns.clone(), items);
        node(
            flex(FlexDirection::Column),
            vec![node(centred.clone(), vec![grid])],
        )
    };
    let work = |rows| assert_fresh(page(rows, 0), &[2, 3, 1, 4].map(|n| Edit::Text(5, n)));
    let [few, many] = [2, 20].map(|rows| work(rows)[0][1..].to_vec());
    assert_eq!(few, many);

    let [long, short, middle] = wrapping_columns::ONE_WORD;
    let edits = [long, short, middle, 3, long].map(|n| Edit::Text(6, n));
    assert_fresh(page(2, 1), &edits);
}

/// A box with a limit that is a keyword is as wide as its own width says and its content allows.
/// The boxes around it read both again after an edit of the content.
#[test]
fn an_edit_shows_beside_a_width_that_a_keyword_limits() {
    let word = |keyword| LengthValue::Keyword(keyword);
    let limited = |width, min, max| {
        let mut s = flex(FlexDirection::Row);
        (s.size[0], s.min_size[0], s.max_size[0]) = (px(width), min, max);
        s
    };
    let boxes = [
        limited(150., word(SizeKeyword::MaxContent), LengthValue::Auto),
        limited(30., word(SizeKeyword::MinContent), LengthValue::Auto),
        limited(60., LengthValue::Auto, word(SizeKeyword::MaxContent)),
        limited(60., LengthValue::Auto, word(SizeKeyword::MinContent)),
    ];
    let mut fitted = style(Display::Block);
    fitted.size[0] = word(SizeKeyword::FitContent);
    let mut grid = grid(Display::Grid, 1);
    grid.grid.columns = [GridTrackSize::Auto].into();
    grid.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Start);
    for outer in [fitted, grid] {
        for limited in &boxes {
            let words = block(vec![text(style(Display::Block), 2)]);
            let inner = block(vec![node(limited.clone(), vec![words])]);
            let tree = block(vec![node(outer.clone(), vec![inner])]);
            assert_fresh(tree, &[1, 8, 3, 10, 2].map(|n| Edit::Text(5, n)));
        }
    }
}

/// A grid asks its items for the widths of their content alone, without their limits. A
/// `max-content` minimum then does not stand for the narrowest width.
#[test]
fn a_grid_reads_the_narrowest_content_of_an_item_with_a_keyword_limit() {
    let word = |keyword| LengthValue::Keyword(keyword);
    let keywords = [SizeKeyword::MaxContent, SizeKeyword::MinContent];
    for (min, max) in [
        (word(keywords[0]), LengthValue::Auto),
        (word(keywords[1]), LengthValue::Auto),
        (LengthValue::Auto, word(keywords[0])),
        (LengthValue::Auto, word(keywords[1])),
    ] {
        for display in [style(Display::Block), flex(FlexDirection::Row)] {
            let mut grid = grid(Display::Grid, 1);
            grid.grid.columns = [GridTrackSize::Length(px(200.))].into();
            let mut limited = display;
            (limited.min_size[0], limited.max_size[0]) = (min, max);
            let item = node(limited, vec![text(style(Display::Block), -2)]);
            let tree = block(vec![block(vec![node(grid, vec![item])])]);
            assert_kept(&tree, &[-5, -1, -9].map(|n| Edit::Text(4, n)));
        }
    }
}

/// 0 window > 1 box, a text as wide as its one line, which its host was asked for alone. Each edit makes
/// the width of the box depend on another width of the text, or on none, and back.
#[test]
fn an_edit_after_another_width_of_a_box_as_wide_as_its_one_line() {
    use SizeKeyword::{FitContent, MaxContent, MinContent};
    let widest = LengthValue::Keyword(MaxContent);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    for page in [
        style(Display::Block),
        style(Display::Flex),
        column,
        grid(Display::Grid, 1),
    ] {
        let window = |width| BoxStyle {
            size: [px(width), px(200.)],
            position: Position::Relative,
            ..page.clone()
        };
        for position in [Position::Absolute, Position::Static] {
            let mut fitted = sized(widest, LengthValue::Auto);
            (fitted.position, fitted.inset[1]) = (position, px(10.));
            let changes: [fn(&mut BoxStyle); 9] = [
                |s| s.size[0] = LengthValue::Auto,
                |s| s.size[0] = LengthValue::Keyword(MinContent),
                |s| s.size[0] = LengthValue::Keyword(FitContent),
                |s| s.size[0] = px(90.),
                |s| s.max_size[0] = LengthValue::Percent(0.5),
                |s| s.max_size[0] = LengthValue::Keyword(MinContent),
                |s| s.min_size[0] = px(130.),
                |s| s.inset[3] = px(5.),
                |s| s.display = Display::None,
            ];
            let mut edits = vec![];
            for change in changes {
                let mut other = fitted.clone();
                change(&mut other);
                for width in [100., 300.] {
                    edits.extend([Edit::Style(1, other.clone()), Edit::Text(1, -2)]);
                    edits.push(Edit::Style(0, window(width)));
                    edits.extend([-5, -1].map(|n| Edit::Text(1, n)));
                    edits.extend([Edit::Style(1, fitted.clone()), Edit::Text(1, -4)]);
                }
            }
            assert_fresh(node(window(100.), vec![text(fitted, -3)]), &edits);
        }
    }
}

/// 0 grid > 1 to 4 texts, in a column as wide as its texts on one line and another. The first column was
/// asked for those widths alone. Each edit makes it read the longest words, or gives it other texts.
#[test]
fn an_edit_after_another_size_of_a_column_as_wide_as_its_texts() {
    use GridTrackSize::{Auto, Fr, MaxContent, MinContent};
    let both = |min, max| GridTrackSize::MinMax(Box::new((min, max)));
    let page = |first, width| {
        let mut s = grid(Display::Grid, 2);
        (s.grid.columns, s.size[0]) = ([first, Auto].into(), px(width));
        s
    };
    let of = |change: fn(&mut BoxStyle)| {
        let mut s = style(Display::Block);
        change(&mut s);
        s
    };
    let items = [
        of(|s| s.grid_item.placement[0] = [GridLine::Auto, GridLine::Span(2)]),
        of(|s| s.grid_item.placement[0] = [GridLine::Line(2), GridLine::Auto]),
        of(|s| s.size[0] = LengthValue::Keyword(SizeKeyword::MinContent)),
        of(|s| s.min_size[0] = LengthValue::Keyword(SizeKeyword::MinContent)),
        of(|s| s.position = Position::Absolute),
        of(|s| s.display = Display::None),
    ];
    let columns = [
        MinContent,
        Auto,
        both(MinContent, MaxContent),
        both(MaxContent, Fr(1.)),
        both(GridTrackSize::Length(px(20.)), MaxContent),
    ];
    for width in [90., 400.] {
        let words = |n| text(style(Display::Block), n);
        let mut edits = vec![];
        for item in items.clone() {
            edits.extend([Edit::Style(1, item), Edit::Text(1, -5), Edit::Text(3, -1)]);
            edits.extend([Edit::Style(1, style(Display::Block)), Edit::Text(1, -2)]);
        }
        for column in columns.clone() {
            edits.extend([Edit::Style(0, page(column, width)), Edit::Text(1, -4)]);
            edits.push(Edit::Style(0, page(MaxContent, 250.)));
            edits.extend([Edit::Text(3, -6), Edit::Text(3, -2)]);
        }
        let texts = [-3, -1, -2, -4].map(words);
        assert_fresh(node(page(MaxContent, width), texts.into()), &edits);
    }
}

/// The first word is as wide as the lines after it, so their longest words are not known. They
/// decide the width once that word is shorter, hidden or gone.
#[test]
fn an_edit_of_the_widest_word_shows_the_words_beside_it() {
    let [_, short, long] = wrapping_columns::ONE_WORD;
    let [_, lines] = wrapping_columns::UNBROKEN;
    let [_, wider] = wrapping_columns::UNEVEN;
    let words = |n| text(style(Display::Block), n);
    let edits = [
        Edit::Text(3, short),
        Edit::Text(3, long),
        Edit::Text(5, lines),
        Edit::Style(3, style(Display::None)),
        Edit::Style(3, style(Display::Block)),
        Edit::Text(4, wider),
        Edit::Text(4, lines),
        Edit::Remove(3),
    ];
    for column in [column(), style(Display::Block)] {
        let texts = [long, lines, wider].map(words);
        let narrow = sized(px(20.), LengthValue::Auto);
        let root = node(narrow, vec![row(vec![node(column, texts.into())])]);
        assert_fresh(root, &edits);
    }
}

/// Blocks as wide as their content follow the widest of the rows in them. A row stays as wide as the
/// block while another is wider, so its own size does not tell what its content asks for.
#[test]
fn a_block_as_wide_as_its_content_follows_each_width_in_it() {
    let (auto, tenth) = (LengthValue::Auto, LengthValue::Percent(0.1));
    let inner = |width| sized(px(width), px(10.));
    for (position, left) in [
        (Position::Static, auto),
        (Position::Relative, auto),
        (Position::Relative, tenth),
        (Position::Sticky, tenth),
    ] {
        for around in [flex(FlexDirection::Row), column()] {
            let mut around = around;
            around.align_items = AlignItems::Start;
            let mut fitted = style(Display::Block);
            (fitted.position, fitted.inset[3]) = (position, left);
            let inside = [100., 60.].map(|width| row(vec![node(inner(width), vec![])]));
            let fitted = node(fitted, inside.into());
            let tree = node(around, vec![fitted, node(inner(20.), vec![])]);
            let [wide, narrow] = [3, 5];
            let edits = [
                Edit::Style(narrow, inner(80.)),
                Edit::Style(narrow, inner(140.)),
                Edit::Style(wide, inner(120.)),
                Edit::Style(narrow, inner(30.)),
                Edit::Style(wide, inner(10.)),
                Edit::Together([wide, narrow].map(|at| Edit::Style(at, inner(70.))).into()),
            ];
            assert_kept(&tree, &edits[..5]);
            assert_fresh(tree, &edits);
        }
    }
}

/// A page with a column that is fitted between its margins, with `inside` in it. Its content widths
/// were read without a record of the boxes inside.
fn fitted_page(inside: Vec<Node>) -> Node {
    fitted_to(flex(FlexDirection::Column), inside)
}

/// As `fitted_page`, for a column that asks how wide its content is in one line alone.
fn started_page(inside: Vec<Node>) -> Node {
    let mut around = flex(FlexDirection::Column);
    around.align_items = AlignItems::FlexStart;
    block(vec![node(around, vec![block(inside)])])
}

fn fitted_to(mut fitted: BoxStyle, inside: Vec<Node>) -> Node {
    fitted.margin = [px(0.), LengthValue::Auto, px(0.), LengthValue::Auto];
    let around = flex(FlexDirection::Column);
    block(vec![node(around, vec![node(fitted, inside)])])
}

/// A text narrower than one beside it, before the edit and after it, leaves the widths of the
/// box around both, and so does one that reaches the greatest width of that box. The other texts
/// are not read for that.
#[test]
fn an_edit_of_a_narrower_text_reads_none_beside_it() {
    let words = |n| text(style(Display::Block), n);
    let mut limited = style(Display::Block);
    limited.max_size[0] = px(280.);
    let mut within = style(Display::Block);
    within.max_size[0] = LengthValue::Percent(1.);
    let narrower = [3, 5, 2, 4];
    // The box around the texts, one of the others, and the edits, which leave the lines.
    for (around, other, edits) in [
        (None, style(Display::Block), narrower),
        (Some(style(Display::Block)), style(Display::Block), narrower),
        (Some(style(Display::Block)), within, narrower),
        (Some(limited), style(Display::Block), [9, 12, 8, 14]),
    ] {
        for page in [fitted_page, started_page] {
            let work = [2, 40].map(|count| {
                let mut texts = vec![words(edits[3]), words(6), text(other.clone(), 2)];
                texts.extend((0..count).map(|_| words(2)));
                let at = if around.is_some() { 5 } else { 3 };
                let inside = match &around {
                    Some(around) => vec![block(vec![node(around.clone(), texts)]), words(3)],
                    None => texts,
                };
                let edits = edits.map(|n| Edit::Text(at, n));
                assert_fresh(page(inside), &edits)[0][1..].to_vec()
            });
            assert_eq!(work[0], work[1], "{edits:?}");
        }
    }
}

/// The nearest cases where the box around the text does get another width: the text was the
/// widest, becomes it, or has the longest word.
#[test]
fn an_edit_of_the_widest_text_shows_in_the_box_around_it() {
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    let words = |n| text(style(Display::Block), n);
    let padded = |n: i32, inner: f32, outer: f32| {
        let mut s = style(Display::Block);
        (s.padding[3], s.border.right, s.margin[1]) = (px(inner), units(1), px(outer));
        text(s, n)
    };
    let mut percent = style(Display::Block);
    (percent.margin[3], percent.padding[1]) =
        (LengthValue::Percent(0.2), LengthValue::Percent(0.1));
    let mut scrolls = style(Display::Block);
    (scrolls.overflow, scrolls.scrollbar_gutter.right) = ([Overflow::Auto; 2], units(20));
    // The text, with the widest text beside it, which is 120px or 160px wide.
    let pages = [
        (words(2), words(3)),
        (words(1), words(4)),
        (padded(2, 39., 0.), words(4)),
        (padded(2, 0., 39.), words(4)),
        (padded(2, 0., -41.), words(2)),
        (text(percent, 2), words(3)),
        (words(unbroken), words(3)),
        (words(broken), words(3)),
    ];
    let edits = [
        1, 2, 3, 4, 5, 3, unbroken, broken, 3, 2, 1, 4, unbroken, 1, broken, 2,
    ];
    for width in [320, 100, 50] {
        for (edited, beside) in &pages {
            for around in [None, Some(style(Display::Block)), Some(scrolls.clone())] {
                let texts = vec![edited.clone(), beside.clone()];
                let (inside, at) = match around {
                    Some(around) => (vec![node(around, texts), words(1)], 4),
                    None => (texts, 3),
                };
                let edits = edits.map(|n| Edit::Text(at, n));
                assert_fresh_in(in_width(width), started_page(inside.clone()), &edits);
                assert_fresh_in(in_width(width), fitted_page(inside), &edits);
            }
        }
    }
}

/// A box at its greatest width stays there while the edited text reaches it, whatever the others
/// do, and leaves it when the text was the only one to reach it. A percentage inside changes none
/// of this: it is of a width that no question about the box gives.
#[test]
fn an_edit_shows_in_a_box_that_leaves_its_greatest_width() {
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    let words = |n| text(style(Display::Block), n);
    let mut scrolls = style(Display::Block);
    scrolls.max_size[0] = LengthValue::Percent(1.);
    scrolls.overflow = [Overflow::Auto; 2];
    let limited = |width: f32, least: LengthValue| {
        let mut s = padded(3.);
        (s.max_size[0], s.min_size[0]) = (px(width), least);
        s
    };
    let auto = LengthValue::Auto;
    for around in [
        limited(100., auto),
        limited(160., auto),
        limited(100., px(130.)),
        limited(500., px(130.)),
    ] {
        for box_sizing in [BoxSizing::BorderBox, BoxSizing::ContentBox] {
            for beside in [words(1), words(5), text(scrolls.clone(), 5)] {
                let around = BoxStyle {
                    box_sizing,
                    ..around.clone()
                };
                let edits = [4, 6, 3, 2, 1, 4, unbroken, broken, 5, unbroken, 1, 6];
                let list = node(around, vec![words(1), beside]);
                // The item shrinks by the width that it has without its greatest one.
                let in_row = block(vec![row(vec![list.clone(), words(8)])]);
                assert_fresh(in_row, &edits.map(|n| Edit::Text(3, n)));
                let page = fitted_page(vec![block(vec![list, words(1)])]);
                // In a narrow page both widths are read.
                for width in [320, 90] {
                    let edits = edits.map(|n| Edit::Text(5, n));
                    assert_fresh_in(in_width(width), page.clone(), &edits);
                }
            }
        }
    }
}

/// Texts that float or are items of a row stand beside each other: each makes the box wider.
#[test]
fn an_edit_shows_in_a_box_as_wide_as_its_texts_together() {
    let mut floats = style(Display::Block);
    floats.float = FloatSide::Left;
    let words = |s: &BoxStyle, n| text(s.clone(), n);
    let plain = style(Display::Block);
    let list = |s: &BoxStyle| vec![words(s, 1), words(s, 3)];
    let mixed = vec![words(&plain, 1), words(&floats, 3), words(&floats, 1)];
    let edits = [2, 1, 2, 3, 1];
    for (around, inside) in [
        (style(Display::Block), list(&floats)),
        (style(Display::Block), mixed),
        (flex(FlexDirection::Row), list(&plain)),
        (grid(Display::Grid, 2), list(&plain)),
    ] {
        let edits = |at| edits.map(|n| Edit::Text(at, n));
        assert_fresh(fitted_to(around.clone(), inside.clone()), &edits(3));
        let around = node(around, inside);
        let mut column = grid(Display::Grid, 1);
        column.grid.columns = [GridTrackSize::Auto].into();
        assert_fresh(fitted_to(column, vec![around.clone()]), &edits(4));
        assert_fresh(fitted_page(vec![around]), &edits(4));
    }
}

/// Of two floats and a text below them, the floats beside each other give the width. Once one is
/// narrower, the text does. The fast path keeps such widths in a page that breaks its own lines.
#[test]
fn an_edit_of_a_float_shows_in_the_box_around_it() {
    let [long, short, medium] = wrapping_columns::ONE_WORD;
    let mut float = style(Display::Block);
    float.float = FloatSide::Left;
    let texts = vec![
        text(float.clone(), long),
        text(float, medium),
        text(style(Display::Block), long),
    ];
    let mut start = flex(FlexDirection::Row);
    start.align_items = AlignItems::FlexStart;
    let page = node(start, vec![row(vec![block(texts)])]);
    let edits = [Edit::Text(5, 6), Edit::Text(4, short), Edit::Window(400)];
    assert_fresh_in(in_width(120), page, &edits);
}

/// Two columns make a box twice as wide as the text that fills one, and a vertical text is as wide
/// as its lines are high. Boxes get these styles after the texts were measured without.
#[test]
fn an_edit_shows_in_a_box_that_is_not_as_wide_as_its_widest_text() {
    let words = |n| text(style(Display::Block), n);
    let columns = |s: &mut BoxStyle| {
        s.column_style_mut().count = core::num::NonZeroU16::new(2);
    };
    let vertical = |s: &mut BoxStyle| s.writing.mode = WritingMode::VerticalRl;
    let mut fitted = style(Display::Block);
    fitted.margin = [px(0.), LengthValue::Auto, px(0.), LengthValue::Auto];
    // A row reads only whether its growing item may be as narrow.
    let mut growing = style(Display::Block);
    (growing.flex_grow, growing.flex_basis) = (1., px(0.));
    for change in [columns as fn(&mut BoxStyle), vertical] {
        for (beside, width) in [(1, 320), (3, 320), (1, 90), (3, 90)] {
            let texts = vec![words(1), words(beside)];
            let item = node(growing.clone(), texts.clone());
            let in_row = block(vec![block(vec![row(vec![words(1), item])])]);
            let alone = fitted_to(fitted.clone(), texts);
            for (page, around, at, text) in [(alone, &fitted, 2, 3), (in_row, &growing, 4, 5)] {
                for (place, mut changed) in [(at, around.clone()), (text, words(1).0)] {
                    change(&mut changed);
                    let mut edits = vec![Edit::Style(place, changed)];
                    edits.extend([2, 1, 4, 3, 5, 2, 1].map(|n| Edit::Text(text, n)));
                    assert_fresh_in(in_width(width), page.clone(), &edits);
                }
            }
        }
    }
}

/// A row reads only whether its growing item may be as narrow as its share. A text no wider than
/// that leaves it so, and the other boxes of the item are not read again.
#[test]
fn an_edit_in_a_growing_item_reads_none_of_the_boxes_beside_it() {
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    let words = |n| text(style(Display::Block), n);
    let mut growing = style(Display::Block);
    (growing.flex_grow, growing.flex_basis) = (1., px(0.));
    let mut in_column = flex(FlexDirection::Column);
    (in_column.flex_grow, in_column.flex_basis) = (1., px(0.));
    for item in [growing, in_column] {
        let page = |n: i32, count: usize| {
            let mut texts = vec![words(n), row(vec![words(1)])];
            texts.extend((0..count).map(|_| row(vec![words(2)])));
            let picture = node(sized(px(80.), px(80.)), vec![]);
            block(vec![row(vec![picture, node(item.clone(), texts)])])
        };
        // Two lines each, of the 240px that the item gets.
        let edits = [7, 9, 12, 8].map(|n| Edit::Text(4, n));
        let work = [2, 40].map(|count| assert_fresh(page(10, count), &edits)[0][1..].to_vec());
        assert_eq!(work[0], work[1]);

        // A word of 120px is wider than the item in the narrowest page.
        let edits = [unbroken, broken, 2, unbroken, 5, 1, unbroken].map(|n| Edit::Text(4, n));
        for width in [320, 200, 160, 100] {
            assert_fresh_in(in_width(width), page(3, 2), &edits);
        }
    }
}

/// The row reads the width of the grid itself, of which the block in it records only a limit.
#[test]
fn an_edit_shows_in_a_grid_whose_width_a_row_reads() {
    let [_, short, long] = wrapping_columns::ONE_WORD;
    let list = block(vec![text(style(Display::Block), long)]);
    let page = row(vec![node(style(Display::Grid), vec![list])]);
    let edits = [short, long, 2].map(|n| Edit::Text(3, n));
    assert_fresh_in(in_width(100), page, &edits);
}

/// The items of a row shrink by the width that they have without a greatest one.
#[test]
fn an_edit_shows_in_an_item_that_shrinks_from_over_its_greatest_width() {
    let [long, _, medium] = wrapping_columns::ONE_WORD;
    let words = |n| text(style(Display::Block), n);
    let mut limited = style(Display::Block);
    limited.max_size[0] = px(100.);
    limited.overflow = [Overflow::Scroll; 2];
    let mut narrow = style(Display::Grid);
    narrow.grid.columns = vec![GridTrackSize::MinContent];
    let shrinks = row(vec![node(limited, vec![words(long)]), words(3)]);
    let page = block(vec![node(narrow, vec![shrinks])]);
    let edits = [3, long, medium, long, 5, medium, long].map(|n| Edit::Text(4, n));
    assert_fresh_in(in_width(80), page, &edits);
}

/// Of a box with a width of its own, a row asks both for that and for the width without it.
#[test]
fn an_edit_shows_in_an_item_with_a_width_of_its_own() {
    let long = wrapping_columns::ONE_WORD[0];
    let words = |n| text(style(Display::Block), n);
    let mut own = flex(FlexDirection::Column);
    own.size[0] = px(80.);
    own.max_size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    for beside in [long, 4] {
        let item = node(own.clone(), vec![words(1), words(beside)]);
        let page = block(vec![row(vec![row(vec![item])])]);
        assert_fresh_in(
            in_width(210),
            page,
            &[2, 3, 1, 2, 5, 3].map(|n| Edit::Text(4, n)),
        );
    }
}

/// A text that is at least as wide as without a break does not tell that by its own least width.
#[test]
fn an_edit_shows_in_a_box_around_a_text_that_cannot_break() {
    let words = |n| text(style(Display::Block), n);
    let edits = |at| [2, 5, 1, 4, 3, 7, 2].map(|n| Edit::Text(at, n));
    let mut unbroken = style(Display::Block);
    unbroken.min_size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    let column = flex(FlexDirection::Column);
    let texts = vec![text(unbroken, 1), words(3)];
    let mut wraps = flex(FlexDirection::Row);
    wraps.flex_wrap = FlexWrap::Wrap;
    for width in [320, 90] {
        let page = fitted_page(vec![node(column.clone(), texts.clone())]);
        assert_fresh_in(in_width(width), page, &edits(4));
        let items = vec![node(column.clone(), texts.clone()), words(8)];
        let page = block(vec![node(wraps.clone(), items)]);
        assert_fresh_in(in_width(width), page, &edits(3));
    }
}

/// A window that an edit did not see reads widths that the one before did not.
#[test]
fn an_edit_shows_in_the_next_window() {
    let one = wrapping_columns::ONE_WORD[2];
    let words = |n| text(style(Display::Block), n);
    let edits = |at, before, after, windows: [i32; 2]| {
        let [between, last] = windows.map(Edit::Window);
        [Edit::Text(at, before), between, Edit::Text(at, after), last]
    };
    // Only the greatest width was read, and then the least one.
    for ([before, after], limit, width) in [([3, one], 120., 100), ([one, 3], 140., 190)] {
        let mut limited = style(Display::Block);
        limited.max_size[0] = px(limit);
        let limited = node(limited, vec![words(1)]);
        let page = row(vec![row(vec![words(one), limited])]);
        assert_fresh_in(
            in_width(width),
            page,
            &edits(4, before, after, [320, width]),
        );
    }
    // Only that the text fills the window was read, and then its greatest width.
    let mut column = flex(FlexDirection::Column);
    column.align_items = AlignItems::FlexStart;
    let page = block(vec![node(column, vec![block(vec![words(1)])])]);
    assert_fresh_in(in_width(120), page, &edits(3, 5, 6, [160, 240]));
}

/// Whether texts of the page stand in a line, which another solver lays out.
pub fn has_a_line(page: &Node) -> bool {
    page.0.display == Display::InlineBlock || page.2.iter().any(has_a_line)
}

/// Texts in a line make the box around them as wide as all of them together.
#[test]
fn an_edit_shows_in_a_box_as_wide_as_the_texts_of_its_line() {
    let [long, short, medium] = wrapping_columns::ONE_WORD;
    let line = [short, medium, 2].map(|n| text(style(Display::InlineBlock), n));
    let beside = node(sized(px(120.), LengthValue::Auto), vec![]);
    let page = block(vec![row(vec![row(vec![block(line.into())]), beside])]);
    let edits = [
        Edit::Text(5, long),
        Edit::Window(400),
        Edit::Text(4, medium),
    ];
    assert_fresh_in(in_width(120), page, &edits);
}
