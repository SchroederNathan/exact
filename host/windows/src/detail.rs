//! Where the page draws each picture, which says when a picture decodes and into how many pixels
//! (LLP 1271.003 D1).
use display::frame::Place;
#[cfg(feature = "artwork")]
use display::host::artwork::Near;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The boxes of one picture, at most one for each `object-fit`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Boxes(Vec<Place>);

impl Boxes {
    /// The pixels that the largest box takes of a picture of this size.
    pub(crate) fn needs(&self, natural: (u32, u32)) -> (u32, u32) {
        self.needs_less(natural, 0)
    }

    /// The same for boxes that many layout pixels smaller on each side.
    fn needs_less(&self, natural: (u32, u32), by: i32) -> (u32, u32) {
        let needs = self.0.iter().map(|place| {
            let (w, h) = place.size;
            let size = ((w - by).max(1), (h - by).max(1));
            Place { size, ..*place }.needs(natural)
        });
        needs.fold((1, 1), |a, b| (a.0.max(b.0), a.1.max(b.1)))
    }

    fn add(&mut self, place: Place) {
        let Some(old) = self.0.iter_mut().find(|old| old.fit == place.fit) else {
            return self.0.push(place);
        };
        let (size, scale) = (place.size, place.scale);
        old.size = (old.size.0.max(size.0), old.size.1.max(size.1));
        old.scale = (old.scale.0.max(scale.0), old.scale.1.max(scale.1));
    }
}

/// What to decode a picture for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cover {
    /// Nothing tells its box.
    Unknown,
    /// The page does not need its pixels yet.
    Later,
    Boxes(Boxes),
}

/// When to ask for more pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Limit {
    /// The most pixels the built-in reader can return.
    Pixels((u32, u32)),
    /// The largest box covered by the provider's request and returned raster.
    #[cfg(feature = "provider-images")]
    Covered((u32, u32)),
}

/// What the page has of a picture that can have more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    pub pixels: (u32, u32),
    /// The size of its file.
    pub natural: (u32, u32),
    pub limit: Limit,
}

impl Held {
    const NONE: (u32, u32) = (0, 0);
}

#[derive(Default)]
struct Drawn {
    boxes: Boxes,
    #[cfg(feature = "provider-images")]
    target: (u32, u32),
    /// The page has it far from the view.
    far: bool,
    /// A box of it waits for the size of the file. What is decoded before covers only the others.
    sizeless: bool,
    /// A box of it is in the view.
    now: bool,
    held: Option<Held>,
    /// The page has been woken to ask for more.
    woken: bool,
}

impl Drawn {
    fn wants(&self) -> bool {
        self.held.is_some_and(|held| {
            let most = match held.limit {
                Limit::Pixels(most) => most,
                #[cfg(feature = "provider-images")]
                Limit::Covered((w, h)) => {
                    return w < self.target.0.min(held.natural.0)
                        || h < self.target.1.min(held.natural.1);
                }
            };
            // A box is a pixel wider or narrower with the place that it scrolls to.
            let (w, h) = self.boxes.needs_less(held.natural, 1);
            let less = |has: u32, needs: u32, most: u32| has < needs.min(most);
            !self.boxes.0.is_empty()
                && (less(held.pixels.0, w, most.0) || less(held.pixels.1, h, most.1))
        })
    }
}

#[derive(Clone, Default)]
pub(crate) struct Detail {
    drawn: Arc<Mutex<HashMap<String, Drawn>>>,
    /// The pixels of the window in a layout pixel, if a page tells where it draws its pictures.
    pub scale: Option<(f32, f32)>,
    #[cfg(all(windows, feature = "uniform"))]
    pub files: crate::uniform::Files,
}

impl Detail {
    /// For a page of this size in layout pixels that tells where it draws its pictures.
    #[cfg(any(feature = "artwork", test))]
    pub(crate) fn told(size: (u32, u32), pixels: (u32, u32)) -> Self {
        Self {
            scale: Some(display::frame::Grid::new(size, pixels).scale()),
            ..Self::default()
        }
    }

    #[cfg(any(feature = "artwork", test))]
    fn with<T>(&self, source: &str, change: impl FnOnce(&mut Drawn) -> T) -> T {
        let mut all = self.drawn.lock().unwrap();
        if !all.contains_key(source) {
            all.insert(source.to_owned(), Drawn::default());
        }
        change(all.get_mut(source).unwrap())
    }

    /// The page draws `source` here. Whether the page has to be woken to ask for more pixels.
    #[cfg(any(feature = "artwork", test))]
    pub(crate) fn drawn(&self, source: &str, place: Place) -> bool {
        self.with(source, |drawn| {
            drawn.boxes.add(place);
            drawn.wants() && !std::mem::replace(&mut drawn.woken, true)
        })
    }

    #[cfg(feature = "artwork")]
    pub(crate) fn expects(&self, source: &str, near: Near) {
        self.with(source, |drawn| match near {
            Near::Soon(place) | Near::Now(place) if place.size.0 > 0 && place.size.1 > 0 => {
                drawn.boxes.add(place);
                drawn.now |= matches!(near, Near::Now(_));
            }
            Near::Far => drawn.far = true,
            _ => drawn.sizeless = true,
        });
    }

    /// Forget all but these sources, which are in order.
    #[cfg(feature = "artwork")]
    pub(crate) fn keeps(&self, sources: &[&str], left: bool) {
        let mut all = self.drawn.lock().unwrap();
        if left || all.len() > sources.len() {
            all.retain(|source, _| sources.binary_search(&source.as_str()).is_ok());
        }
    }

    #[cfg(feature = "provider-images")]
    pub(crate) fn measure(
        &self,
        art: &crate::Artwork,
        scene: &exact_scene::Snapshot,
        images: &[exact_core_engine::ImageNodeRow],
        (x, y): (f32, f32),
    ) {
        use exact_linux_api::providers::Saved;
        let Some(decoders) = &art.decoders else {
            return;
        };
        let eligible = images.iter().filter(|row| {
            let source = row.source.as_str();
            art.pictures.contains_key(source)
                || exact_linux_api::read_url(source)
                || source.starts_with(exact_linux_api::SOURCE_PICTURE)
                || crate::own_pictures::picked(source)
                || Saved::owner(source).is_some_and(|name| decoders.0.contains_key(name))
        });
        let mut all = self.drawn.lock().unwrap();
        // Share the largest box in this layout, without carrying either axis
        // over from a different display.
        for row in eligible.clone() {
            if let Some(drawn) = all.get_mut(&row.source) {
                drawn.target = (0, 0);
            } else {
                all.insert(row.source.clone(), Drawn::default());
            }
        }
        for row in eligible {
            let Some(item) = scene.item(row.node) else {
                continue;
            };
            let size = match row.fit {
                4 => (u32::MAX, u32::MAX),
                _ => (
                    (item.node.width * x).round() as u32,
                    (item.node.height * y).round() as u32,
                ),
            };
            let target = &mut all.get_mut(&row.source).unwrap().target;
            *target = (target.0.max(size.0), target.1.max(size.1));
        }
    }

    #[cfg(all(test, feature = "provider-images"))]
    pub(crate) fn request(&self, source: &str, target: (u32, u32)) {
        self.with(source, |drawn| drawn.target = target)
    }

    #[cfg(feature = "provider-images")]
    pub(crate) fn target(&self, source: &str) -> Option<(u32, u32)> {
        self.drawn
            .lock()
            .unwrap()
            .get(source)
            .map(|drawn| drawn.target)
    }

    /// What to decode for. A picture of the package that no box was told of is whole. So is one
    /// that the first frame shows both in a box of its own size and in another.
    pub(crate) fn cover(&self, source: &str, packaged: bool) -> Cover {
        let all = self.drawn.lock().unwrap();
        match all.get(source) {
            Some(drawn) if drawn.sizeless && drawn.held.is_none() => {
                if packaged && !drawn.boxes.0.is_empty() {
                    Cover::Unknown
                } else {
                    Cover::Later
                }
            }
            Some(drawn) if !drawn.boxes.0.is_empty() => Cover::Boxes(drawn.boxes.clone()),
            Some(drawn) if drawn.far => Cover::Later,
            _ if self.scale.is_some() && !packaged => Cover::Later,
            _ => Cover::Unknown,
        }
    }

    /// Whether the page can wait for a picture of the package: no frame needs it yet, or the
    /// page has a smaller one.
    #[cfg(feature = "artwork")]
    pub(crate) fn can_wait(&self, source: &str) -> bool {
        self.drawn.lock().unwrap().get(source).is_some_and(|drawn| {
            let empty = drawn.held.is_none_or(|held| held.pixels == Held::NONE);
            !drawn.boxes.0.is_empty() && !(drawn.now && empty)
        })
    }

    /// Whether the page holds a picture of `source` that is too small for its box.
    pub(crate) fn wants(&self, source: &str) -> bool {
        let all = self.drawn.lock().unwrap();
        all.get(source).is_some_and(Drawn::wants)
    }

    #[cfg(feature = "provider-images")]
    pub(crate) fn has_thumbnail(&self, source: &str) -> bool {
        let all = self.drawn.lock().unwrap();
        all.get(source)
            .and_then(|drawn| drawn.held)
            .is_some_and(|held| held.pixels != Held::NONE)
    }

    /// Whether the page holds a picture of `source` without pixels.
    #[cfg(feature = "own-pictures")]
    pub(crate) fn empty(&self, source: &str) -> bool {
        let all = self.drawn.lock().unwrap();
        let held = all.get(source).and_then(|drawn| drawn.held);
        held.is_some_and(|held| held.pixels == Held::NONE)
    }

    /// No page draws `source` again.
    pub(crate) fn forget(&self, source: &str) {
        self.drawn.lock().unwrap().remove(source);
    }

    /// The page takes a picture of `source`.
    pub(crate) fn gives(&self, source: &str, shown: &crate::picture::Shown) {
        self.holds(source, shown.held());
        #[cfg(all(windows, feature = "uniform"))]
        if let Some(file) = &shown.file {
            self.files.give(source, file);
        }
    }

    /// The page now holds these pixels of `source`. `None` for all that it can get.
    pub(crate) fn holds(&self, source: &str, held: Option<Held>) {
        let mut all = self.drawn.lock().unwrap();
        if held.is_some() {
            let drawn = all.entry(source.to_owned()).or_default();
            (drawn.held, drawn.woken) = (held, false);
        } else if let Some(drawn) = all.get_mut(source) {
            drawn.held = None;
        }
    }
}

#[cfg(all(test, feature = "artwork"))]
mod tests {
    use super::*;

    const NATURAL: (u32, u32) = (900, 1200);

    fn place(w: i32, h: i32, fit: u32, scale: f32) -> Place {
        Place {
            size: (w, h),
            fit,
            scale: (scale, scale),
        }
    }

    fn told() -> Detail {
        Detail::told((1, 1), (1, 1))
    }

    fn held(pixels: (u32, u32)) -> Option<Held> {
        Some(Held {
            pixels,
            natural: NATURAL,
            limit: Limit::Pixels(NATURAL),
        })
    }

    fn target(detail: &Detail, natural: (u32, u32)) -> (u32, u32) {
        match detail.cover("a", false) {
            Cover::Boxes(boxes) => boxes.needs(natural),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_picture_waits_far_away_and_then_has_the_pixels_of_its_box() {
        let detail = told();
        assert_eq!(detail.cover("a", false), Cover::Later);
        assert_eq!(detail.cover("a", true), Cover::Unknown);
        detail.expects("a", Near::Far);
        assert_eq!(detail.cover("a", true), Cover::Later);
        detail.holds("a", held((0, 0)));
        assert!(!detail.wants("a"));

        detail.expects("a", Near::Soon(place(232, 309, 3, 1.)));
        assert!(detail.wants("a") && detail.can_wait("a"));
        assert_eq!(target(&detail, NATURAL), (232, 309));
        assert_eq!(target(&detail, (100, 80)), (100, 80), "it has no more");
        detail.expects("a", Near::Now(place(232, 309, 3, 1.)));
        assert!(!detail.can_wait("a"));
        detail.holds("a", held((232, 309)));
        assert!(!detail.drawn("a", place(232, 309, 3, 1.)));
        // The same box, a pixel wider where it now is.
        assert!(!detail.drawn("a", place(233, 310, 3, 1.)));

        // A box that grows asks once.
        assert!(detail.drawn("a", place(240, 320, 3, 1.)));
        assert!(!detail.drawn("a", place(244, 325, 3, 1.)));
        assert!(detail.can_wait("a"));
        assert_eq!(target(&detail, NATURAL), (244, 325));

        // Its file gives no more than this.
        let most = (240, 320);
        detail.holds(
            "a",
            held(most).map(|held| Held {
                limit: Limit::Pixels(most),
                ..held
            }),
        );
        assert!(!detail.wants("a"));
    }

    #[test]
    fn the_first_pixels_are_for_all_boxes_once_the_file_gave_them_a_size() {
        let detail = told();
        detail.expects("a", Near::Now(place(0, 0, 0, 1.)));
        detail.expects("a", Near::Now(place(30, 30, 2, 1.)));
        assert_eq!(detail.cover("a", false), Cover::Later);
        assert_eq!(detail.cover("a", true), Cover::Unknown);
        detail.holds("a", held((0, 0)));
        detail.expects("a", Near::Now(place(90, 120, 0, 1.)));
        assert_eq!(target(&detail, NATURAL), (90, 120));
    }

    #[test]
    fn a_picture_that_left_starts_anew() {
        let detail = told();
        for source in ["a", "b", "c"] {
            detail.expects(source, Near::Now(place(30, 30, 0, 1.)));
        }
        detail.keeps(&["a", "b", "c"], false);
        detail.holds("b", held((30, 30)));
        detail.keeps(&["a", "c"], false);
        detail.keeps(&["a", "b", "c"], false);
        assert_eq!(detail.cover("b", true), Cover::Unknown);
        assert!(!detail.wants("b"));
        assert_eq!(target(&detail, NATURAL), (30, 30));
        detail.keeps(&["b", "c"], true);
        assert_eq!(detail.cover("a", true), Cover::Unknown);
    }

    #[test]
    fn each_fit_takes_the_pixels_that_it_draws() {
        let needs = |fit, scale| place(300, 100, fit, scale).needs(NATURAL);
        assert_eq!(needs(0, 1.), (300, 100), "fill");
        assert_eq!(needs(2, 1.), (75, 100), "contain");
        assert_eq!(needs(3, 1.), (300, 400), "cover");
        assert_eq!(needs(3, 1.5), (450, 600));
        assert_eq!(needs(4, 1.), NATURAL, "none");
        assert_eq!(needs(5, 1.), (75, 100), "scale-down");
        assert_eq!(place(3000, 90, 0, 1.).needs(NATURAL), (900, 90));
    }
}
