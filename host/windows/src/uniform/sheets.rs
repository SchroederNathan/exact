//! What the host paints itself: a clear sheet of pixels over the page, and one over each dialog and
//! popover. The window gets only the parts of a sheet that differ from the one it shows.
use display::{frame::Drawn, Frame, Rect};
use exact_uniform_windows::Patch;

type Boxes = Vec<(u32, (f32, f32))>;

/// The pixels of a sheet, and where something was drawn on them.
struct Painted {
    pixels: Vec<u32>,
    drawn: Drawn,
    size: (u32, u32),
}

#[derive(Default)]
struct Sheet {
    shown: Option<Painted>,
    /// The memory of the sheet before that, for the next one.
    spare: Option<Painted>,
}

/// One storey of a window after a walk.
pub(super) struct Storey {
    /// By how many device pixels it blurs all that is under it, or 0.
    pub blur: f32,
    /// The boxes below the sheet, each with the place of its left top corner. The page has none.
    pub boxes: Boxes,
    /// How many storeys below it are of the same boxes, which it then does not show again.
    pub nth: u32,
    pub changes: Vec<Patch>,
    /// The nodes of those boxes that are over something on the sheet, and where each is.
    pub raised: Vec<(u32, Rect)>,
}

/// A storey that the walk is at, and where the host has painted something on its sheet.
struct Open {
    storey: Storey,
    painted: Vec<Rect>,
    /// The sheet, unless the frame has it.
    sheet: Option<(Vec<u32>, Drawn)>,
}

#[derive(Default)]
pub(super) struct Sheets {
    /// The lowest first.
    sheets: Vec<Sheet>,
    storeys: Vec<Storey>,
    /// Those that the walk is at, the lowest first, and which of them the frame is for.
    open: Vec<Open>,
    at: usize,
    /// Which one [`Self::turn`] gives it.
    next: usize,
    /// That of the frame.
    size: (u32, u32),
}

impl Sheets {
    pub fn begin(&mut self) {
        self.storeys.clear();
    }

    /// Nothing shows any of the sheets.
    pub fn forget(&mut self) {
        for sheet in &mut self.sheets {
            sheet.shown = None;
        }
    }

    /// Give the frame a clear sheet over `boxes`, and over all that was drawn before.
    pub fn lift(&mut self, frame: &mut Frame, boxes: &[(u32, (f32, f32))]) {
        self.close(frame);
        self.size = (frame.width, frame.height);
        self.open(boxes.to_vec());
        self.next = 0;
        self.turn(frame);
    }

    /// Give the frame a clear sheet over all that was drawn before, which is blurred by so many device pixels.
    pub fn blur(&mut self, frame: &mut Frame, by: f32) {
        self.lift(frame, &[]);
        self.open[0].storey.blur = by;
    }

    /// Start a storey over the others.
    fn open(&mut self, boxes: Boxes) {
        let size = self.size;
        let at = self.storeys.len() + self.open.len();
        if self.sheets.len() == at {
            self.sheets.push(Sheet::default());
        }
        let spare = self.sheets[at].spare.take();
        let sheet = match spare.filter(|spare| spare.size == size) {
            Some(mut spare) => {
                spare.drawn.restore(&mut spare.pixels, 0);
                spare.pixels
            }
            None => clear(size),
        };
        self.open.push(Open {
            storey: Storey {
                blur: 0.,
                boxes,
                nth: self.open.len() as u32,
                changes: Vec::new(),
                raised: Vec::new(),
            },
            painted: Vec::new(),
            sheet: Some((sheet, Drawn::new(size.0, size.1))),
        });
    }

    /// Give the frame the sheet that is next.
    pub fn turn(&mut self, frame: &mut Frame) {
        let of = (&mut frame.pixels, &mut frame.drawn);
        if let Some(open) = self
            .open
            .get_mut(self.at)
            .filter(|open| open.sheet.is_none())
        {
            open.sheet = Some((std::mem::replace(of.0, vec![0]), std::mem::take(of.1)));
        }
        self.at = self.next;
        if let Some(sheet) = self
            .open
            .get_mut(self.at)
            .and_then(|open| open.sheet.take())
        {
            (*of.0, *of.1) = sheet;
        }
    }

    /// The host paints something in a part of the page. It is over all that is there, so on the lowest sheet with
    /// nothing of that over it. Says whether the frame has another one.
    pub fn paint(&mut self, seen: Rect) -> bool {
        if seen.is_empty() || self.open.is_empty() {
            return false;
        }
        let all = self.open.iter().enumerate().rev();
        let mut under = all.filter_map(|(at, open)| match open.meets(seen) {
            (true, _) => Some(at + 1),
            (_, true) => Some(at),
            _ => None,
        });
        self.next = under.next().unwrap_or(0);
        if self.next == self.open.len() {
            self.open(Vec::new());
        }
        self.open[self.next].painted.push(seen);
        self.next != self.at
    }

    /// A node that the renderer draws shows in a part of the page. `hides` is whether it hides all that is under it
    /// there, which the walk then takes from the sheet that the frame has.
    pub fn show(&mut self, node: u32, seen: Rect, hides: bool) {
        if seen.is_empty() {
            return;
        }
        for (at, open) in self.open.iter_mut().enumerate().rev() {
            let (raised, painted) = open.meets(seen);
            if !raised && hides && at == self.at {
                open.painted.retain(|other| other.intersect(seen) != *other);
            } else if raised || painted {
                return open.storey.raised.push((node, seen));
            }
        }
    }

    /// The storeys of the walk, which is over. The frame shows nothing then.
    pub fn end(&mut self, frame: &mut Frame) -> Vec<Storey> {
        self.close(frame);
        self.sheets.truncate(self.storeys.len());
        std::mem::take(&mut self.storeys)
    }

    /// End the storeys that the walk was at.
    fn close(&mut self, frame: &mut Frame) {
        // The frame has none of the sheets then.
        self.next = usize::MAX;
        self.turn(frame);
        for mut open in std::mem::take(&mut self.open) {
            let (pixels, drawn) = open.sheet.take().expect("the frame gave it back");
            let sheet = &mut self.sheets[self.storeys.len()];
            open.storey.changes = sheet.show(pixels, drawn, self.size);
            self.storeys.push(open.storey);
        }
    }
}

impl Open {
    /// Whether something that is raised over the sheet is there, and whether something on it is.
    fn meets(&self, seen: Rect) -> (bool, bool) {
        let meets = |other: &Rect| !other.intersect(seen).is_empty();
        let mut raised = self.storey.raised.iter();
        (
            raised.any(|(_, other)| meets(other)),
            self.painted.iter().any(meets),
        )
    }
}

impl Sheet {
    /// Has these pixels from now on. Gives the parts that differ from those before.
    fn show(&mut self, pixels: Vec<u32>, drawn: Drawn, size: (u32, u32)) -> Vec<Patch> {
        let new = Painted {
            pixels,
            drawn,
            size,
        };
        let before = self.shown.take().filter(|shown| shown.size == size);
        let before = before.unwrap_or_else(|| Painted {
            pixels: clear(size),
            drawn: Drawn::new(size.0, size.1),
            size,
        });
        let changes = new
            .drawn
            .changes(&new.pixels, (&before.drawn, &before.pixels));
        let width = size.0 as usize;
        let patch = |part: Rect| {
            let [x, y, w, h] = [part.x, part.y, part.w, part.h].map(|side| side as usize);
            let rows = new.pixels[y * width..].chunks(width).take(h);
            Patch {
                edges: [part.x, part.y, part.x + part.w, part.y + part.h],
                pixels: rows.flat_map(|row| &row[x..x + w]).copied().collect(),
            }
        };
        let changes = changes.into_iter().map(patch).collect();
        (self.shown, self.spare) = (Some(new), Some(before));
        changes
    }
}

/// The system gives memory for the pixels that are written.
fn clear((width, height): (u32, u32)) -> Vec<u32> {
    vec![0; width as usize * height as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use display::Rect;

    fn walk(sheets: &mut Sheets, fills: &[&[(i32, u32)]]) -> Vec<Vec<([i32; 4], u32)>> {
        let mut frame = Frame::new(128, 64, 0);
        sheets.begin();
        for (at, fills) in (0..).zip(fills) {
            sheets.lift(&mut frame, &[(at, (0., 0.))]);
            for &(x, colour) in *fills {
                let area = Rect::snap(x as f32, 0., 2., 16.);
                let clip = display::frame::Clip::to(frame.bounds());
                frame.fill(area, [(0, 0); 4], clip, colour);
            }
        }
        let storeys = sheets.end(&mut frame);
        let changes = |storey: Storey| {
            let one = |patch: Patch| {
                assert!(patch.pixels.iter().all(|&pixel| pixel == patch.pixels[0]));
                (patch.edges, patch.pixels[0])
            };
            storey.changes.into_iter().map(one).collect()
        };
        storeys.into_iter().map(changes).collect()
    }

    #[test]
    fn a_window_gets_what_differs_from_the_sheet_that_it_shows() {
        let mut sheets = Sheets::default();
        let (red, blue) = (0xff00_00ff, 0x0000_ffff);
        let red_there = ([0, 0, 2, 16], 0xffff_0000);
        let blue_there = ([4, 0, 6, 16], 0xff00_00ff);
        assert_eq!(walk(&mut sheets, &[&[(0, red)]]), [vec![red_there]]);
        assert_eq!(walk(&mut sheets, &[&[(0, red)]]), [vec![]]);
        let both: &[&[_]] = &[&[(0, red)], &[(4, blue)]];
        assert_eq!(walk(&mut sheets, both), [vec![], vec![blue_there]]);
        // The first sheet clears, and the second goes.
        assert_eq!(walk(&mut sheets, &[&[]]), [vec![([0, 0, 2, 16], 0)]]);
        assert_eq!(walk(&mut sheets, both), [vec![red_there], vec![blue_there]]);
        sheets.forget();
        assert_eq!(walk(&mut sheets, both), [vec![red_there], vec![blue_there]]);
    }

    #[test]
    fn a_node_over_what_the_host_paints_is_raised_with_what_is_over_it() {
        let mut frame = Frame::new(128, 64, 0);
        let mut sheets = Sheets::default();
        let at = |x: i32| Rect::snap(x as f32, 0., 10., 10.);
        sheets.begin();
        sheets.lift(&mut frame, &[]);
        sheets.show(1, at(0), false);
        sheets.paint(at(0));
        sheets.paint(at(40));
        sheets.show(2, at(10), false);
        sheets.show(3, at(5), false);
        // This hides what the host painted under it.
        sheets.show(4, at(40), true);
        sheets.show(5, at(45), false);
        // This is over a node that is raised.
        sheets.show(6, at(12), true);
        // A dialog is over all of them.
        sheets.lift(&mut frame, &[]);
        sheets.show(7, at(0), false);
        let storeys = sheets.end(&mut frame).into_iter();
        let raised = storeys.map(|it| it.raised.iter().map(|(node, _)| *node).collect::<Vec<_>>());
        assert_eq!(raised.collect::<Vec<_>>(), [vec![3, 6], vec![]]);
    }

    #[test]
    fn what_the_host_paints_over_a_raised_node_is_on_a_sheet_over_that() {
        let mut frame = Frame::new(128, 64, 0);
        let mut sheets = Sheets::default();
        let paint = |sheets: &mut Sheets, frame: &mut Frame, at: Rect, colour| {
            if sheets.paint(at) {
                sheets.turn(frame);
            }
            let clip = display::frame::Clip::to(frame.bounds());
            frame.fill(at, [(0, 0); 4], clip, colour);
            sheets.at
        };
        sheets.begin();
        sheets.lift(&mut frame, &[]);
        // In each of two rows is a control, over it a panel, on that another control, and over all a text.
        for row in 0..2 {
            let at = |x: i32, w: i32| Rect::snap(x as f32, (row * 32) as f32, w as f32, 16.);
            let node = |nth| row as u32 * 10 + nth;
            assert_eq!(paint(&mut sheets, &mut frame, at(0, 8), 0xff00_00ff), 0);
            sheets.show(node(1), at(0, 40), false);
            assert_eq!(paint(&mut sheets, &mut frame, at(4, 8), 0x0000_ffff), 1);
            // It hides all that is under it, but the frame has only the sheet over the panel.
            sheets.show(node(2), at(0, 12), true);
            sheets.show(node(3), at(6, 2), false);
            sheets.show(node(4), at(100, 8), false);
        }
        let storeys = sheets.end(&mut frame);
        let raised = |it: &Storey| it.raised.iter().map(|(node, _)| *node).collect::<Vec<_>>();
        assert_eq!(raised(&storeys[0]), [1, 2, 3, 11, 12, 13]);
        assert_eq!((raised(&storeys[1]), storeys[1].nth), (vec![], 1));
        let edges = |it: &Storey| it.changes.iter().map(|it| it.edges).collect::<Vec<_>>();
        assert_eq!(edges(&storeys[0]), [[0, 0, 8, 16], [0, 32, 8, 48]]);
        assert_eq!(edges(&storeys[1]), [[4, 0, 12, 16], [4, 32, 12, 48]]);
    }
}
