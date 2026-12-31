//! What a window shows, as tiles.
use crate::{
    Memory,
    gpu::{Gpu, Targets},
};
use exact_gpu_device::{Handle, Size, TextureView};
use exact_uniform::{
    Encoded, Kept, Layer, Live, Look, Place, QuickMap, QuickSet, RasterKey, Sheet, State, Tiles,
    Workers, uncover,
};
use std::{collections::VecDeque, mem, path::PathBuf};

/// How many textures a surface keeps to draw other tiles into, as many as a fast scroll needs.
const IDLE: usize = 4;
/// After how many refreshes nothing reads a texture that the window no longer shows.
const READ: u64 = 4;
/// After how many bytes of pictures a refresh leaves the others for the next.
const GIVEN: usize = 4 << 20;
/// A clip that cuts nothing.
const EVERYWHERE: [i32; 4] = [-(1 << 24), -(1 << 24), 1 << 24, 1 << 24];

/// What to show of a surface.
#[derive(Clone, Copy)]
pub struct Sight {
    /// Its number.
    pub of: u32,
    /// In device pixels.
    pub size: Size,
    /// Where the left top of what shows is in the surface's page.
    pub corner: [i32; 2],
    pub ground: Option<[u8; 3]>,
    /// Whether the window shows it now, or may soon. For what shows, a refresh waits until it is drawn.
    pub shows: bool,
    /// Whether one tile has all of what shows. Two that meet have a line between them when they are
    /// turned or scaled.
    pub whole: bool,
}

/// Gives textures to tiles of which one has all that shows.
struct Whole<F>(F);

impl<F: FnMut([u32; 2]) -> Handle<TextureView>> exact_uniform::Memory for Whole<F> {
    const TAKEN: bool = false;
    const TILES: i32 = 1;
    const AHEAD: i32 = 1;

    fn target(&mut self, size: [u32; 2]) -> Handle<TextureView> {
        self.0(size)
    }
}

/// The tiles of a page, of a dialog over it, or of a box that moves in one of them.
struct Surface {
    tiles: Tiles,
    live: Live,
    /// The states that elements are in.
    states: Vec<(State, u32)>,
    asked: QuickSet<RasterKey>,
    scrolled: QuickMap<u32, [i32; 2]>,
    /// The plans whose frames the GPU has not done, the oldest first, each with the frame's number.
    flying: VecDeque<(u64, u64)>,
    layers: Vec<Layer>,
    /// Textures that nothing shows, the oldest last, each with its size and the refresh that left it.
    idle: VecDeque<(u32, [u32; 2], u64)>,
    refreshes: u64,
}

impl Surface {
    /// Whether the GPU or a worker still makes something for it.
    fn busy(&self) -> bool {
        !self.flying.is_empty() || !self.asked.is_empty()
    }

    /// Whether a plan would change nothing.
    fn rests(&self, sight: &Sight) -> bool {
        let scrolled = |node: u32| self.scrolled.get(&node).copied().unwrap_or_default();
        !self.busy() && self.tiles.rests(sight.size, sight.ground, scrolled)
    }

    fn complete(&mut self, done: u64) {
        while let Some((plan, _)) = self.flying.pop_front_if(|(_, by)| *by <= done) {
            self.tiles.done(plan);
        }
    }

    /// Plans once, and gives the GPU what that has to draw. Whether that is on the screen, and whether
    /// there is more to do. `free` gets the textures that nothing shows or draws into again.
    fn plan<P: Encoded>(
        &mut self,
        (gpu, workers): (&mut Gpu, &mut Workers<P>),
        sight: &Sight,
        (gone, free): (&mut Vec<u32>, &mut Vec<u32>),
    ) -> (bool, bool) {
        self.complete(gpu.done());
        if let Some(frame) = gpu.used() {
            self.tiles.reuse(frame);
        }
        let mut into = Targets::default();
        let (idle, now, scrolled) = (&mut self.idle, self.refreshes, &self.scrolled);
        let scrolled = |node: u32| scrolled.get(&node).copied().unwrap_or_default();
        let mut target = |sides: [u32; 2]| {
            let ready = |(_, of, since): &_| *of == sides && since + READ <= now;
            if let Some(at) = idle.iter().rposition(ready) {
                let (at, ..) = idle.remove(at).expect("an idle texture");
                gone.push(at);
                into.all.push((at, sides));
                return Handle::new(at, 1);
            }
            let at = gpu.texture();
            into.all.push((at, sides));
            into.new.push(at);
            Handle::new(at, 1)
        };
        let Sight { size, ground, .. } = *sight;
        let mut plan = match sight.whole {
            true => (self.tiles).plan(size, ground, scrolled, &mut Whole(target)),
            false => self.tiles.plan(size, ground, scrolled, &mut target),
        };
        if let Some((number, frame)) = plan.frame.take() {
            self.flying.push_back((number, gpu.give(frame, into)));
        }
        for view in &plan.free {
            match gpu.drawn.get(&view.index) {
                // The window reads the copy, and never the texture.
                Some(Memory::Copied(size, _)) => {
                    self.idle
                        .push_front((view.index, *size, now.saturating_sub(READ)));
                    gpu.drawn.remove(&view.index);
                    gone.push(view.index);
                }
                Some(memory) => self.idle.push_front((view.index, memory.size(), now)),
                None => free.push(view.index),
            }
        }
        let extra = self.idle.split_off(self.idle.len().min(IDLE));
        free.extend(extra.into_iter().map(|(at, ..)| at));
        let there = plan.wanted.iter().filter(|key| workers.has(key));
        self.asked.extend(there);
        workers.ask(plan.wanted);
        self.layers = plan.layers;
        uncover(&mut self.layers);
        (plan.urgent, plan.busy || plan.late)
    }
}

pub struct View<P> {
    gpu: Gpu,
    workers: Workers<Kept<P>>,
    surfaces: QuickMap<u32, Surface>,
    /// Surfaces that show nothing, for the next dialogs.
    spare: Vec<Surface>,
    /// The number of the next surface.
    next: u32,
    /// The textures that show other pixels, or none, since the window last asked.
    gone: Vec<u32>,
}

impl<P: Encoded> View<P> {
    /// Opens a view that keeps its compiled shaders in the file `cache`. `read` are the DRM modifiers of
    /// [`LayerMemory::FOURCC`] that the window reads.
    pub fn open(cache: PathBuf, read: Vec<u64>) -> Result<Self, String> {
        Ok(Self {
            gpu: Gpu::open(cache, read)?,
            workers: Workers::start(|| ()),
            surfaces: QuickMap::default(),
            spare: vec![],
            next: 0,
            gone: vec![],
        })
    }

    /// Whether a GPU draws the tiles, and not the processor. This waits until the device is open.
    pub fn has_gpu(&mut self) -> bool {
        self.gpu.real()
    }

    /// Adds a surface with tiles of its own, for the page, a dialog or a box that moves, and gives its number.
    pub fn surface(&mut self) -> u32 {
        let surface = self.spare.pop().unwrap_or_else(|| Surface {
            tiles: Tiles::new(self.gpu.renderer()),
            live: Live::default(),
            states: vec![],
            asked: QuickSet::default(),
            scrolled: QuickMap::default(),
            flying: VecDeque::new(),
            layers: vec![],
            idle: VecDeque::new(),
            refreshes: 0,
        });
        self.next += 1;
        self.surfaces.insert(self.next, surface);
        self.next
    }

    /// Lets go of what a surface shows until its next refresh.
    pub fn drop_tiles(&mut self, surface: u32) {
        let Some(surface) = self.surfaces.get_mut(&surface) else {
            return;
        };
        let used = !surface.layers.is_empty() || !surface.flying.is_empty();
        if !used && surface.idle.is_empty() {
            return;
        }
        self.gpu.finish();
        surface.complete(self.gpu.done());
        surface.layers.clear();
        let idle = surface.idle.drain(..).map(|(at, ..)| at);
        let tiles = surface.tiles.drop_tiles();
        let old = idle.chain(tiles.into_iter().map(|view| view.index));
        let old = old.collect();
        self.end(old);
    }

    /// Lets go of a surface and of what it shows.
    pub fn close(&mut self, surface: u32) {
        self.drop_tiles(surface);
        let Some(mut closed) = self.surfaces.remove(&surface) else {
            return;
        };
        closed.flying.clear();
        closed.scrolled.clear();
        closed.asked.clear();
        closed.live = Live::default();
        closed.states.clear();
        let tiles = closed.tiles.clear().into_iter().map(|view| view.index);
        let old = tiles.collect();
        self.end(old);
        self.spare.push(closed);
    }

    /// Shows a page in a surface from its next refresh on, with what is
    /// [played](Look::played).
    pub fn show(&mut self, surface: u32, sheet: Sheet<P>, played: &[Look]) -> Result<(), String> {
        for number in sheet.gone {
            self.workers.remove(number);
        }
        for (number, picture) in sheet.pictures {
            self.workers.insert(number, picture);
        }
        let Some(surface) = self.surfaces.get_mut(&surface) else {
            return Ok(());
        };
        let page = surface.live.take(sheet.page, &surface.states, played);
        surface.tiles.show(&page)
    }

    /// Takes the states that elements are in now, and what is played. Whether that changes the page of
    /// the surface.
    pub fn turn(
        &mut self,
        surface: u32,
        states: Vec<(State, u32)>,
        played: &[Look],
    ) -> Result<bool, String> {
        let Some(surface) = self.surfaces.get_mut(&surface) else {
            return Ok(false);
        };
        surface.states = states;
        let turned = surface.live.turn(&surface.states, played);
        let shown = turned.map(|page| surface.tiles.show(&page));
        shown.map_or(Ok(false), |shown| shown.map(|()| true))
    }

    /// Says how far, in device pixels, a scroller has moved its content right and down.
    pub fn scroll(&mut self, surface: u32, node: u32, by: [i32; 2]) {
        if let Some(surface) = self.surfaces.get_mut(&surface) {
            surface.scrolled.insert(node, by);
        }
    }

    /// Plans and draws one refresh of these surfaces. Whether to call this again for the next one, though
    /// nothing else changes. Fails when the GPU draws no more.
    pub fn refresh(&mut self, sights: &[Sight]) -> Result<bool, String> {
        self.workers.give(GIVEN, |key, pixels| {
            let asked = self.surfaces.values_mut();
            let mut asked = asked.filter_map(|it| it.asked.remove(&key).then_some(&mut it.tiles));
            let Some(first) = asked.next() else { return };
            asked.for_each(|tiles| tiles.give(key, pixels.clone()));
            first.give(key, pixels);
        });
        let (mut free, mut urgent, mut again) = (vec![], vec![], false);
        for sight in sights {
            let Some(surface) = self.surfaces.get_mut(&sight.of) else {
                continue;
            };
            surface.tiles.look_at(sight.corner);
            if surface.rests(sight) {
                continue;
            }
            surface.refreshes += 1;
            let with = (&mut self.gpu, &mut self.workers);
            let (waits, more) = surface.plan(with, sight, (&mut self.gone, &mut free));
            match waits && sight.shows {
                true => urgent.push(sight),
                false => again |= more || surface.busy(),
            }
        }
        if !urgent.is_empty() {
            // What the first plans drew shows from the second on.
            self.gpu.finish();
        }
        for sight in urgent {
            let surface = self.surfaces.get_mut(&sight.of).expect("a planned surface");
            let with = (&mut self.gpu, &mut self.workers);
            let (_, more) = surface.plan(with, sight, (&mut self.gone, &mut free));
            again |= more || surface.busy();
        }
        self.end(free);
        self.gpu.lost.take().map_or(Ok(again), Err)
    }

    fn end(&mut self, textures: Vec<u32>) {
        self.gpu.end(&textures);
        self.gone.extend(textures);
    }

    /// What the last refresh of a surface shows, the lowest first. A [`Layer::clip`] is in the page's
    /// pixels.
    pub fn layers(&self, surface: u32) -> &[Layer] {
        self.surfaces
            .get(&surface)
            .map_or(&[], |surface| &surface.layers)
    }

    /// The left, top, right and bottom of all that a surface's page shows, in device pixels.
    pub fn extent(&self, surface: u32) -> [i32; 4] {
        let surface = self.surfaces.get(&surface);
        surface.map_or([0; 4], |surface| surface.tiles.extent())
    }

    /// Where a surface has the boxes that surfaces of their own show, in the order of [`Layer::over`].
    pub fn places(&self, surface: u32) -> Vec<Place> {
        let surface = self.surfaces.get(&surface);
        surface.map_or(vec![], |surface| {
            let scrolled = |node: u32| surface.scrolled.get(&node).copied().unwrap_or_default();
            surface.tiles.places([0; 2], EVERYWHERE, scrolled)
        })
    }

    /// What to show of a tile's texture.
    pub fn memory(&self, view: Handle<TextureView>) -> Option<&Memory> {
        self.gpu.drawn.get(&view.index)
    }

    /// The textures that show other pixels, or none, since the last call.
    pub fn gone(&mut self) -> Vec<u32> {
        mem::take(&mut self.gone)
    }

    /// Lets go of what only the next scroll could use, once nothing was drawn for a while.
    pub fn rest(&mut self) {
        for surface in self.surfaces.values_mut().chain(&mut self.spare) {
            let frame = surface.tiles.forget();
            if !frame.commands.is_empty() {
                self.gpu.give(frame, Targets::default());
            }
        }
        let surfaces = self.surfaces.values_mut();
        let idle = surfaces.flat_map(|surface| surface.idle.drain(..));
        let idle = idle.map(|(at, ..)| at).collect();
        self.end(idle);
        self.gpu.calm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Memory, Picture};
    use exact_painted::{Clip, Drawing};
    use exact_scene::Paint;
    use exact_uniform::{Page, Pictures, Scheme, Shows, Tile, Vectors, lower};

    struct Never;

    impl Encoded for Never {
        fn decode(&self) -> Picture {
            unreachable!("a page without pictures")
        }
    }

    const SIZE: [u32; 2] = [200, 300];
    const GROUND: [u8; 3] = [255; 3];

    fn red(row: i32) -> u8 {
        row as u8 * 20
    }

    /// Rows of 100 pixels, each with a colour in its left half.
    fn rows() -> Page {
        let row = |at: i32| ((0., at as f32 * 100., 100., 100.), [red(at), 80, 200]);
        boxes((0..12).map(row))
    }

    fn boxes(boxes: impl Iterator<Item = ((f32, f32, f32, f32), [u8; 3])>) -> Page {
        let row = |(rectangle, [red, green, blue]): (_, [u8; 3])| Drawing {
            node: 1,
            rectangle,
            paint: Some(Paint {
                background_light: u32::from_be_bytes([red, green, blue, 255]),
                ..Paint::default()
            }),
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            font: None,
            heading: None,
            colour: None,
            roles: Default::default(),
            figure: None,
            drawn_by_role: None,
            unread: None,
            clip: Clip::Unclipped,
            within: None,
            faded: None,
        };
        let rows: Vec<_> = boxes.map(row).collect();
        let (pictures, vectors) = (Pictures::default(), Vectors::default());
        lower(&rows, &[], &pictures, &vectors, Scheme::Light, 1.).unwrap()
    }

    fn pixel(view: &View<Never>, tile: &Tile, [x, y]: [i32; 2]) -> [u8; 4] {
        let drawn = match tile.shows {
            Shows::Colour([red, green, blue]) => return [red, green, blue, 255],
            Shows::Drawn(drawn) => drawn,
        };
        let Some(Memory::Copied([width, _], pixels)) = view.memory(drawn) else {
            panic!("a tile without a copy");
        };
        let [left, top, ..] = tile.edges;
        let at = ((y - top) as u32 * width + (x - left) as u32) as usize * 4;
        pixels.as_ref()[at..at + 4].try_into().unwrap()
    }

    /// Checks each pixel that the view shows of the page from `top` on.
    fn check(view: &View<Never>, surface: u32, top: i32) {
        let mut seen = 0;
        for tile in view.layers(surface).iter().flat_map(|layer| &layer.tiles) {
            let [left, first, right, last] = tile.edges;
            for y in first.max(top)..last.min(top + SIZE[1] as i32) {
                for x in left..right {
                    let wanted = if x < 100 {
                        [red(y / 100), 80, 200]
                    } else {
                        GROUND
                    };
                    assert_eq!(pixel(view, tile, [x, y])[..3], wanted, "{x} {y}");
                    seen += u32::from(x < 100);
                }
            }
        }
        // The ground beside the rows needs no tile.
        assert_eq!(seen, 100 * SIZE[1]);
    }

    #[test]
    #[ignore = "requires Vulkan"]
    fn a_window_that_shares_no_memory_shows_copies() {
        let cache = std::env::temp_dir().join(format!("uniform-copies-{}", std::process::id()));
        let mut view = View::<Never>::open(cache.clone(), vec![]).unwrap();
        let [surface, moving] = [view.surface(), view.surface()];
        let sheet = |page| Sheet {
            page,
            pictures: vec![],
            gone: vec![],
        };
        view.show(surface, sheet(rows()), &[]).unwrap();
        let [green, blue] = [[0, 200, 0], [0, 0, 200]];
        let halves = [
            ((-30., 610., 60., 500.), green),
            ((10., 600., 20., 40.), blue),
        ];
        view.show(moving, sheet(boxes(halves.into_iter())), &[])
            .unwrap();
        let extent = view.extent(moving);
        assert_eq!(extent, [-30, 600, 30, 1110]);
        let [width, height] = SIZE;
        // Down and up again, so that textures are drawn into a second time.
        for top in [0, 90, 280, 510, 790, 900, 610, 300, 0] {
            let sight = Sight {
                of: surface,
                size: Size { width, height },
                corner: [0, top],
                ground: Some(GROUND),
                shows: true,
                whole: false,
            };
            // One that is longer than the page's own window, beside it.
            let whole = Sight {
                of: moving,
                size: Size {
                    width: 60,
                    height: 510,
                },
                corner: [-30, 600],
                ground: None,
                whole: true,
                ..sight
            };
            while view.refresh(&[sight, whole]).unwrap() {
                std::thread::yield_now();
            }
            check(&view, surface, top);
            let [layer] = view.layers(moving) else {
                panic!("other than one layer");
            };
            let [tile] = &layer.tiles[..] else {
                panic!("other than one tile");
            };
            assert_eq!(tile.edges, extent);
            let shown = [[-30, 600], [20, 620], [-1, 1109]].map(|at| pixel(&view, tile, at));
            let whole = |[red, green, blue]: [u8; 3]| [red, green, blue, 255];
            assert_eq!(shown, [[0; 4], whole(blue), whole(green)]);
            if top == 510 {
                view.drop_tiles(moving);
                assert!(view.layers(moving).is_empty());
            }
            view.gone();
        }
        view.rest();
        drop(view);
        let _ = std::fs::remove_file(cache);
    }
}
