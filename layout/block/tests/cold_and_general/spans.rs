//! A box with a layout of its own that becomes a span of the lines around it, and one that was.
use super::{resized_lines::lines, *};

/// The parent, the display and the position, and the words of each box. The first is the page.
type Page = Vec<(usize, Kind, &'static str)>;
type Kind = (Display, Position);
type Row = (NodeKey, LayoutPoint, LayoutSize, Vec<LineRecord>);

fn read(job: &LayoutSession, id: FragmentId, at: LayoutPoint, out: &mut Vec<Row>) {
    let f = job.arena().get(job.published_child(id));
    let lines = f.lines.map(|l| job.arena().with_lines(l, |l| l.to_vec()));
    out.push((f.node, at, f.size, lines.unwrap_or_default()));
    for child in f.children.iter() {
        read(job, child.fragment, child.offset, out);
    }
}

fn styled((display, position): Kind) -> BoxStyle {
    let mut s = style(display);
    s.position = position;
    s
}

struct Shown {
    job: LayoutSession,
    keys: Vec<NodeKey>,
}

impl Shown {
    fn new(page: &Page, fast: bool) -> Self {
        let mut tree = SimpleTree::default();
        let mut keys: Vec<NodeKey> = vec![];
        for &(parent, kind, words) in page {
            let key = tree.insert(keys.get(parent).copied(), styled(kind));
            tree.set_text(key, words.into());
            // A line that holds its letters: a block goes on only from boxes that hold theirs.
            let line_height = Some(units(20));
            tree.set_text_style(
                key,
                TextStyle {
                    line_height,
                    ..Default::default()
                },
            );
            keys.push(key);
        }
        let solvers = match fast {
            true => registry().with_factory_beside_fast_paths(lines),
            false => registry().with_configured_factory(lines),
        };
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
        Self { job, keys }
    }
    /// A turn that sets all that differs between the pages, lays the second out, and can undo it.
    fn turn(&mut self, from: &Page, to: &Page, width: i32, undone: bool) -> Vec<Row> {
        self.job.begin_txn();
        for (i, (was, now)) in from.iter().zip(to).enumerate() {
            let key = self.keys[i];
            if was.0 != now.0 {
                let last = self.job.tree().children(self.keys[now.0]).len();
                self.job.txn_reparent(key, self.keys[now.0], last);
            }
            if was.1 != now.1 {
                self.job.txn_set_style(key, styled(now.1));
            }
            if was.2 != now.2 {
                self.job.txn_set_text(key, now.2.into());
            }
        }
        let space = ConstraintSpace {
            available: [Available::Definite(units(width)), Available::MaxContent],
            percent_basis: [Some(units(width)), None],
            ..viewport()
        };
        let slices = LayoutCheckpoints::default();
        let roots = [(self.keys[0], space, to[0].1 .0.child_solver())];
        let mut task = self.job.txn_revalidate_roots(&roots, &slices);
        (slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))).unwrap();
        drop(task);
        let mut rows = vec![];
        let page = self.job.accepted_fragment(self.keys[0]).unwrap();
        read(&self.job, page, LayoutPoint::default(), &mut rows);
        if undone {
            while self.job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            while !self.job.commit_txn(&mut Budget::new(u32::MAX)) {}
            self.job.settle();
        }
        rows
    }
}

/// The lines hold a span's words. A record from the time that it had a layout of its own must not
/// let an edit of the words end at it: the lines would keep the old ones.
#[test]
fn an_edit_of_a_span_that_was_a_box_reaches_its_lines() {
    let [block, flex, grid, span_kind] = [
        Display::Block,
        Display::Flex,
        Display::Grid,
        Display::Inline,
    ]
    .map(|d| (d, Position::Static));
    let absolute = (Display::Block, Position::Absolute);
    let edit = |of: &Page, change: &dyn Fn(&mut Page)| {
        let mut next = of.clone();
        change(&mut next);
        next
    };
    for kind in [block, flex, grid, absolute] {
        // In the page, whose lines the span then stands in, or in a block of it.
        for (inside, beside) in [(0, None), (0, Some((0, block, "beside"))), (2, None)] {
            let mut page = vec![(0, block, ""), (0, block, "first"), (0, block, "")];
            page.extend([(2, block, "second"), (inside, kind, "one two three")]);
            page.extend(beside);
            // More lines: the page is laid out again, and can go on from that layout.
            let long = "one two three four five six seven eight nine ten";
            let longer = edit(&page, &|p| p[4].2 = long);
            let span = edit(&longer, &|p| p[4].1 = span_kind);
            let words = edit(&span, &|p| p[4].2 = "a");
            let moved = edit(&span, &|p| p[4].0 = 2 - inside);
            let there = edit(&moved, &|p| p[4].2 = "a");
            let boxed = edit(&words, &|p| p[4].1 = kind);
            let again = edit(&boxed, &|p| p[4].2 = long);
            // What each turn shows, in which width, and whether it is undone.
            let histories: [&[(&Page, i32, bool)]; 6] = [
                &[(&span, 300, false), (&words, 300, false)],
                &[(&span, 300, false), (&span, 60, false), (&words, 60, false)],
                &[
                    (&span, 300, false),
                    (&words, 300, true),
                    (&words, 300, false),
                ],
                &[
                    (&span, 300, true),
                    (&words, 300, false),
                    (&boxed, 300, false),
                ],
                &[
                    (&words, 300, false),
                    (&boxed, 300, false),
                    (&again, 300, false),
                ],
                &[
                    (&span, 300, false),
                    (&moved, 300, false),
                    (&there, 300, false),
                ],
            ];
            for (history, fast) in histories.iter().flat_map(|h| [(h, true), (h, false)]) {
                let mut shown = Shown::new(&page, fast);
                shown.turn(&page, &page, 300, false);
                shown.turn(&page, &longer, 300, false);
                let mut at = &longer;
                for (turn, &(next, width, undone)) in history.iter().enumerate() {
                    let edited = shown.turn(at, next, width, undone);
                    let fresh = Shown::new(next, fast).turn(next, next, width, false);
                    assert_eq!(
                        edited, fresh,
                        "{kind:?} {inside} {beside:?} {turn} of {history:?}"
                    );
                    at = if undone { at } else { next };
                }
            }
        }
    }
}

/// A box in a span stands on a line by its baseline. The page, which asks the box, reads that for
/// the span.
#[test]
fn a_box_in_a_span_moves_with_its_baseline() {
    let [block, flex, span, none] = [
        Display::Block,
        Display::Flex,
        Display::Inline,
        Display::None,
    ]
    .map(|d| (d, Position::Static));
    for holder in [block, flex] {
        let two_lines = "one two three four five six seven eight";
        let mut page = vec![(0, block, "word"), (0, span, ""), (1, holder, "")];
        page.extend([(2, block, "one"), (2, block, two_lines)]);
        // None changes the size of the holder.
        let edits: [&dyn Fn(&mut Page); 5] = [
            &|p| p[3].2 = "",
            &|p| p[3].1 = none,
            &|p| p[4].1 = flex,
            &|p| p[4].1 = block,
            &|p| p[3] = (2, block, "one"),
        ];
        for fast in [true, false] {
            let mut shown = Shown::new(&page, fast);
            shown.turn(&page, &page, 300, false);
            let mut at = page.clone();
            for (n, edit) in edits.iter().enumerate() {
                let mut next = at.clone();
                edit(&mut next);
                let edited = shown.turn(&at, &next, 300, false);
                let fresh = Shown::new(&next, fast).turn(&next, &next, 300, false);
                assert_eq!(edited, fresh, "{holder:?} edit {n}");
                at = next;
            }
        }
    }
}
