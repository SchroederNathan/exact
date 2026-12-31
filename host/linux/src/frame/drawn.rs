//! What was drawn on a frame. A later frame in the same memory restores only that.
use super::Rect;

/// The height of a tile in pixels. A line of tiles is one word, so 64 of them span the frame.
const TILE: usize = 16;

/// The tiles of a frame that may no longer show its ground. The default one records nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    width: usize,
    tiles: Vec<u64>,
}

impl Drawn {
    /// Record what is drawn on a frame of this size, which shows only its ground now.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width as usize,
            tiles: vec![0; (height as usize).div_ceil(TILE)],
        }
    }

    /// The lines of tiles that `area` touches, and the tiles of each. It is inside the frame.
    fn tiles(&self, area: Rect) -> (std::ops::Range<usize>, u64) {
        if area.is_empty() || self.tiles.is_empty() {
            return (0..0, 0);
        }
        let across = self.width.div_ceil(64);
        let tile = |x: i32| x as usize / across;
        let (first, last) = (tile(area.x), tile(area.x + area.w - 1));
        let word = (u64::MAX << first) & (u64::MAX >> (63 - last));
        let last = (area.y + area.h - 1) as usize / TILE;
        (area.y as usize / TILE..last + 1, word)
    }

    /// `area` is inside the frame.
    pub(super) fn mark(&mut self, area: Rect) {
        let (lines, word) = self.tiles(area);
        for line in &mut self.tiles[lines] {
            *line |= word;
        }
    }

    /// Whether anything can be drawn in a row of the frame.
    #[cfg(feature = "poses")]
    pub(super) fn touches(&self, row: usize) -> bool {
        self.tiles[row / TILE] != 0
    }

    /// Whether anything can be drawn in `area`, which is inside the frame.
    #[cfg(feature = "drawn-elsewhere")]
    pub(crate) fn has(&self, area: Rect) -> bool {
        let (lines, word) = self.tiles(area);
        self.tiles[lines].iter().any(|line| line & word != 0)
    }

    /// The boxes of tiles that differ between this frame and an older one of the same size, whose pixels
    /// come with what was drawn there. Both have one ground.
    pub fn changes(&self, pixels: &[u32], (old, before): (&Self, &[u32])) -> Vec<Rect> {
        let across = self.width.div_ceil(64);
        let mut boxes: Vec<(Rect, usize)> = vec![];
        for (line, (&new, &old)) in self.tiles.iter().zip(&old.tiles).enumerate() {
            let rows = line * TILE..((line + 1) * TILE).min(pixels.len() / self.width);
            let differs = |tile: usize| {
                let columns = tile * across..((tile + 1) * across).min(self.width);
                rows.clone().any(|y| {
                    let part = y * self.width + columns.start..y * self.width + columns.end;
                    pixels[part.clone()] != before[part]
                })
            };
            let mut tile = 0;
            while tile < 64 {
                let from = tile;
                while tile < 64 && (new | old) >> tile & 1 == 1 && differs(tile) {
                    tile += 1;
                }
                if tile == from {
                    tile += 1;
                    continue;
                }
                let (left, right) = (from * across, (tile * across).min(self.width));
                let part = Rect::new(
                    left as i32,
                    rows.start as i32,
                    (right - left) as i32,
                    rows.len() as i32,
                );
                // A box goes on below as long as it is as wide.
                let above = boxes.iter_mut().find(|(above, last)| {
                    *last + 1 == line && (above.x, above.w) == (part.x, part.w)
                });
                match above {
                    Some((above, last)) => (above.h, *last) = (above.h + part.h, line),
                    None => boxes.push((part, line)),
                }
            }
        }
        boxes.into_iter().map(|(part, _)| part).collect()
    }

    /// Give the drawn tiles their ground again. Return how many pixels that took.
    pub fn restore(&self, pixels: &mut [u32], ground: u32) -> usize {
        let across = self.width.div_ceil(64);
        let mut count = 0;
        for (lines, &word) in pixels.chunks_mut(self.width * TILE).zip(&self.tiles) {
            let (mut rest, mut from) = (word, 0);
            while rest != 0 {
                let skip = rest.trailing_zeros();
                let run = (rest >> skip).trailing_ones();
                from += skip as usize;
                let to = from + run as usize;
                let columns = from * across..(to * across).min(self.width);
                if columns.len() == self.width {
                    lines.fill(ground);
                } else {
                    for line in lines.chunks_mut(self.width) {
                        line[columns.clone()].fill(ground);
                    }
                }
                count += columns.len() * (lines.len() / self.width);
                rest = rest.checked_shr(skip + run).unwrap_or(0);
                from = to;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of 128 by 40 with these boxes, each of one colour.
    fn frame(boxes: &[(Rect, u32)]) -> (Drawn, Vec<u32>) {
        let (mut drawn, mut pixels) = (Drawn::new(128, 40), vec![0; 128 * 40]);
        for &(area, colour) in boxes {
            drawn.mark(area);
            for y in area.y..area.y + area.h {
                let from = (y * 128 + area.x) as usize;
                pixels[from..from + area.w as usize].fill(colour);
            }
        }
        (drawn, pixels)
    }

    #[test]
    fn changes_are_the_boxes_of_the_tiles_that_differ() {
        let still = (Rect::new(0, 0, 10, 10), 1);
        let (old, before) = frame(&[still, (Rect::new(100, 0, 4, 4), 2)]);
        let (new, pixels) = frame(&[still, (Rect::new(20, 10, 7, 30), 3)]);
        let changes = new.changes(&pixels, (&old, &before));
        // Tiles are 2 wide and 16 high, and the last line of them is cut.
        assert_eq!(changes, [Rect::new(20, 0, 8, 40), Rect::new(100, 0, 4, 16)]);
        assert_eq!(new.changes(&pixels, (&new, &pixels)), []);
    }
}
