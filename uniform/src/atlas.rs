use crate::{Blurred, Item, Outline, QuickMap, Ramp, border::Covering, quick::Quick, shade::Piece};
use exact_uniform_text::{GlyphKey, Mask, rasterize};
use std::{cell::RefCell, collections::VecDeque, sync::Arc};

/// How many bytes of letters stay for the next atlas: more than the letters of a few pages.
const LETTERS: usize = 512 << 10;

/// The letters that this thread drew last. Each page and each dialog has an atlas of its own, and one that
/// is full is replaced, but the letters are mostly the same.
#[derive(Default)]
struct Letters {
    masks: QuickMap<GlyphKey, Option<Mask>>,
    /// The oldest first.
    order: VecDeque<GlyphKey>,
    bytes: usize,
}

impl Letters {
    fn draw(&mut self, key: &GlyphKey) -> Option<Mask> {
        if let Some(mask) = self.masks.get(key) {
            return mask.clone();
        }
        let mask = rasterize(key);
        self.bytes += bytes(&mask);
        self.masks.insert(*key, mask.clone());
        self.order.push_back(*key);
        while self.bytes > LETTERS
            && let Some(oldest) = self.order.pop_front()
        {
            self.bytes -= self.masks.remove(&oldest).as_ref().map_or(0, bytes);
        }
        mask
    }
}

fn bytes(mask: &Option<Mask>) -> usize {
    size_of::<(GlyphKey, Option<Mask>)>() + mask.as_ref().map_or(0, |mask| mask.coverage.len())
}

thread_local! {
    static DRAWN: RefCell<Letters> = RefCell::default();
}

/// Lets go of the letters that this thread keeps for its next page.
pub fn forget_letters() {
    DRAWN.take();
    crate::runs::forget();
}

/// What is drawn once as a mask that its colour is shown through, or as four rows of colours.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MaskKey {
    Glyph(GlyphKey),
    Outline(Arc<Outline>),
    Ramp(Arc<Ramp>),
    Blurred(Blurred),
    Border(Arc<Covering>),
    Piece(Arc<Piece>),
}

impl MaskKey {
    pub fn of(page: &crate::Page, item: &Item) -> Option<Self> {
        match item {
            Item::Glyph(glyph) => Some(Self::Glyph(glyph.key)),
            Item::Outlined(outlined) => Some(Self::Outline(outlined.outline.clone())),
            Item::Gradient(index) => Some(Self::Ramp(page.gradients[*index as usize].ramp.clone())),
            Item::Shadow(index) => Some(Self::Blurred(page.shadows[*index as usize].mask)),
            // The last two have any number.
            Item::Quad(_)
            | Item::Image(_)
            | Item::Border(_)
            | Item::Shade(_)
            | Item::Letters(_) => None,
        }
    }

    pub fn rasterize(&self) -> Option<Mask> {
        match self {
            Self::Glyph(key) => DRAWN.with_borrow_mut(|letters| letters.draw(key)),
            Self::Outline(outline) => outline.rasterize(),
            Self::Ramp(ramp) => Some(ramp.mask()),
            Self::Blurred(blurred) => Some(blurred.mask()),
            Self::Border(covering) => covering.mask(),
            Self::Piece(piece) => Some(piece.mask()),
        }
    }
}

/// Where the atlas holds a mask, and where the mask lies from its item's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// Which of the atlas's textures has it.
    pub texture: usize,
    pub at: [u32; 2],
    pub from: [i32; 2],
    pub size: [u32; 2],
}

impl Place {
    /// Whether the other one is on the same shelf and begins where this one ends.
    pub fn is_beside(&self, right: &Self) -> bool {
        let end = [self.at[0] + self.size[0], self.at[1]];
        self.texture == right.texture && end == right.at
    }

    /// As the shader takes it.
    pub fn word(self) -> u32 {
        self.at[0] | self.at[1] << 16
    }
}

/// A mask that was drawn.
#[derive(Clone, Copy)]
pub(crate) struct Held {
    /// None for one that covers nothing, as a space's.
    pub place: Option<Place>,
    /// The same for what is drawn alike.
    pub name: u64,
}

struct Shelf {
    top: u32,
    height: u32,
    used: u32,
}

/// Masks drawn once and kept (LLP 1172.023.007 D5), on shelves of a square texture, or of more than one.
pub(crate) struct Atlas {
    pub side: u32,
    /// Those of each texture. A mask that does not fit in the last one goes into the next.
    shelves: Vec<Vec<Shelf>>,
    /// How many textures it can have.
    most: usize,
    /// Every mask drawn.
    pub masks: QuickMap<MaskKey, Held>,
    letters: QuickMap<GlyphKey, Held>,
}

impl Atlas {
    pub fn new(side: u32) -> Self {
        Self {
            side,
            shelves: vec![vec![]],
            most: 1,
            masks: QuickMap::default(),
            letters: QuickMap::default(),
        }
    }

    /// One with as many textures as it needs until [`Self::close`].
    pub fn open(side: u32) -> Self {
        Self {
            most: usize::MAX,
            ..Self::new(side)
        }
    }

    pub fn is_open(&self) -> bool {
        self.most == usize::MAX
    }

    /// Has it keep to the textures that it has.
    pub fn close(&mut self) {
        self.most = self.shelves.len();
    }

    /// How many textures it has.
    pub fn textures(&self) -> usize {
        self.shelves.len()
    }

    /// As [`Self::hold`].
    #[inline(always)]
    pub fn letter(&mut self, key: &GlyphKey, new: &mut Vec<(Place, Mask)>) -> Option<Held> {
        if let Some(held) = self.letters.get(key) {
            return Some(*held);
        }
        let held = self.hold(MaskKey::Glyph(*key), new)?;
        self.letters.insert(*key, held);
        Some(held)
    }

    /// Has a mask, and gives `new` one that was not here yet. None when it does not fit, and the atlas is
    /// then to be replaced.
    #[inline]
    pub fn hold(&mut self, key: MaskKey, new: &mut Vec<(Place, Mask)>) -> Option<Held> {
        if let Some(held) = self.masks.get(&key) {
            return Some(*held);
        }
        let mask = key.rasterize();
        let place = match &mask {
            Some(mask) => Some(self.shelve(mask)?),
            None => None,
        };
        new.extend(place.zip(mask));
        let name = Quick::of(&key);
        self.masks.insert(key, Held { place, name });
        Some(Held { place, name })
    }

    fn shelve(&mut self, mask: &Mask) -> Option<Place> {
        let texture = self.shelves.len() - 1;
        let fits = mask.width.max(mask.height) <= self.side;
        shelve(self.side, texture, &mut self.shelves[texture], mask).or_else(|| {
            (fits && texture + 1 < self.most).then(|| self.shelves.push(vec![]))?;
            shelve(self.side, texture + 1, &mut self.shelves[texture + 1], mask)
        })
    }
}

/// Finds a mask a place on the shelves of a texture with this side.
fn shelve(side: u32, texture: usize, shelves: &mut Vec<Shelf>, mask: &Mask) -> Option<Place> {
    // Steps of height, so that a shelf takes masks of nearly one height.
    let height = mask
        .height
        .next_multiple_of(4.max(mask.height.next_power_of_two() / 8));
    let width = mask.width;
    let fits = |shelf: &Shelf| shelf.height == height && shelf.used + width <= side;
    let at = shelves.iter().position(fits).or_else(|| {
        let top = shelves.last().map_or(0, |last| last.top + last.height);
        if top + height > side || width > side {
            return None;
        }
        shelves.push(Shelf {
            top,
            height,
            used: 0,
        });
        Some(shelves.len() - 1)
    })?;
    let shelf = &mut shelves[at];
    let place = Place {
        texture,
        at: [shelf.used, shelf.top],
        from: [mask.left, mask.top],
        size: [width, mask.height],
    };
    shelf.used += width;
    Some(place)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_uniform_text::Face;

    #[test]
    fn letters_stay_for_the_next_atlas_until_there_are_too_many() {
        let key = |glyph| GlyphKey {
            face: Face::of(400),
            glyph,
            size: 40f32.to_bits(),
            scale: 4f32.to_bits(),
            quarter: 0,
        };
        let mut letters = Letters::default();
        for glyph in (1..200).chain([199]) {
            assert_eq!(letters.draw(&key(glyph)), rasterize(&key(glyph)));
        }
        let (first, last) = (key(1), key(199));
        assert!(letters.masks.contains_key(&last) && !letters.masks.contains_key(&first));
        let held: usize = letters.masks.values().map(bytes).sum();
        assert!(held == letters.bytes && held <= LETTERS);
        assert_eq!(letters.masks.len(), letters.order.len());
    }
}
