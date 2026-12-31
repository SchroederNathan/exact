//! What a window shows, from one frame of the host to the next.
use crate::{
    Encoded, Sheet,
    blur::{Blur, Under},
    host::{Host, Level},
    tree::wait_for_refresh,
};
use exact_gpu_device::Size;
use exact_uniform::{
    Kept, Live, Look, Page, Pose, Quad, QuickMap, QuickSet, RasterKey, Shape, State, Workers,
};
use windows::Win32::Foundation::HWND;

/// After how many bytes of pictures a refresh leaves the others for the next.
const GIVEN: usize = 4 << 20;

/// A page: the one of the window, or that of a dialog or popover over it.
pub struct Part<P> {
    /// Names it from one update to the next.
    pub name: u32,
    /// What it shows from now on, if that changed.
    pub sheet: Option<Sheet<P>>,
    /// What of it is at the left top of the window, in device pixels.
    pub corner: [i32; 2],
    /// The colour behind it. Without one it shows what is behind it.
    pub ground: Option<[u8; 3]>,
    /// The box of the window that it shows in, if that is not all of it, given by its edges.
    pub within: Option<[i32; 4]>,
}

/// A box that a transform turns, scales or moves. It has a page of its own, which the page around it shows.
pub struct Turned<P> {
    pub node: u32,
    /// What it shows from now on, if that changed.
    pub sheet: Option<Sheet<P>>,
    /// How many pixels that page has for a CSS pixel, and how far it is moved right and down, in CSS pixels.
    pub scale: f32,
    pub by: [f32; 2],
    /// From where the scene has something of the box to where the page around it shows that, in CSS pixels.
    pub pose: Pose,
}

/// Pixels that the host drew for a box, given by its edges: each `0xAARRGGBB`, premultiplied.
pub struct Patch {
    pub edges: [i32; 4],
    pub pixels: Vec<u32>,
}

/// Pages, what the host draws over them, and the pages over that. The patches of one stay until others replace
/// them, or the window has another size.
pub struct Storey<P> {
    /// How it blurs all that is under it, if it does.
    pub blur: Option<Blur>,
    pub parts: Vec<Part<P>>,
    pub over: Vec<Patch>,
    pub raised: Vec<Part<P>>,
}

/// One frame of the host.
pub struct Update<P> {
    /// In device pixels.
    pub size: [u32; 2],
    /// The lowest first.
    pub storeys: Vec<Storey<P>>,
    /// The boxes that are turned, scaled or moved, and how many pixels of the display a CSS pixel has.
    pub turned: Vec<Turned<P>>,
    pub scale: f32,
    /// How far each scroller has moved its content right and down, in device pixels.
    pub scrolled: Vec<(u32, [i32; 2])>,
    /// The states that elements are in.
    pub states: Vec<(State, u32)>,
    /// What an animation or a transition shows of a node now, each [`Look::played`].
    pub played: Vec<Look>,
}

/// One level of the window, or a box that a level shows turned, scaled or moved.
pub(crate) struct Stage {
    pub level: Level,
    pub corner: [i32; 2],
    pub ground: Option<[u8; 3]>,
    pub within: Option<[i32; 4]>,
    /// How it blurs what is under it, which is then all that it shows, and what that was.
    pub blur: Option<Blur>,
    pub under: Option<Under>,
    /// The pictures that it waits for.
    pub asked: QuickSet<RasterKey>,
    /// The page of a part.
    pub live: Live,
    /// The page as it is shown, if it has turned boxes, and whether its renderer does not have it yet.
    pub page: Option<Page>,
    pub is_new: bool,
    /// Counts what its renderer shows otherwise.
    pub version: u64,
    /// As the fields of a [`Turned`]. The page of a level is at the scene's own places.
    pub by: [f32; 2],
    pub pose: Pose,
    /// How many of its pixels are for a CSS pixel.
    pub scale: f32,
}

impl Stage {
    pub fn new(level: Level) -> Self {
        Self {
            level,
            corner: [0; 2],
            ground: None,
            within: None,
            blur: None,
            under: None,
            asked: QuickSet::default(),
            live: Live::default(),
            page: None,
            is_new: false,
            version: 0,
            by: [0.; 2],
            pose: Pose::moved([0.; 2]),
            scale: 1.,
        }
    }

    /// Shows a page from now on, if there is a new one.
    fn show(&mut self, page: Option<Page>, host: &mut Host) -> Result<(), String> {
        let Some(page) = page else {
            return Ok(());
        };
        self.version += 1;
        // The next frame says what the turned boxes show.
        self.is_new = !page.posed.is_empty();
        self.page = match self.is_new {
            true => Some(page),
            false => {
                host.tiles(self.level).show(&page)?;
                None
            }
        };
        Ok(())
    }
}

/// A page that shows one box in a colour.
fn filled(edges: [i32; 4], [red, green, blue]: [u8; 3]) -> Page {
    let mut page = Page::of_pictures(std::iter::empty());
    page.push_quad(Quad {
        outer: Shape {
            edges: edges.map(|edge| edge as f32),
            ..Default::default()
        },
        hole: Shape::default(),
        group: 0,
        colour: [red, green, blue, 255],
    });
    page
}

/// Draws what a window shows. It belongs to the thread that opened it, which need not be the window's.
pub struct View<P> {
    host: Host,
    workers: Workers<Kept<P>>,
    size: Size,
    scale: f32,
    stages: Vec<Stage>,
    turned: Vec<Stage>,
    scrolled: QuickMap<u32, [i32; 2]>,
    /// Whether the window does not show all of this yet.
    changed: bool,
}

impl<P: Encoded> View<P> {
    /// `window` is an `HWND`, which shows what is behind it where no part has a ground if it is `clear`. Each
    /// thread that decodes pictures calls `begin` first.
    pub fn open(window: usize, clear: bool, begin: fn()) -> Result<Self, String> {
        Ok(Self {
            host: Host::new(HWND(window as _), clear)?,
            workers: Workers::start(begin),
            size: Size {
                width: 0,
                height: 0,
            },
            scale: 1.,
            stages: vec![],
            turned: vec![],
            scrolled: QuickMap::default(),
            changed: false,
        })
    }

    /// Shows a frame of the host from the next [`Self::refresh`] on.
    pub fn update(&mut self, update: Update<P>) -> Result<(), String> {
        let mut levels = vec![];
        for (storey, paper) in update.storeys.iter().zip(0..) {
            let page = |part: &Part<P>| {
                let ground = part.within.and(part.ground).map(|_| Level::Ground);
                ground.into_iter().chain([Level::Page(part.name)])
            };
            levels.extend(storey.blur.map(|_| Level::Blurred(paper)));
            levels.extend(storey.parts.iter().flat_map(page));
            levels.push(Level::Paper(paper));
            levels.extend(storey.raised.iter().flat_map(page));
        }
        levels.extend(
            update
                .turned
                .iter()
                .map(|turned| Level::Turned(turned.node)),
        );
        self.host.keep(&levels)?;
        let mut before = std::mem::take(&mut self.stages);
        before.append(&mut self.turned);
        let mut stage = |level| {
            let same = before.iter().position(|stage| stage.level == level);
            same.map_or_else(|| Stage::new(level), |at| before.swap_remove(at))
        };
        let scrolled: QuickMap<u32, [i32; 2]> = update.scrolled.into_iter().collect();
        let (workers, states, played) = (&mut self.workers, &update.states, &update.played);
        let mut read = |live: &mut Live, sheet: Option<Sheet<P>>| match sheet {
            Some(sheet) => {
                for number in sheet.gone {
                    workers.remove(number);
                }
                for (number, picture) in sheet.pictures {
                    workers.insert(number, picture);
                }
                Some(live.take(sheet.page, states, played))
            }
            None => live.turn(states, played),
        };
        let moved = scrolled.iter().chain(&self.scrolled);
        let moved = moved.map(|(node, _)| *node);
        let moved = moved.filter(|node| scrolled.get(node) != self.scrolled.get(node));
        let moved: Vec<u32> = moved.collect();
        // Counts what scrolled in a level.
        let scrolls = |stage: &mut Stage, host: &mut Host| {
            let tiles = host.tiles(stage.level);
            stage.version += u64::from(moved.iter().any(|node| tiles.scrolls(*node)));
        };
        for (storey, paper) in update.storeys.into_iter().zip(0..) {
            if storey.blur.is_some() {
                let mut stage = stage(Level::Blurred(paper));
                // It covers the window, so what is under it is not drawn.
                (stage.blur, stage.ground) = (storey.blur, Some([0; 3]));
                self.stages.push(stage);
            }
            let under = storey.parts.into_iter().map(Some);
            let raised = storey.raised.into_iter().map(Some);
            for part in under.chain([None]).chain(raised) {
                let Some(part) = part else {
                    let patches = storey.over.iter();
                    let patches = patches.map(|patch| (patch.edges, &patch.pixels[..]));
                    let mut stage = stage(Level::Paper(paper));
                    self.host.write(stage.level, update.size, patches)?;
                    stage.version += u64::from(!storey.over.is_empty());
                    self.stages.push(stage);
                    continue;
                };
                let behind = part.within.zip(part.ground);
                if let Some((edges, colour)) = behind {
                    let mut stage = stage(Level::Ground);
                    let now = (Some(edges), Some(colour));
                    if (stage.within, stage.ground) != now {
                        (stage.within, stage.ground) = now;
                        stage.show(Some(filled(edges, colour)), &mut self.host)?;
                    }
                    self.stages.push(stage);
                }
                let mut stage = stage(Level::Page(part.name));
                (stage.corner, stage.within) = (part.corner, part.within);
                stage.ground = part.ground.filter(|_| behind.is_none());
                stage.scale = update.scale;
                let page = read(&mut stage.live, part.sheet);
                stage.show(page, &mut self.host)?;
                scrolls(&mut stage, &mut self.host);
                self.stages.push(stage);
            }
        }
        for turned in update.turned {
            let level = Level::Turned(turned.node);
            let mut stage = stage(level);
            if turned.sheet.is_some() {
                (stage.scale, stage.by) = (turned.scale, turned.by);
            }
            stage.pose = turned.pose;
            let page = read(&mut stage.live, turned.sheet);
            stage.show(page, &mut self.host)?;
            scrolls(&mut stage, &mut self.host);
            self.turned.push(stage);
        }
        let [width, height] = update.size;
        self.size = Size { width, height };
        (self.scrolled, self.scale) = (scrolled, update.scale);
        self.changed = true;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn parts(&mut self) -> (&mut Host, &mut [Stage], &mut [Stage]) {
        (&mut self.host, &mut self.stages, &mut self.turned)
    }

    /// Draws what changed, if the window takes a frame. Whether to call it again soon though no frame of the
    /// host comes. Fails when the GPU draws no more: another view can then take the place of this one.
    pub fn refresh(&mut self) -> Result<bool, String> {
        self.receive();
        // A window can be too small for a pixel.
        self.changed &= self.has_pixels();
        if self.changed && self.host.is_ready(0)? {
            let scrolled = |node: u32| self.scrolled.get(&node).copied().unwrap_or_default();
            let (of, stages, turned) =
                ((self.size, self.scale), &mut self.stages, &mut self.turned);
            let lacks = self.host.show(of, stages, turned, &scrolled)?;
            self.ask(lacks);
            self.changed = false;
        }
        Ok(self.waits() || self.changed)
    }

    /// The pixels that the window shows, each `[r, g, b, a]`, without its child windows, and how many a row has.
    /// None while it waits for one of its pictures.
    pub fn picture(&mut self) -> Result<Option<(u32, Vec<u8>)>, String> {
        self.receive();
        if !self.has_pixels() {
            return Ok(Some((0, vec![])));
        }
        let scrolled = |node: u32| self.scrolled.get(&node).copied().unwrap_or_default();
        let (of, stages, turned) = ((self.size, self.scale), &mut self.stages, &mut self.turned);
        let (pixels, lacks) = self.host.picture(of, stages, turned, &scrolled)?;
        self.ask(lacks);
        Ok((!self.waits()).then_some((self.size.width, pixels)))
    }

    fn has_pixels(&self) -> bool {
        self.size.width != 0 && self.size.height != 0 && !self.stages.is_empty()
    }

    /// Whether pictures that it shows are being decoded.
    fn waits(&self) -> bool {
        let mut all = self.stages.iter().chain(&self.turned);
        all.any(|stage| !stage.asked.is_empty())
    }

    /// Has the pictures decoded that a frame lacks.
    fn ask(&mut self, lacks: Vec<(Level, Vec<RasterKey>)>) {
        for (level, wanted) in lacks {
            let mut all = self.stages.iter_mut().chain(&mut self.turned);
            let there = wanted.iter().filter(|key| self.workers.has(key));
            if let Some(stage) = all.find(|stage| stage.level == level) {
                stage.asked.extend(there);
            }
            self.workers.ask(wanted);
        }
    }

    /// Takes the pictures that are decoded.
    fn receive(&mut self) {
        let (host, stages, turned) = (&mut self.host, &mut self.stages, &mut self.turned);
        self.workers.give(GIVEN, |key, pixels| {
            let all = stages.iter_mut().chain(turned.iter_mut());
            for stage in all {
                if stage.asked.remove(&key) {
                    host.tiles(stage.level).give(key, pixels.clone());
                    stage.version += 1;
                    self.changed = true;
                }
            }
        });
    }

    /// Waits at most `ms` until the window takes another frame, or for the next refresh if it does already.
    pub fn wait(&mut self, ms: u32) -> Result<(), String> {
        if self.host.is_ready(0)? {
            wait_for_refresh(ms);
        } else {
            self.host.is_ready(ms)?;
        }
        Ok(())
    }

    /// Lets go of what only the next frames could use, once nothing was drawn for a while.
    pub fn rest(&mut self) -> Result<(), String> {
        self.host.rest()
    }
}
