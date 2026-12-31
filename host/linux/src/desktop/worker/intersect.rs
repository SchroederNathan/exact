//! Tells an element with an `intersect` action when it enters or leaves its viewport.
use super::{raster, scroll, Action, Backend, Surface, Target};
use exact_core_engine::{CoreEngine, ImageNodeRow, Intersection, Observer};
use std::collections::{HashMap, HashSet};

fn key(observer: &Observer) -> (u32, u32) {
    (observer.node, observer.generation)
}

/// Where an element is in its viewport. `page` is how far the window has scrolled its page.
/// `covers` tells whether an element that another page covers is out of its viewport.
fn find(
    surface: &Surface<'_>,
    observer: &Observer,
    page: [f32; 2],
    covers: bool,
) -> Option<Intersection> {
    let scene = surface.view.snapshot;
    let covered = |id| covers && surface.nav.covered(scene, id);
    let companion = surface.view.companion;
    let sticky = |id| companion.nodes.get(&id).is_some_and(|meta| meta.sticky);
    // A dialog stands over the page and does not scroll with it.
    let mut around = std::iter::successors(Some(observer.node), |&id| scene.parent(id));
    let over = around.any(|id| companion.modal_box(id));
    let [x, y] = if over { [0.; 2] } else { page };
    let (width, height) = surface.view.size;
    let window = [x, y, width as f32, height as f32];
    (surface.engine).intersection(scene, observer, window, covered, sticky)
}

/// A scroller by node and generation, or `None` for the page in its window.
type Scroller = Option<(u32, u32)>;

/// How far each scroller is across and down, or `None` if nobody can tell what it shows.
type Places = HashMap<Scroller, Option<[f32; 2]>>;

/// Where the scrollers of a window are, and which pictures that brings near the view.
#[derive(Clone, Default)]
pub(in crate::desktop) struct Moved {
    /// As the window told.
    told: Places,
    /// As they were at the last look.
    looked: Places,
    /// As they were at the last look at every picture, unless the next one has to be such.
    searched: Option<Places>,
    /// The scene of that look, and the rows of the pictures in it that could come near before the
    /// next one.
    scene: Option<(u64, u64)>,
    close: Vec<usize>,
    /// The last look was left out, as every close picture has its pixels.
    behind: bool,
}

/// How many windows a scroller moves until every picture is looked at again.
const SEARCH: f32 = 2.;

impl Moved {
    /// Whether a scroll went so far that other pictures can be near the view of `size`, or `None`
    /// for another action.
    pub fn hear(&mut self, action: &Action, size: (u32, u32)) -> Option<bool> {
        let key = |t: &Target| Some((t.node, t.generation));
        let (scroller, at) = match action {
            Action::Scrolled(t, at) => (key(t), *at),
            Action::Window(t, _) => (key(t), None),
            Action::Page(at) => (None, Some(*at)),
            // `Scrolled` tells where that is.
            Action::Scroll(..) => return Some(false),
            _ => return None,
        };
        self.told.insert(scroller, at);
        if at.is_none() {
            self.searched = None;
        }
        Some(at.is_none() || past(&self.told, &self.looked, scroller, size, scroll::QUARTER))
    }

    /// Tells `cache` which of the pictures `images` are near the view. All of them can have moved
    /// if a frame is `staged`.
    pub fn look(
        &mut self,
        cache: &mut raster::Cache,
        surface: &Surface<'_>,
        images: &[ImageNodeRow],
        page: [f32; 2],
        staged: bool,
    ) {
        let (scene, size) = (surface.view.snapshot, surface.view.size);
        let shown = Some((scene.header.session, scene.header.revision));
        let far = |searched: &Places| {
            let mut scrollers = self.told.keys();
            scrollers.any(|&s| past(&self.told, searched, s, size, SEARCH.into()))
        };
        if staged || self.scene != shown || self.searched.as_ref().is_none_or(far) {
            self.told.retain(|scroller, _| {
                scroller.is_none_or(|(node, generation)| {
                    let item = scene.item(node);
                    item.is_some_and(|item| item.node.generation == generation)
                })
            });
            let windows = raster::WINDOWS + SEARCH;
            let close = |&i: &usize| {
                images[i].kind != 2 && near(surface, &images[i], page, &self.told, windows)
            };
            self.close = (0..images.len()).filter(close).collect();
            self.searched = Some(self.told.clone());
            self.scene = shown;
        } else if !cache.lacks(scene, images, &self.close) {
            self.behind = true;
            return;
        }
        self.behind = false;
        self.looked.clone_from(&self.told);
        let near = |row: &ImageNodeRow, windows| near(surface, row, page, &self.told, windows);
        cache.look(scene, images, &self.close, near);
    }

    /// Makes up for a look that was left out, before a picture can take the room of another.
    pub fn catch_up(&mut self, cache: &mut raster::Cache, surface: &Surface<'_>, page: [f32; 2]) {
        if self.behind {
            let images = surface.media.map_or(&[][..], |media| &media.images);
            self.look(cache, surface, images, page, true);
        }
    }
}

/// Whether `scroller` is at least `windows` of `size` from where it was `then`.
fn past(now: &Places, then: &Places, scroller: Scroller, size: (u32, u32), windows: f64) -> bool {
    let at = |places: &Places| places.get(&scroller).copied().flatten().unwrap_or_default();
    let ([x, y], [left, top]) = (at(now), at(then));
    let far = |by: f32, size: u32| f64::from(by.abs()) >= windows * f64::from(size);
    far(x - left, size.0) || far(y - top, size.1)
}

/// Whether the picture of `row` can show soon: its box can get its size from the picture, shows
/// elsewhere than the layout has it, or is at most so many `windows` from what each viewport around
/// it shows. On a page that another one covers it counts as if nothing did, so that the page has its
/// pictures when it comes back. `page` is how far the window has scrolled its page, and `told` where
/// it has the scrollers.
pub(super) fn near(
    surface: &Surface<'_>,
    row: &ImageNodeRow,
    page: [f32; 2],
    told: &Places,
    windows: f32,
) -> bool {
    let (scene, companion) = (surface.view.snapshot, surface.view.companion);
    let item = scene.item(row.node).map(|item| item.node);
    let Some(item) = item.filter(|item| item.width > 0. && item.height > 0.) else {
        return true;
    };
    let elsewhere = |id| {
        companion.nodes.get(&id).is_some_and(|meta| {
            meta.sticky
                || meta.motion.is_some()
                || meta.popover.is_some()
                || companion.modal_box(id)
        }) || surface.nav.fixed.iter().any(|fixed| fixed.node == id)
    };
    if std::iter::successors(Some(row.node), |&id| scene.parent(id)).any(elsewhere) {
        return true;
    }
    let (width, height) = surface.view.size;
    let past = [windows * width as f32, windows * height as f32];
    let mut at = (item.node, item.generation);
    loop {
        let look = |by| find(surface, &Observer::near(at.0, at.1, past, by), page, false);
        let Some(mut found) = look([0.; 2]) else {
            return true;
        };
        let place = found.root.and_then(|_| told.get(&found.root).copied());
        if let (Some((node, _)), Some(Some([x, y]))) = (found.root, place) {
            let [across, down] = surface.engine.travelled(node).unwrap_or_default();
            let Some(there) = look([x - across as f32, y - down as f32]) else {
                return true;
            };
            found = there;
        }
        match found.root {
            Some(root) if found.inside || place == Some(None) => at = root,
            root => return root.is_none() && found.inside,
        }
    }
}

/// What each shown element was last told.
#[derive(Default)]
pub(in crate::desktop) struct Watch {
    /// Whether the app has such an action, read once.
    hears: Option<bool>,
    scene: Option<(u64, u64)>,
    observers: Vec<Observer>,
    told: HashMap<(u32, u32), Intersection>,
}

impl Watch {
    pub fn hears(&mut self, engine: &CoreEngine) -> bool {
        *self
            .hears
            .get_or_insert_with(|| engine.hears_intersections())
    }

    /// A handler can move or remove the next observer. If it changes the scene,
    /// measure the remaining elements when their new frame is on screen. `page` is how far the
    /// window has scrolled its page.
    pub fn report(
        &mut self,
        host: &mut impl Backend,
        active: u64,
        page: [f32; 2],
    ) -> Result<(), String> {
        let surface = host.surface();
        if !self.hears(surface.engine) {
            return Ok(());
        }
        let scene = surface.view.snapshot;
        let shown = Some((scene.header.session, scene.header.revision));
        if self.scene != shown {
            self.scene = shown;
            self.observers = surface.engine.intersection_observers(scene);
            let mounted: HashSet<_> = self.observers.iter().map(key).collect();
            self.told.retain(|told, _| mounted.contains(told));
        }
        for observer in &self.observers {
            let Some(now) = find(&host.surface(), observer, page, true) else {
                continue;
            };
            let same = |was: &Intersection| (was.root, was.inside) == (now.root, now.inside);
            if !self.told.get(&key(observer)).is_some_and(same) {
                let target = Target {
                    visit: active,
                    node: observer.node,
                    generation: observer.generation,
                };
                host.input(Action::Intersect(target, now))?;
                self.told.insert(key(observer), now);
                if host.stale() {
                    break;
                }
            }
        }
        Ok(())
    }
}
