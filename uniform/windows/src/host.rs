//! The frames of a window: its page, the dialogs over it and what the host draws itself, each frame drawn
//! whole into the window's surface.
use crate::{
    posed::{Drawn, Posing},
    tree::Tree,
    view::Stage,
};
use exact_gpu_d3d11::{D3d11Device, LayerMemory};
use exact_gpu_device::*;
use exact_uniform::{Copier, PAGE_WGSL, POSE_WGSL, Page, Poser, RasterKey, Renderer, Tiles, Whole};
use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};
use windows::Win32::Foundation::HWND;

const SHADERS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shaders.dxbc"));
/// The handles of what every renderer draws with, the first of the renderers', each of which has a range,
/// and the first of the surface's textures.
const KIT: u32 = 1;
const FIRST: u32 = 16;
const RANGE: u32 = 1 << 20;
const SCREENS: u32 = 0xe << 28;
/// How long it may take to read a picture of the window.
const READING: Duration = Duration::from_secs(10);
/// The first handles of the textures for turned boxes.
const CANVASES: u32 = 0xf << 28;
pub(crate) const FORMAT: Format = Format::Rgba8Unorm;
const SURFACE: SurfaceId = SurfaceId(0);
/// After how many frames of one size a window that is resized needs no ground.
const SETTLED: u32 = 60;
/// The side of a piece of a paper, in device pixels.
const PIECE: u32 = 256;

/// What a window shows one above the other, each by the number that the caller gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Page(u32),
    /// The colour behind a page that shows only in a box of the window.
    Ground,
    /// Pixels that the caller draws.
    Paper(u32),
    /// What is under the storey of this number, blurred.
    Blurred(u32),
    /// A box that a transform moves, by its node.
    Turned(u32),
}

/// The pictures that levels lack.
pub(crate) type Lacks = Vec<(Level, Vec<RasterKey>)>;

/// What draws a level.
struct Artist {
    tiles: Tiles,
    paper: Paper,
}

/// Pixels of the caller's, in pieces where there are some.
#[derive(Default)]
struct Paper {
    size: [u32; 2],
    pieces: BTreeMap<[u32; 2], (RasterKey, LayerMemory)>,
    /// How many pieces there have been.
    count: u32,
}

/// The surface of the window.
struct Screen {
    size: Size,
    tree: Tree,
    /// How many frames had this size.
    frames: u32,
}

pub struct Host {
    screen: Option<Screen>,
    pub(crate) device: D3d11Device,
    submissions: Submissions,
    window: HWND,
    /// Whether the window shows what is behind it where it has no ground.
    clear: bool,
    page: ShaderKey,
    pub(crate) copier: Copier,
    pub(crate) poser: Poser,
    /// Whether it has what it draws with, which only a page with such boxes needs.
    pub(crate) poses: bool,
    /// What is drawn of the boxes that are turned, by their nodes.
    pub(crate) turned: HashMap<u32, Drawn>,
    /// The last handle of a texture for one.
    pub(crate) canvases: u32,
    renderers: u32,
    artists: HashMap<Level, Artist>,
    /// Those that have no level, for the next.
    spare: Vec<Artist>,
    screens: u32,
    /// Whether the surface takes another frame.
    ready: bool,
}

impl Host {
    /// Shows pages in a window, over what the window has and under its child windows. The window's own
    /// thread need not be the one that this and later calls are on. Where nothing is drawn it shows what the
    /// window has behind them if it is `clear`, and black otherwise.
    pub fn new(window: HWND, clear: bool) -> Result<Self, String> {
        let shaders = exact_gpu_manifest::decode_dxil_manifest(SHADERS)?;
        let mut device = D3d11Device::open(false)?;
        device.register_shaders(shaders)?;
        let [page, pose] = [PAGE_WGSL, POSE_WGSL].map(exact_gpu_manifest::shader_text_key);
        let mut host = Self {
            screen: None,
            device,
            submissions: Submissions::default(),
            window,
            clear,
            page,
            // Nothing here is stretched or drawn again, which are all that its own shader is for.
            copier: Copier::new(page, FORMAT, SCREENS - 1),
            poser: Poser::new(pose, FORMAT, CANVASES - 1),
            poses: false,
            turned: HashMap::new(),
            canvases: CANVASES,
            renderers: 0,
            artists: HashMap::new(),
            spare: vec![],
            screens: SCREENS,
            ready: false,
        };
        let mut first = frame(vec![]);
        Renderer::make(&mut first, page, FORMAT, KIT, false);
        host.submit(&first)?;
        Ok(host)
    }

    /// Lets go of every level but these, and makes those that are new.
    pub fn keep(&mut self, levels: &[Level]) -> Result<(), String> {
        let gone = self.artists.extract_if(|level, _| !levels.contains(level));
        for (_, mut artist) in gone.collect::<Vec<_>>() {
            let end = artist.tiles.forget();
            artist.tiles.trim();
            artist.paper.clear([0; 2]);
            self.spare.push(artist);
            self.submit(&end)?;
        }
        for level in levels {
            if !self.artists.contains_key(level) {
                let artist = self.spare.pop();
                let artist = artist.unwrap_or_else(|| {
                    let first = FIRST + self.renderers * RANGE;
                    self.renderers += 1;
                    let renderer = Renderer::new(self.page, FORMAT, first);
                    Artist {
                        tiles: Tiles::new(renderer.with(KIT).on(Capabilities::BASE_INSTANCE)),
                        paper: Paper::default(),
                    }
                });
                self.artists.insert(*level, artist);
            }
        }
        Ok(())
    }

    /// The renderer of a level that is kept.
    pub fn tiles(&mut self, level: Level) -> &mut Tiles {
        self.find(level).expect("a level")
    }

    pub(crate) fn find(&mut self, level: Level) -> Option<&mut Tiles> {
        self.artists.get_mut(&level).map(|artist| &mut artist.tiles)
    }

    /// Writes pixels, each `0xAARRGGBB` and premultiplied, to boxes of a level of `size` device pixels that has
    /// no page. What was never written shows nothing, and so does a new size.
    pub fn write<'a>(
        &mut self,
        level: Level,
        size: [u32; 2],
        patches: impl Iterator<Item = ([i32; 4], &'a [u32])>,
    ) -> Result<(), String> {
        let Artist { tiles, paper } = self.artists.get_mut(&level).expect("a level");
        let mut end = None;
        if paper.size != size {
            paper.clear(size);
            end = Some(tiles.forget());
        }
        let count = paper.count;
        for (edges, pixels) in patches {
            paper.write(edges, pixels, tiles, &mut self.device)?;
        }
        if end.is_some() || paper.count > count {
            let pieces = paper.pieces.iter();
            let pieces = pieces.map(|(at, (key, _))| (*key, at.map(|at| (at * PIECE) as i32)));
            tiles.show(&Page::of_pictures(pieces))?;
        }
        match end {
            Some(end) => self.submit(&end),
            None => Ok(()),
        }
    }

    /// Waits at most `ms` until the window takes another frame. Says whether it does.
    pub fn is_ready(&mut self, ms: u32) -> Result<bool, String> {
        if !self.ready && self.screen.is_some() {
            self.ready = self.device.await_surface(SURFACE, ms)?;
        }
        Ok(self.ready || self.screen.is_none())
    }

    /// Shows these over each other, the lowest first, in a window of a size that takes another frame, whose
    /// CSS pixels have so many of its own. `turned` are the boxes that their pages show turned. `scrolled`
    /// gives how far, in device pixels, a node's content has moved right and down. Gives the pictures that
    /// they lack.
    pub fn show(
        &mut self,
        (size, scale): (Size, f32),
        stages: &mut [Stage],
        turned: &mut [Stage],
        scrolled: &dyn Fn(u32) -> [i32; 2],
    ) -> Result<Lacks, String> {
        let made = self.fit(size)?;
        let into = self.screens;
        let (mut frame, lacks) = self.draw((size, scale), stages, turned, scrolled, into)?;
        frame.commands.splice(0..0, made);
        let target = PresentTarget::Surface {
            surface: SURFACE,
            texture: Handle::new(self.screens, 1),
        };
        frame.commands.push(Command::Present { target });
        self.ready = false;
        self.submit(&frame)?;
        if let Some(screen) = &mut self.screen {
            screen.frames += 1;
            if screen.frames == SETTLED {
                screen.tree.ground(false).map_err(composition)?;
            }
        }
        self.tiles(stages[0].level).reuse(frame);
        Ok(lacks)
    }

    /// The pixels of a frame of this size that [`Self::draw`] made for the texture of `into`, each `[r, g, b, a]`.
    fn read(&mut self, size: Size, mut frame: Frame, into: u32) -> Result<Vec<u8>, String> {
        let (texture, view) = (Handle::new(into, 1), Handle::new(into, 1));
        let desc = TextureDesc {
            size,
            format: FORMAT,
            usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
            samples: SampleCount::One,
            layers: 0,
        };
        let made = [
            Command::CreateTexture(texture, desc),
            Command::CreateTextureView(view, texture),
        ];
        frame.commands.splice(0..0, made);
        frame.commands.extend([
            Command::ReadTexture { texture, into: 1 },
            Command::Destroy(Kind::TextureView, Handle::new(into, 1)),
            Command::Destroy(Kind::Texture, Handle::new(into, 1)),
        ]);
        self.submissions.submit(&mut self.device, &frame);
        let started = Instant::now();
        while started.elapsed() < READING {
            for reply in self.device.poll() {
                match reply.body {
                    ReplyBody::Readback { bytes, .. } => return Ok(bytes),
                    body => done(body)?,
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Err("The GPU gave no pixels.".into())
    }

    /// Draws them as [`Self::show`] does, and gives the pixels.
    pub fn picture(
        &mut self,
        of: (Size, f32),
        stages: &mut [Stage],
        turned: &mut [Stage],
        scrolled: &dyn Fn(u32) -> [i32; 2],
    ) -> Result<(Vec<u8>, Lacks), String> {
        self.canvases += 1;
        let into = self.canvases;
        let (frame, lacks) = self.draw(of, stages, turned, scrolled, into)?;
        Ok((self.read(of.0, frame, into)?, lacks))
    }

    /// The frame that draws them into a texture view.
    fn draw(
        &mut self,
        (size, scale): (Size, f32),
        stages: &mut [Stage],
        turned: &mut [Stage],
        scrolled: &dyn Fn(u32) -> [i32; 2],
        into: u32,
    ) -> Result<(Frame, Lacks), String> {
        let mut lacks = self.blur((size, scale), stages, turned, scrolled)?;
        // A ground in all of the window hides what is under it.
        let covers = |stage: &Stage| stage.ground.is_some() && stage.within.is_none();
        let from = stages.iter().rposition(covers);
        let from = from.unwrap_or(0);
        let stages = &mut stages[from..];
        for stage in &*stages {
            while let Some(frame) = self.tiles(stage.level).feed() {
                self.submit(&frame)?;
                self.tiles(stage.level).reuse(frame);
            }
        }
        // What is blurred is all that shows there, even if it is clear.
        let ground = stages[0].ground;
        let ground = ground.filter(|_| covers(&stages[0]) && stages[0].blur.is_none());
        let screen = [0, 0, size.width as i32, size.height as i32];
        let mut whole = match ground {
            Some(ground) => Whole::new(size, ground, self.tiles(stages[0].level)),
            None => Whole::clear(size, Frame::default()),
        };
        let first = std::mem::take(whole.frame());
        let (first, wanted) = self.posed((size, scale), stages, turned, scrolled, first)?;
        *whole.frame() = first;
        lacks.extend(wanted);
        for stage in stages {
            let at = stage.corner.map(|side| -side);
            let tiles = self.tiles(stage.level);
            let within = stage.within.unwrap_or(screen);
            let (mut spans, wanted) = tiles.whole(&mut whole, at, within, scrolled);
            tiles.draw(&mut whole, &mut spans, 0);
            lacks.push((stage.level, wanted));
        }
        Ok((whole.finish(Handle::new(into, 1), &mut self.copier), lacks))
    }

    /// The frame with what draws the turned boxes of these.
    pub(crate) fn posed(
        &mut self,
        (size, scale): (Size, f32),
        stages: &mut [Stage],
        turned: &mut [Stage],
        scrolled: &dyn Fn(u32) -> [i32; 2],
        frame: Frame,
    ) -> Result<(Frame, Lacks), String> {
        if turned.is_empty() && self.turned.is_empty() {
            return Ok((frame, vec![]));
        }
        let places = turned.iter().map(|stage| stage.level).zip(0..).collect();
        let mut posing = Posing {
            boxes: turned,
            places,
            size,
            scale,
            scrolled,
            frame,
            lacks: vec![],
        };
        self.pose(stages, &mut posing)?;
        Ok((posing.frame, posing.lacks))
    }

    /// Gives the window a surface of this size. Gives what makes the texture that has its memory, if that is
    /// new.
    fn fit(&mut self, size: Size) -> Result<Vec<Command>, String> {
        match &mut self.screen {
            Some(screen) if screen.size == size => return Ok(vec![]),
            Some(screen) => {
                (screen.size, screen.frames) = (size, 0);
                screen.tree.ground(true).map_err(composition)?;
                let gone = [Kind::TextureView, Kind::Texture];
                let gone = gone.map(|kind| Command::Destroy(kind, Handle::new(self.screens, 1)));
                self.submit(&frame(gone.into()))?;
                self.device.resize_surface(SURFACE, size)?;
            }
            None => {
                let content = self.device.attach_surface(SURFACE, size, self.clear)?;
                let tree = Tree::new(&self.device.dxgi(), self.window, &content);
                self.screen = Some(Screen {
                    size,
                    tree: tree.map_err(composition)?,
                    frames: 0,
                });
                // It takes one frame at a time, of which this is the first.
                self.device.await_surface(SURFACE, 0)?;
            }
        }
        self.screens += 1;
        let texture = Handle::new(self.screens, 1);
        let memory = self.device.surface_memory(SURFACE)?;
        self.device.draw_into(texture, &memory);
        let desc = TextureDesc {
            size,
            format: FORMAT,
            usage: TextureUsage::RENDER_ATTACHMENT,
            samples: SampleCount::One,
            layers: 0,
        };
        Ok(vec![
            Command::CreateTexture(texture, desc),
            Command::CreateTextureView(Handle::new(self.screens, 1), texture),
        ])
    }

    pub(crate) fn submit(&mut self, frame: &Frame) -> Result<(), String> {
        self.submissions.submit(&mut self.device, frame);
        for reply in self.device.poll() {
            done(reply.body)?;
        }
        Ok(())
    }

    /// Lets go of the memory for what the next frame writes, and has the window ready to grow: until its
    /// next frame it then shows a ground in the new part.
    pub fn rest(&mut self) -> Result<(), String> {
        let mut end = frame(vec![]);
        self.let_go(1, &mut end);
        if !end.commands.is_empty() {
            self.submit(&end)?;
        }
        for artist in self.artists.values_mut() {
            artist.tiles.trim();
        }
        match &mut self.screen {
            Some(screen) => {
                screen.frames = 0;
                screen.tree.ground(true).map_err(composition)
            }
            None => Ok(()),
        }
    }
}

impl Paper {
    /// Has it show nothing, in a size. Its pieces have other names from then on.
    fn clear(&mut self, size: [u32; 2]) {
        self.size = size;
        self.pieces.clear();
    }

    fn write(
        &mut self,
        [left, top, right, bottom]: [i32; 4],
        pixels: &[u32],
        tiles: &mut Tiles,
        device: &mut D3d11Device,
    ) -> Result<(), String> {
        let [left, top] = [left, top].map(|edge| edge.max(0) as u32);
        let [right, bottom] = [right, bottom].map(|edge| edge.max(0) as u32);
        let row = (right - left) as usize;
        for y in top / PIECE..bottom.div_ceil(PIECE) {
            for x in left / PIECE..right.div_ceil(PIECE) {
                let corner = [x * PIECE, y * PIECE];
                let part = [
                    left.max(corner[0]),
                    top.max(corner[1]),
                    right.min(corner[0] + PIECE),
                    bottom.min(corner[1] + PIECE),
                ];
                let from = (part[1] - top) as usize * row + (part[0] - left) as usize;
                let pixels = &pixels[from..];
                let [width, height] = [0, 1].map(|i| (part[i + 2] - part[i]) as usize);
                let mut rows = pixels.chunks(row).take(height);
                let memory = match self.pieces.get(&[x, y]) {
                    Some((_, memory)) => memory,
                    None if rows.all(|row| row[..width].iter().all(|pixel| *pixel == 0)) => {
                        continue;
                    }
                    None => {
                        self.count += 1;
                        let size = [PIECE; 2];
                        let key = RasterKey::whole(self.count, size);
                        let memory = device.pixel_memory(size)?;
                        let texture = tiles.lend(key, false).expect("a new piece");
                        device.draw_into(Handle::new(texture, 1), &memory);
                        let piece = self.pieces.entry([x, y]).or_insert((key, memory));
                        &piece.1
                    }
                };
                let edges = [0, 1, 2, 3].map(|i| part[i] - corner[i % 2]);
                device.write_pixels(memory, edges, pixels, row);
            }
        }
        Ok(())
    }
}

fn composition(error: windows::core::Error) -> String {
    format!("DirectComposition: {error}")
}

/// Whether the GPU did what it was asked for.
fn done(reply: ReplyBody) -> Result<(), String> {
    match reply {
        ReplyBody::Committed
        | ReplyBody::PassTime { .. }
        | ReplyBody::PipelineReady(_)
        | ReplyBody::Presentation(_) => Ok(()),
        other => Err(format!("{other:?}")),
    }
}

fn frame(commands: Vec<Command>) -> Frame {
    Frame {
        commands,
        bytes: vec![],
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
