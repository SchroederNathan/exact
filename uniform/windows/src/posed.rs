//! The boxes that transforms turn, scale or move (LLP 1172.023.007 D19). Each has a page of its own, which
//! is drawn upright into a texture, and from there turned into another. The page around it shows that one
//! as a picture, so what clips, rounds, fades and covers the box is what does so for a picture.
use crate::{
    host::{Host, Level},
    view::Stage,
};
use exact_gpu_d3d11::LayerMemory;
use exact_gpu_device::*;
use exact_uniform::{Pose, RasterKey, Whole};
use std::collections::HashMap;

type Edges = [i32; 4];

/// The widest texture of the device, in pixels.
const WIDEST: i32 = 16384;
/// The sides of a texture are multiples of this, so that a box that turns or grows keeps its own for a while.
const STEP: u32 = 64;
/// After how many frames in which it did not show a box has no texture.
const LINGERS: u32 = 60;
const EVERYWHERE: Edges = [-(1 << 24), -(1 << 24), 1 << 24, 1 << 24];

/// A texture that one frame draws into and later ones read.
struct Canvas {
    /// Names the texture, its view, and what the turn reads of it once it is `bound`.
    index: u32,
    size: [u32; 2],
    memory: LayerMemory,
    /// Its name in the renderer of the page around the box.
    key: RasterKey,
    bound: bool,
}

/// What is drawn of a box.
#[derive(Default)]
pub(crate) struct Drawn {
    upright: Option<Canvas>,
    /// Which part of the box's page that has, and which version of it.
    has: (Edges, u64),
    turned: Option<Canvas>,
    /// Which part of the page around the box that has, and how it was turned there.
    shows: Option<(Edges, Pose)>,
    /// The level whose page shows the box.
    within: Option<Level>,
    /// For how many frames it did not show.
    unused: u32,
}

/// The boxes of a frame, by their nodes, and what the frame does before any page is drawn.
pub(crate) struct Posing<'a> {
    pub boxes: &'a mut [Stage],
    /// The index of each in `boxes`.
    pub places: HashMap<Level, usize>,
    pub size: Size,
    /// How many pixels of the display a CSS pixel has.
    pub scale: f32,
    pub scrolled: &'a dyn Fn(u32) -> [i32; 2],
    pub frame: Frame,
    pub lacks: Vec<(Level, Vec<RasterKey>)>,
}

fn is_empty([left, top, right, bottom]: Edges) -> bool {
    right <= left || bottom <= top
}

fn meet(a: Edges, b: Edges) -> Edges {
    std::array::from_fn(|edge| match edge {
        0 | 1 => a[edge].max(b[edge]),
        _ => a[edge].min(b[edge]),
    })
}

fn join(a: Edges, b: Edges) -> Edges {
    if is_empty(a) || is_empty(b) {
        return if is_empty(a) { b } else { a };
    }
    std::array::from_fn(|edge| match edge {
        0 | 1 => a[edge].min(b[edge]),
        _ => a[edge].max(b[edge]),
    })
}

fn grown([left, top, right, bottom]: Edges, [x, y]: [i32; 2]) -> Edges {
    [left - x, top - y, right + x, bottom + y]
}

fn moved(edges: Edges, by: [i32; 2]) -> Edges {
    std::array::from_fn(|edge| edges[edge] + by[edge % 2])
}

fn sides([left, top, right, bottom]: Edges) -> [i32; 2] {
    [right - left, bottom - top]
}

/// What to draw of `whole` when `needed` of it shows: all, if that has at most so many pixels, so that a
/// scroll draws nothing again. Else what shows and something around it.
fn part(whole: Edges, needed: Edges, most: i64) -> Edges {
    let fits = |edges: Edges| {
        let [width, height] = sides(edges);
        width.max(height) <= WIDEST && i64::from(width) * i64::from(height) <= most
    };
    let near = meet(grown(needed, sides(needed).map(|side| side / 4)), whole);
    let parts = [whole, near, needed];
    let found = parts.into_iter().find(|part| fits(*part));
    found.unwrap_or_else(|| {
        let [left, top, right, bottom] = needed;
        [
            left,
            top,
            right.min(left + WIDEST),
            bottom.min(top + WIDEST),
        ]
    })
}

/// From a page of a box, in its own pixels, to the page around it, in that one's.
fn pose(inner: &Stage, around: &Stage) -> Pose {
    let back = Pose::moved(inner.by.map(|by| -f64::from(by)));
    let back = back.after(Pose::scaled(1. / f64::from(inner.scale)));
    let on = Pose::moved(around.by.map(f64::from)).after(inner.pose.after(back));
    Pose::scaled(around.scale.into()).after(on)
}

impl Host {
    /// Draws the boxes that show on the pages of `stages`, and has the pages show them.
    pub(crate) fn pose(
        &mut self,
        stages: &mut [Stage],
        posing: &mut Posing<'_>,
    ) -> Result<(), String> {
        for drawn in self.turned.values_mut() {
            drawn.unused += 1;
        }
        let Size { width, height } = posing.size;
        for stage in stages {
            let at = stage.corner.map(|side| -side);
            let screen = [0, 0, width as i32, height as i32];
            self.pose_in(stage, at, screen, posing.scrolled, posing)?;
        }
        self.let_go(LINGERS, &mut posing.frame);
        Ok(())
    }

    /// Lets go of what it has of the boxes that did not show for so many frames.
    pub(crate) fn let_go(&mut self, frames: u32, frame: &mut Frame) {
        let unused = |_: &u32, drawn: &mut Drawn| drawn.unused >= frames;
        for (_, drawn) in self.turned.extract_if(unused).collect::<Vec<_>>() {
            let within = drawn.within;
            for canvas in drawn.upright.into_iter().chain(drawn.turned) {
                self.end(canvas, within, frame);
            }
        }
    }

    fn end(&mut self, canvas: Canvas, within: Option<Level>, frame: &mut Frame) {
        if let Some(tiles) = within.and_then(|level| self.find(level)) {
            tiles.end_picture(canvas.key.picture, frame);
        }
        let kinds = [
            Kind::BindGroup,
            Kind::Buffer,
            Kind::TextureView,
            Kind::Texture,
        ];
        let kinds = &kinds[if canvas.bound { 0 } else { 2 }..];
        let gone = kinds
            .iter()
            .map(|kind| Command::Destroy(*kind, Handle::new(canvas.index, 1)));
        frame.commands.extend(gone);
    }

    /// Draws the boxes that show in `screen` of a page that is moved by `at`, and has the page show them.
    fn pose_in(
        &mut self,
        stage: &mut Stage,
        at: [i32; 2],
        screen: Edges,
        scrolled: &dyn Fn(u32) -> [i32; 2],
        posing: &mut Posing<'_>,
    ) -> Result<(), String> {
        let Some(mut page) = stage.page.take() else {
            return Ok(());
        };
        let (mut changed, mut again) = (std::mem::take(&mut stage.is_new), false);
        for nth in 0..page.posed.len() {
            let posed = page.posed[nth];
            let (by, clip) = page.place(&posed, at, screen, scrolled);
            let seen = moved(meet(clip, screen), by.map(|by| -by));
            let inner = posing.places.get(&Level::Turned(posed.node)).copied();
            let shown = match inner {
                Some(inner) => self.pose_one(stage, inner, seen, posing)?,
                None => None,
            };
            again |= shown.as_ref().is_some_and(|(.., drawn)| *drawn);
            let shown = shown.map(|(key, corner, _)| (key, corner));
            changed |= page.set_posed(nth, shown);
        }
        if changed {
            self.tiles(stage.level).show(&page)?;
        }
        if changed || again {
            stage.version += 1;
        }
        stage.page = Some(page);
        Ok(())
    }

    /// Draws a box, of which `seen` shows of the page around it. Gives the picture that has it, where that
    /// is in the page, and whether it was drawn again.
    fn pose_one(
        &mut self,
        around: &Stage,
        inner: usize,
        seen: Edges,
        posing: &mut Posing<'_>,
    ) -> Result<Option<(RasterKey, [i32; 2], bool)>, String> {
        let stage = &posing.boxes[inner];
        let level = stage.level;
        let Level::Turned(node) = level else {
            return Ok(None);
        };
        let pose = pose(stage, around);
        let Some(back) = pose.inverse() else {
            return Ok(None);
        };
        // Its edges can be between two pixels, and each of those has a part of them.
        let whole = grown(self.reach(inner, posing)?, [1; 2]);
        let reach = pose.around(whole);
        let needed = meet(reach, seen);
        if is_empty(needed) {
            return Ok(None);
        }
        let screen = i64::from(posing.size.width) * i64::from(posing.size.height);
        let inside = meet(grown(back.around(needed), [2; 2]), whole);
        if is_empty(inside) {
            return Ok(None);
        }
        let mut drawn = self.turned.remove(&node).unwrap_or_default();
        if drawn.within.is_some_and(|within| within != around.level) {
            for canvas in drawn.upright.take().into_iter().chain(drawn.turned.take()) {
                self.end(canvas, drawn.within, &mut posing.frame);
            }
            drawn = Drawn::default();
        }
        (drawn.within, drawn.unused) = (Some(around.level), 0);

        let holds = |edges: Edges, part: Edges| meet(edges, part) == part;
        let has = drawn.upright.is_some() && holds(drawn.has.0, inside);
        let edges = match has {
            true => drawn.has.0,
            false => part(whole, inside, 4 * screen),
        };
        // The boxes in it come first.
        let factor = posing.boxes[inner].scale / posing.scale;
        let scrolled = posing.scrolled;
        let scrolled =
            move |node: u32| scrolled(node).map(|by| (by as f32 * factor).round() as i32);
        let mut stage = std::mem::replace(&mut posing.boxes[inner], Stage::new(level));
        let posed = self.pose_in(&mut stage, [0; 2], edges, &scrolled, posing);
        let version = stage.version;
        posing.boxes[inner] = stage;
        posed?;
        let again = !has || drawn.has.1 != version;
        if again {
            let size = sides(edges).map(|side| side as u32);
            let canvas = self.canvas(drawn.upright.take(), size, around.level, posing)?;
            let frame = std::mem::take(&mut posing.frame);
            let [width, height] = canvas.size;
            let mut frame_of = Whole::clear(Size { width, height }, frame);
            let at = [-edges[0], -edges[1]];
            let clip = [0, 0, size[0] as i32, size[1] as i32];
            while let Some(frame) = self.tiles(level).feed() {
                self.submit(&frame)?;
                self.tiles(level).reuse(frame);
            }
            let tiles = self.tiles(level);
            let (mut spans, wanted) = tiles.whole(&mut frame_of, at, clip, &scrolled);
            tiles.draw(&mut frame_of, &mut spans, 0);
            posing.lacks.push((level, wanted));
            posing.frame = frame_of.finish(Handle::new(canvas.index, 1), &mut self.copier);
            drawn.upright = Some(canvas);
            drawn.has = (edges, version);
        }

        let shown = if let Some([x, y]) = pose.shift() {
            if let Some(canvas) = drawn.turned.take() {
                self.end(canvas, drawn.within, &mut posing.frame);
                drawn.shows = None;
            }
            let canvas = drawn.upright.as_ref().expect("what was drawn");
            (canvas, [edges[0] + x, edges[1] + y], again)
        } else {
            let reach = meet(reach, pose.around(edges));
            let before = drawn.shows.filter(|_| !again && drawn.turned.is_some());
            let before =
                before.filter(|(shows, by)| *by == pose && holds(*shows, meet(needed, reach)));
            let turns = before.is_none();
            let shows = match before {
                Some((shows, _)) => shows,
                None => part(reach, meet(needed, reach), 2 * screen),
            };
            if turns {
                let size = sides(shows).map(|side| side as u32);
                let canvas = self.canvas(drawn.turned.take(), size, around.level, posing)?;
                if !std::mem::replace(&mut self.poses, true) {
                    self.poser.create(&mut posing.frame);
                }
                let from = drawn.upright.as_mut().expect("what was drawn");
                if !std::mem::replace(&mut from.bound, true) {
                    self.poser.bind(&mut posing.frame, from.index);
                }
                let into = Handle::new(canvas.index, 1);
                let target = (into, canvas.size, [shows[0], shows[1]]);
                let from = (from.index, edges);
                self.poser.draw(&mut posing.frame, from, target, pose);
                drawn.turned = Some(canvas);
                drawn.shows = Some((shows, pose));
            }
            let canvas = drawn.turned.as_ref().expect("what was turned");
            (canvas, [shows[0], shows[1]], turns)
        };
        let (Canvas { key, memory, .. }, corner, again) = shown;
        let (key, memory) = (*key, memory.clone());
        if let Some(texture) = self.tiles(around.level).lend(key, false) {
            self.device.draw_into(Handle::new(texture, 1), &memory);
        }
        self.turned.insert(node, drawn);
        Ok(Some((key, corner, again)))
    }

    /// The edges of all that a box's page shows, with the boxes in it.
    fn reach(&mut self, inner: usize, posing: &Posing<'_>) -> Result<Edges, String> {
        let stage = &posing.boxes[inner];
        let tiles = self.tiles(stage.level);
        let Some(page) = &stage.page else {
            return Ok(tiles.extent());
        };
        if stage.is_new {
            tiles.show(page)?;
        }
        let mut all = tiles.extent();
        let factor = stage.scale / posing.scale;
        let scrolled =
            |node: u32| (posing.scrolled)(node).map(|by| (by as f32 * factor).round() as i32);
        for posed in &page.posed {
            let Some(inner) = posing.places.get(&Level::Turned(posed.node)) else {
                continue;
            };
            let (by, clip) = page.place(posed, [0; 2], EVERYWHERE, scrolled);
            let reach = pose(&posing.boxes[*inner], stage).around(self.reach(*inner, posing)?);
            all = join(all, meet(moved(reach, by), clip));
        }
        Ok(all)
    }

    /// A texture with room for `size`: the one before, if that is not much too large.
    fn canvas(
        &mut self,
        before: Option<Canvas>,
        size: [u32; 2],
        within: Level,
        posing: &mut Posing<'_>,
    ) -> Result<Canvas, String> {
        let pixels = |[width, height]: [u32; 2]| u64::from(width) * u64::from(height);
        let size = size.map(|side| side.max(1).next_multiple_of(STEP).min(WIDEST as u32));
        if let Some(canvas) = before {
            let fits = (0..2).all(|axis| canvas.size[axis] >= size[axis]);
            if fits && pixels(canvas.size) <= 4 * pixels(size) {
                return Ok(canvas);
            }
            self.end(canvas, Some(within), &mut posing.frame);
        }
        self.canvases += 1;
        let index = self.canvases;
        let memory = self.device.target_memory(size)?;
        self.device.draw_into(Handle::new(index, 1), &memory);
        let [width, height] = size;
        let desc = TextureDesc {
            size: Size { width, height },
            format: crate::host::FORMAT,
            usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::TEXTURE_BINDING,
            samples: SampleCount::One,
            layers: 0,
        };
        posing.frame.commands.extend([
            Command::CreateTexture(Handle::new(index, 1), desc),
            Command::CreateTextureView(Handle::new(index, 1), Handle::new(index, 1)),
        ]);
        Ok(Canvas {
            index,
            size,
            memory,
            // The numbers of the page's own pictures begin at 0.
            key: RasterKey::whole(u32::MAX - index, size),
            bound: false,
        })
    }
}
