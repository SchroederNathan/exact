//! Pictures' sizes and results, and drawings, for a window that paints itself (LLP 1271.003).
use super::*;
use crate::frame::{Place, Rect};
use exact_core_engine::{CaptionAxis, ImageNodeRow, VectorNodeRow};
use exact_image_api::ImageSize;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// What a drawing shows.
#[derive(Clone, Copy, Debug)]
pub enum Subject<'a> {
    /// An image's `symbol:` source.
    Symbol(&'a str),
    /// The `svg` at this place in the plan, with what its parts have now.
    Vector { site: u32, parts: &'a [Part<'a>] },
}

/// One part of a drawing. Its colours are `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Part<'a> {
    pub node: u32,
    pub parent: Option<u32>,
    pub site: u32,
    pub current: u32,
    pub fill: u32,
    pub stroke: u32,
    pub shape: &'a exact_vector::shapes::ShapeValues,
}

pub struct Art<'a> {
    pub subject: Subject<'a>,
    /// `currentColor` at the drawing.
    pub ink: u32,
    pub dark: bool,
    /// The box to fill, in the frame's pixels.
    pub size: (u32, u32),
}

/// Where the page has a picture that it does not hold yet. A box without a size waits for the
/// size of the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Near {
    Far,
    /// Less than a view away.
    Soon(Place),
    /// In the view, or in something that can be there, wherever the page has it.
    Now(Place),
}

/// Draws symbols and vectors, and knows what became of each picture.
pub trait Artist {
    fn draw(&mut self, art: &Art<'_>) -> Option<Rc<Picture>>;

    /// Each time the page draws a picture.
    fn drawn(&mut self, source: &str, place: Place);

    /// For each box of a picture that the page has no pixels of, before it asks for that.
    fn expects(&mut self, source: &str, near: Near);

    /// The sources that the page has, in order. `left`: some that it was given are not among them.
    fn keeps(&mut self, sources: &[&str], left: bool);

    /// Whether a source has more pixels to give than the page holds for its box.
    fn wants(&self, source: &str) -> bool;

    /// A source's natural size, or the reason of its failure. `None` while it loads.
    fn outcome(&mut self, source: &str) -> Option<Result<(f32, f32), Arc<str>>>;
}

type Size = (f32, f32);

/// How a symbol image looks now.
#[derive(Clone)]
pub(crate) struct Symbol {
    /// Its natural side, which `font` sets.
    pub side: f32,
    pub tint: Option<[u32; 2]>,
    pub role: Option<u8>,
    /// A native button measures and draws its symbol with its caption.
    pub caption: Option<CaptionAxis>,
}

/// The native button that draws `node` with its caption.
fn button_over(scene: &Snapshot, node: u32) -> Option<u32> {
    let is_button = |id: &u32| {
        let item = scene.item(*id);
        item.is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::Button))
    };
    std::iter::successors(scene.parent(node), |&id| scene.parent(id)).find(is_button)
}

#[cfg(feature = "provider-images")]
type Measure = Box<dyn Fn(&Snapshot, &[ImageNodeRow], (f32, f32))>;

/// Only the parts of a drawing that belong to a revision.
#[derive(Default)]
pub struct Drawings {
    pub(crate) symbols: HashMap<u32, Symbol>,
    /// The colour rows of each `svg` and its parts, with their parents, in document order.
    pub(crate) vectors: HashMap<u32, Vec<(VectorNodeRow, Option<u32>)>>,
}

pub struct Artwork {
    #[cfg(feature = "provider-images")]
    measure: Option<Measure>,
    pub(crate) artist: RefCell<Box<dyn Artist>>,
    /// The rows last read, and the engine's turn then.
    images: Vec<ImageNodeRow>,
    rows: Vec<VectorNodeRow>,
    turn: u64,
    pub(crate) drawings: Drawings,
    /// What the engine has been told of each image and generation.
    told: HashMap<(u32, u32), (String, Option<Size>)>,
    /// The frame's pixels in a layout pixel, across and down.
    scale: (f32, f32),
    /// The pictures near the view that have no pixels, and whether they are in it. The page asks
    /// for them each time.
    pub(super) near: HashMap<String, bool>,
}

impl Artwork {
    fn new(artist: Box<dyn Artist>, scale: (f32, f32)) -> Self {
        Self {
            artist: RefCell::new(artist),
            #[cfg(feature = "provider-images")]
            measure: None,
            images: Vec::new(),
            rows: Vec::new(),
            turn: 0,
            drawings: Drawings::default(),
            told: HashMap::new(),
            scale,
            near: HashMap::new(),
        }
    }

    fn follow(
        &mut self,
        scene: &Snapshot,
        images: Vec<ImageNodeRow>,
        rows: Vec<VectorNodeRow>,
        side: impl Fn(u32) -> f32,
        axis: impl Fn(u32) -> CaptionAxis,
    ) {
        let symbol = |row: &ImageNodeRow| Symbol {
            side: side(row.node),
            tint: row.tint,
            role: row.tint_role,
            caption: button_over(scene, row.node).map(&axis),
        };
        self.drawings.symbols = images
            .iter()
            .filter(|row| row.kind == 2)
            .map(|row| (row.node, symbol(row)))
            .collect();
        #[cfg(feature = "provider-images")]
        if let Some(measure) = &self.measure {
            measure(scene, &images, self.scale);
        }
        self.images = images;
        self.drawings.vectors.clear();
        for row in &rows {
            let root = std::iter::successors(Some(row.node), |&id| scene.parent(id)).find(|&id| {
                scene
                    .item(id)
                    .is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::Svg))
            });
            if let Some(root) = root {
                let part = (row.clone(), scene.parent(row.node));
                self.drawings.vectors.entry(root).or_default().push(part);
            }
        }
        for (&root, rows) in &mut self.drawings.vectors {
            rows.sort_by_key(|(row, _)| row.node != root);
        }
        self.rows = rows;
        let live = |&(node, generation): &(u32, u32), _: &mut _| {
            scene
                .item(node)
                .is_some_and(|i| i.node.generation == generation)
        };
        self.told.retain(live);
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Draw this app's symbols and vectors with `artist`, and tell its images what loaded.
    /// `scale` is the frame's pixels in a layout pixel.
    pub fn artwork_with(
        &mut self,
        artist: Box<dyn Artist>,
        scale: (f32, f32),
    ) -> Result<(), String> {
        self.artwork = Some(Box::new(Artwork::new(artist, scale)));
        self.follow_artwork()?;
        self.stale = true;
        self.settle()
    }

    /// A decoder can need the current boxes even when the page already has pixels.
    #[cfg(feature = "provider-images")]
    pub fn measure_pictures(&mut self, measure: Measure) {
        if let Some(artwork) = self.artwork.as_deref_mut() {
            measure(&self.snapshot, &artwork.images, artwork.scale);
            artwork.measure = Some(measure);
        }
    }

    /// A change of density alone gives no new layout to measure.
    #[cfg(feature = "provider-images")]
    pub fn remeasure_pictures(&mut self) {
        if let Some(artwork) = self.artwork.as_deref() {
            if let Some(measure) = &artwork.measure {
                measure(&self.snapshot, &artwork.images, artwork.scale);
                self.refresh();
            }
        }
    }

    /// The window moved to a display of another density.
    pub fn artwork_scale(&mut self, scale: (f32, f32)) {
        if let Some(artwork) = self.artwork.as_deref_mut() {
            artwork.scale = scale;
        }
    }

    /// Tell the artist where the page has each picture without pixels, so that it decodes those
    /// near the view, for their boxes, before they scroll in.
    pub(super) fn expect_pictures(&mut self) {
        let Some(mut artwork) = self.artwork.take() else {
            return;
        };
        artwork.near.clear();
        for row in artwork.images.iter().filter(|row| row.kind != 2) {
            let given = self.given.get(&row.source);
            if given.is_some_and(|picture| !picture.pixels.is_empty()) {
                continue;
            }
            let Some(near) = self.near(row.node, artwork.scale) else {
                continue;
            };
            artwork.artist.get_mut().expects(&row.source, near);
            if let Near::Soon(place) | Near::Now(place) = near {
                if place.size.0 > 0 && place.size.1 > 0 {
                    let now = matches!(near, Near::Now(_));
                    *artwork.near.entry(row.source.clone()).or_default() |= now;
                }
            }
        }
        self.artwork = Some(artwork);
    }

    fn near(&self, node: u32, scale: (f32, f32)) -> Option<Near> {
        let item = self.snapshot.item(node)?.node;
        let (mut x, mut y) = (0., 0.);
        // A dialog, a menu, a sticky or a moving box and an icon of the system show elsewhere
        // than the layout has them.
        let mut elsewhere = false;
        let mut at = Some(node);
        while let Some(id) = at {
            let node = self.snapshot.item(id)?.node;
            (x, y) = (x + node.x, y + node.y);
            elsewhere |= self.companion.node(id).is_some_and(|meta| {
                meta.sticky
                    || meta.motion.is_some()
                    || meta.popover.is_some()
                    || meta.semantic_tag.as_deref() == Some("dialog")
            });
            #[cfg(feature = "status-item")]
            {
                elsewhere |= self
                    .statuses()
                    .iter()
                    .any(|status| status.button.node == id);
            }
            at = self.snapshot.parent(id);
            if let Some(scroller) = at {
                let above = self.snapshot.item(scroller)?.node;
                if above.flags & flag::SCROLLS != 0 {
                    #[cfg(feature = "pointing")]
                    {
                        x -= self.offset_across(scroller);
                    }
                    y -= self.offset(scroller);
                }
            }
        }
        let paint = self.snapshot.row::<exact_scene::Paint>(node);
        let edges = paint.map_or([0.; 4], |(p, _)| [p.top, p.right, p.bottom, p.left]);
        let rect = Rect::snap(x, y, item.width, item.height).inset(edges.map(|n| n.round() as i32));
        let place = Place {
            size: (rect.w, rect.h),
            fit: self.companion.node(node).map_or(0, |m| m.object_fit),
            scale,
        };
        // Whether the box is within so many views of the view.
        let within = |views: f32| {
            let side = |from: f32, side: f32, view: u32| {
                let view = view as f32;
                from < (1. + views) * view && from + side > -views * view
            };
            side(x, item.width, self.size.0) && side(y, item.height, self.size.1)
        };
        Some(if elsewhere || within(0.) {
            Near::Now(place)
        } else if within(1.) {
            Near::Soon(place)
        } else {
            Near::Far
        })
    }

    /// The images of the applied revision.
    #[cfg(feature = "drawn-elsewhere")]
    pub fn images(&self) -> &[ImageNodeRow] {
        self.artwork.as_deref().map_or(&[], |all| &all.images)
    }

    /// Read the applied revision's images and drawings.
    pub(super) fn follow_artwork(&mut self) -> Result<(), String> {
        if let Some(artwork) = self.artwork.as_deref_mut() {
            artwork.turn = self.engine.next_turn_index();
            let (images, rows) = self.engine.image_and_vector_rows()?;
            let side = |node| self.engine.font_size(node).unwrap_or(16.);
            let axis = |button| self.engine.caption_axis(button).unwrap_or_default();
            artwork.follow(&self.snapshot, images, rows, side, axis);
        }
        Ok(())
    }

    /// A change of a drawing's paint, a symbol's size or a button's `gap` alone can
    /// publish no revision of the scene. Read them again after a turn that published none.
    pub(super) fn repaint_artwork(&mut self) -> Result<(), String> {
        let turn = self.engine.next_turn_index();
        let Some(artwork) = self.artwork.as_deref_mut() else {
            return Ok(());
        };
        let empty = artwork.rows.is_empty() && artwork.drawings.symbols.is_empty();
        if std::mem::replace(&mut artwork.turn, turn) == turn || empty {
            return Ok(());
        }
        let (images, rows) = self.engine.image_and_vector_rows()?;
        let same = |(&id, symbol): (&u32, &Symbol)| {
            let axis = |button| self.engine.caption_axis(button);
            let axis = button_over(&self.snapshot, id).and_then(axis);
            let side = self.engine.font_size(id);
            side.is_none_or(|side| side == symbol.side)
                && axis.is_none_or(|axis| Some(axis) == symbol.caption)
        };
        if images != artwork.images
            || rows != artwork.rows
            || !artwork.drawings.symbols.iter().all(same)
        {
            self.follow_artwork()?;
            self.stale = true;
        }
        Ok(())
    }

    /// Give the engine each natural size it does not have, and each image's `load` or
    /// `error` once for a source. Returns whether the engine has something to run.
    pub(super) fn report_artwork(&mut self) -> Result<bool, String> {
        // A size or a result names the revision on screen.
        if self.unshown.is_some() || self.awaiting_display {
            return Ok(false);
        }
        let Some(artwork) = self.artwork.as_deref_mut() else {
            return Ok(false);
        };
        let header = self.snapshot.header;
        let mut sizes = Vec::new();
        let mut results = Vec::new();
        for row in &artwork.images {
            let Some(item) = self.snapshot.item(row.node) else {
                continue;
            };
            // Posters share the decoder, but only an image has a natural size and load events.
            #[cfg(feature = "video-feed")]
            if Kind::of(item.node.kind) == Some(Kind::Video) {
                continue;
            }
            let generation = item.node.generation;
            let outcome = match artwork.drawings.symbols.get(&row.node) {
                Some(symbol) if symbol.caption.is_some() => None,
                Some(symbol) => Some(Ok((symbol.side, symbol.side))),
                None => artwork.artist.get_mut().outcome(&row.source),
            };
            let Some(outcome) = outcome else {
                continue;
            };
            let size = outcome.as_ref().ok().copied();
            let told = artwork.told.get(&(row.node, generation));
            let same = told.is_some_and(|(source, _)| *source == row.source);
            if same && told.is_some_and(|(_, told)| *told == size) {
                continue;
            }
            if let Some((width, height)) = size {
                sizes.push(ImageSize {
                    node: row.node,
                    generation,
                    session: header.session,
                    revision: header.revision,
                    source: row.source.clone(),
                    width,
                    height,
                });
            }
            results.push((row.clone(), generation, outcome, same));
        }
        if results.is_empty() {
            return Ok(false);
        }
        match self.engine.image_sizes(&sizes) {
            Verdict::Accepted | Verdict::Idle => (),
            // The scene moved on. The next frame asks again.
            Verdict::Dropped => return Ok(false),
            verdict => return Err(format!("could not measure images: {verdict:?}")),
        }
        for (row, generation, outcome, same) in results {
            let size = outcome.as_ref().ok().copied();
            if !same {
                let result = outcome
                    .as_ref()
                    .map(|size| *size)
                    .map_err(|reason| &**reason);
                self.engine
                    .terminal_image_result(&row, generation, result)?;
            }
            let artwork = self.artwork.as_deref_mut().unwrap();
            artwork
                .told
                .insert((row.node, generation), (row.source, size));
        }
        Ok(true)
    }
}
