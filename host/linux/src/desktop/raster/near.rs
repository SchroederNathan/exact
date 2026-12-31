//! The pictures of a window that wait as files until their boxes are near the view.
use super::*;

/// How many windows a picture near the view is at most from what each viewport around it shows. The
/// uniform renderer draws further ahead.
pub(in crate::desktop) const WINDOWS: f32 = if cfg!(feature = "uniform") { 2. } else { 1. };

impl State {
    /// Whether it is a file whose pixels are not made, as its box is far from the view.
    pub(super) fn waits(&self) -> bool {
        matches!(self, Self::Ready(Asset::Pixels(p)) if p.width == 0)
    }
}

impl Cache {
    /// The bytes of the files that it keeps.
    pub(super) fn kept(&self) -> usize {
        let kept = self.current.values().map(|state| match state {
            State::Ready(Asset::Pixels(p)) => p.file().map_or(0, |file| file.len()),
            _ => 0,
        });
        kept.sum()
    }

    /// A picture without pixels, whose box is far from the view.
    pub(super) fn later(
        &self,
        url: &str,
        serial: u64,
        file: Arc<Vec<u8>>,
        natural: (u32, u32),
    ) -> State {
        let larger = Larger {
            source: url.to_owned(),
            serial,
            cover: (0, 0),
            file: Some(file),
            events: self.events.clone(),
            // The window finds when it comes near.
            asked: true.into(),
        };
        let pixels = (0, 0, Vec::new());
        State::Ready(Asset::Pixels(Decoded::sized(pixels, natural, Some(larger))))
    }

    /// The bytes of pixels that its pictures hold.
    pub(super) fn held(&self) -> usize {
        let held = self.current.values().map(|state| match state {
            State::Ready(Asset::Pixels(p)) => p.bytes,
            _ => 0,
        });
        held.sum()
    }

    /// Makes room for `bytes` more of pixels. Pictures far from the view go back to their files, and
    /// then those without one are as if nothing had read them.
    pub(super) fn make_room(&mut self, bytes: usize) {
        let mut over = (self.held() + bytes).saturating_sub(HELD);
        if over == 0 {
            return;
        }
        let far = self.current.iter().filter_map(|(url, state)| match state {
            State::Ready(Asset::Pixels(p)) if p.larger.is_some() && !state.waits() => {
                (!self.nears(url)).then(|| (url.clone(), p.clone()))
            }
            _ => None,
        });
        let mut far = far.collect::<Vec<_>>();
        far.sort_by_key(|(_, p)| p.file().is_none());
        for (url, p) in far {
            if over == 0 {
                return;
            }
            over = over.saturating_sub(p.bytes);
            if let Some(file) = p.file() {
                let state = self.later(&url, 0, file.clone(), p.natural);
                self.current.insert(url, state);
            } else {
                self.small.remove(&url);
                self.current.remove(&url);
            }
        }
    }

    /// Takes the pictures whose boxes are near the view, from the `close` ones among `rows`. Only
    /// these get pixels, those in view first. `near` tells whether a box is at most so many windows
    /// away.
    pub fn look(
        &mut self,
        scene: &exact_scene::Snapshot,
        rows: &[ImageNodeRow],
        close: &[usize],
        near: impl Fn(&ImageNodeRow, f32) -> bool,
    ) {
        let mut found = HashSet::new();
        self.soon.clear();
        // The scene can have lost pictures since `close` was found.
        let close = close.iter().filter_map(|&i| Some((i, rows.get(i)?)));
        for (i, row) in close.filter(|(_, row)| row.kind != 2 && near(row, WINDOWS)) {
            self.soon.push(i);
            let source = self.opening.source(row);
            for source in [&*source, stand_in(scene, row)] {
                found.insert(raster_key(&self.opening.aliases, source).to_owned());
            }
        }
        self.soon.sort_by_cached_key(|&i| !near(&rows[i], 0.));
        self.near = Some(found);
    }

    /// Whether one of the `close` pictures among `rows`, or what stands in for it, has no pixels yet.
    pub fn lacks(
        &self,
        scene: &exact_scene::Snapshot,
        rows: &[ImageNodeRow],
        close: &[usize],
    ) -> bool {
        let mut close = close.iter().filter_map(|&i| rows.get(i));
        close.any(|row| match self.own(row) {
            None | Some(State::Pending(_)) => true,
            Some(state @ State::Ready(_)) => state.waits(),
            _ => {
                let stand_in = raster_key(&self.opening.aliases, stand_in(scene, row));
                self.current.get(stand_in).is_some_and(State::waits)
            }
        })
    }

    /// Whether a box of the picture `url` is near the view. The desktop shows an icon of the app,
    /// wherever its button is.
    pub fn nears(&self, url: &str) -> bool {
        let near = self.near.as_ref();
        url.starts_with(ICON) || near.is_none_or(|near| near.contains(url))
    }

    /// Loads the next pictures of the scene that waited for others, those near the view first.
    pub fn load(&mut self, http: &impl Http, scene: &exact_scene::Snapshot, rows: &[ImageNodeRow]) {
        self.load_soon(http, scene, rows, &mut None);
        // Those that are here come before more files.
        for url in self.small.keys().cloned().collect::<Vec<_>>() {
            self.start(http, &url, (0, 0), &mut None);
        }
        while self.pending < LOADS {
            let Some(row) = rows.get(self.next) else {
                return;
            };
            self.next += 1;
            if row.kind != 2 {
                self.ask(http, scene, row, &mut None);
            }
        }
    }

    pub(super) fn load_soon(
        &mut self,
        http: &impl Http,
        scene: &exact_scene::Snapshot,
        rows: &[ImageNodeRow],
        scratch: &mut Option<ImageSurface>,
    ) {
        let soon = std::mem::take(&mut self.soon);
        for row in soon.iter().filter_map(|&i| rows.get(i)) {
            self.ask(http, scene, row, scratch);
        }
        self.soon = soon;
    }
}
