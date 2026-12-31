//! One view: the scene it is given, and the parts of the page that are drawn of it.
use crate::{
    courses::Courses,
    encoded::{Encoded, Raster},
    fonts::{Drawn, Fonts, drawn},
    layers::{Gpu, Layers},
};
use exact_gpu_device::{Capabilities, Size};
use exact_gpu_metal::MetalDevice;
use exact_motion::{Easing, TimingFunction, Transition, TransitionProperty, native};
use exact_painted::{Part, Read};
use exact_scene::{
    Effect, Gesture, KeyframeAnim, Material, ParagraphLinks, PressFeedback, Revision, Site,
    Snapshot, Transform, exgl, motion::press_flag,
};
use exact_uniform::{
    Colours, Face, Letter, LetterKey, Look, Manner, Other, Page, Pictures, RasterKey, RowLine,
    Said, Scheme, State, Texts, Tiles, Use, Vectors, Workers, hovered, in_scene, link_bytes,
    lower_rest, outlined,
};
use exact_vector::shapes;
use objc2::rc::Retained;
use objc2_core_graphics::CGColorSpace;
use objc2_quartz_core::{CACurrentMediaTime, CALayer};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::c_void,
    sync::Mutex,
    thread::JoinHandle,
};

mod still;

/// `QOS_CLASS_USER_INITIATED` of `<sys/qos.h>`, as the host's own decoder has: a person waits for
/// the pictures of a page that opens.
const USER_INITIATED: u32 = 0x19;

unsafe extern "C" {
    safe fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
}

#[cfg(not(target_os = "macos"))]
unsafe extern "C" {
    /// Whether a person has asked for less motion (UIKit).
    #[link_name = "UIAccessibilityIsReduceMotionEnabled"]
    safe fn reduces_motion() -> bool;
}

/// AppKit's build has no drawing with a transition.
#[cfg(target_os = "macos")]
fn reduces_motion() -> bool {
    false
}

/// Without it a thread is slower and nothing else changes.
fn wanted_soon() {
    let _ = pthread_set_qos_class_self_np(USER_INITIATED, 0);
}

/// After how many bytes of copied pictures a refresh leaves the others for the next. They are in the
/// GPU's memory before the refresh ends, a megabyte in about a millisecond, and a frame of a scroll
/// can have two refreshes.
const GIVEN: usize = 1 << 20;

/// How long a press takes to come and to go, in seconds. The host scales the pressed view as long.
const PRESS: f64 = 0.12;

/// The number of the part that is the whole page, but for the parts beside it.
pub const PAGE: u32 = 0;

/// A part of the scene in a layer of its own. The parts share the scene, the GPU and the pictures.
struct Surface {
    /// What the part draws, with the links in their colour for the scheme.
    read: Option<(Read, Scheme)>,
    tiles: Tiles,
    layers: Layers,
    /// The layer of the view that has the node.
    whole: Retained<CALayer>,
    /// Where the corner of the part's top is in its layer, in points. None is where the scene has it.
    corner: Option<[f32; 2]>,
    /// Whether the scene changed since `read`, and how the page of it was lowered. None when that
    /// has changed since.
    changed: bool,
    lowered: Option<(Scheme, f32)>,
    /// The scheme of the last page, and whether a drawing in it was on its way to another look.
    shown: Option<Scheme>,
    moves: bool,
    /// Whether another window than the part's has the keyboard.
    idle: bool,
    /// That page, while something that a state sets in it is on its way.
    turning: Option<Page>,
    /// What views of their own show and what is in this part is over, in paint order: other parts, and
    /// nodes that the host shows itself.
    apart: Vec<u32>,
    /// The pictures that it waits for.
    asked: HashSet<RasterKey>,
    /// Whether the host has placed the layers that its own are beside or in since the last refresh.
    placed: bool,
}

/// Where a scroller's content is.
#[derive(Default)]
struct Scroller {
    /// How far it has scrolled, in points.
    by: [f32; 2],
    /// How much farther its view goes than the scene says, to the left, top, right and bottom.
    wider: [f32; 4],
    /// The layer that the view moves its content with, and that of the whole view.
    layers: Option<[Retained<CALayer>; 2]>,
}

impl Scroller {
    /// How far, in device pixels, its content has moved right and down.
    fn offset(&self, scale: f32) -> [i32; 2] {
        std::array::from_fn(|i| -((self.by[i] + self.wider[i]) * scale).round() as i32)
    }
}

/// The host's views. `layer` gives the layer of the view that shows a node, or null.
pub struct Views {
    pub context: *mut c_void,
    pub layer: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
}

impl Views {
    fn layer(&self, node: u32) -> Option<Retained<CALayer>> {
        // SAFETY: The host gives a layer that it holds.
        unsafe { Retained::retain((self.layer)(self.context, node).cast()) }
    }
}

/// When to refresh a part that nothing changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Again {
    No,
    Next,
    /// At the next frame, because a drawing moves.
    Moves,
    /// Only [`View::tidy`], a little later.
    Later,
}

pub struct View {
    gpu: Gpu,
    scene: Snapshot,
    system: System,
    vectors: Vectors,
    pictures: Pictures,
    texts: Texts,
    fonts: Option<Fonts>,
    views: Option<Views>,
    workers: Workers<Encoded, Raster>,
    surfaces: HashMap<u32, Surface>,
    /// The parts that are too far from the screen to be drawn.
    far: HashSet<u32>,
    /// The nodes to be drawn in their own views, in order.
    apart: Vec<u32>,
    /// What parts that ended drew with, for the next parts.
    spare: Vec<Tiles>,
    /// The same, while the GPU still draws their last frames.
    closing: Vec<(Layers, Tiles)>,
    scrollers: HashMap<u32, Scroller>,
    /// What states change in the scene, and the elements that are in them.
    looks: Vec<Look>,
    /// Those between the rows of its grouped lists.
    lines: Vec<RowLine>,
    /// Whether the person asks for visible borders, which the cards of grouped lists get.
    bordered: bool,
    states: Vec<(State, u32)>,
    courses: Courses,
    /// What the view has said that it does not draw.
    said: Said,
    /// Whether the page was refreshed or scrolled since the last [`Self::tidy`].
    moved: bool,
}

impl Surface {
    fn open(tiles: Tiles, root: Retained<CALayer>, whole: Retained<CALayer>) -> Self {
        Self {
            read: None,
            tiles,
            layers: Layers::new(root),
            whole,
            corner: None,
            changed: true,
            lowered: None,
            shown: None,
            moves: false,
            idle: false,
            turning: None,
            apart: vec![],
            asked: HashSet::new(),
            placed: false,
        }
    }

    /// How far, in points, the part is from where the scene has it.
    fn shift(&self, scene: &Snapshot, top: u32) -> [f32; 2] {
        let node = match top {
            PAGE => scene.roots().first(),
            _ => Some(&top),
        };
        let from = node.and_then(|node| scene.window_frame(*node));
        let (Some(to), Some((x, y, ..))) = (self.corner, from) else {
            return [0.; 2];
        };
        [to[0] - x, to[1] - y]
    }
}

/// Gives a colour of the system's, by its number in the scene, for a page that is dark or not, in a window
/// that is idle, so another has the keyboard, or not.
pub type SystemColour = extern "C" fn(u32, bool, bool) -> u32;

/// Changes both forms of a colour to those of a raised contrast.
pub type RaisedPair = unsafe extern "C" fn(*mut c_void, *mut [u32; 2]);

/// The system's colours, which are UIKit's if the host does not give them.
#[derive(Default)]
struct System {
    ask: Option<SystemColour>,
    raise: Option<(*mut c_void, RaisedPair)>,
    /// Both forms of those that a page has asked for, in an idle window or not.
    known: RefCell<HashMap<(u32, bool), [u32; 2]>>,
}

impl System {
    fn colour(&self, role: u32, idle: bool) -> Option<[u32; 2]> {
        let nth = usize::try_from(role).ok()?.checked_sub(1)?;
        let own = exact_schema::COLOR_ROLES.get(nth)?;
        let Some(ask) = self.ask else {
            return Some(self.raised([own.light, own.dark]));
        };
        let mut known = self.known.borrow_mut();
        let both = known.entry((role, idle));
        Some(*both.or_insert_with(|| [false, true].map(|dark| ask(role, dark, idle))))
    }

    fn raised(&self, mut both: [u32; 2]) -> [u32; 2] {
        if let Some((context, raise)) = self.raise {
            unsafe { raise(context, &mut both) };
        }
        both
    }

    /// [`in_scene`] with these colours.
    fn of<'a>(
        &'a self,
        scene: &'a Snapshot,
        idle: bool,
    ) -> (
        impl Fn(u32, Use, u32, [u32; 2]) -> Option<[u32; 2]> + 'a,
        bool,
    ) {
        let (of, all) = in_scene(scene, move |_, role| self.colour(role, idle));
        let of = move |node, what, role, own| {
            // The system has no colour that is only the app's.
            let both = if what == Use::Own {
                own
            } else {
                self.raised(own)
            };
            of(node, what, role, both)
        };
        (of, all || self.raise.is_some())
    }
}

fn grouped(scene: &Snapshot, node: u32) -> u32 {
    let site = scene.row::<Site>(node);
    site.map_or(0, |(row, _)| row.grouped_edges)
}

fn lines(scene: &Snapshot, system: &System) -> Vec<RowLine> {
    let bits = |node| grouped(scene, node);
    // Few scenes have a row in a grouped list.
    let mut sites = scene.rows::<Site>().values();
    if !sites.any(|(row, _)| row.grouped_edges & 1 != 0) {
        return vec![];
    }
    let mut roles = exact_schema::COLOR_ROLES.iter();
    let separator = roles.position(|role| role.name == "separator");
    let colours = match cfg!(target_os = "macos") {
        // AppKit's drawing has these in a card.
        true => Some([0x0000000c, 0xffffff0c]),
        false => separator.and_then(|at| system.colour(at as u32 + 1, false)),
    };
    colours.map_or(vec![], |colours| RowLine::of_scene(scene, colours, bits))
}

/// What states change in a scene, in the order of the nodes. The host says of each node with a press of
/// its own whether that shows, also where another control is pressed.
fn looks(scene: &Snapshot, system: &System) -> Vec<Look> {
    let (of, all) = system.of(scene, false);
    let colours = Colours { of: &of, all };
    let ground = |node, own| colours.pair(node, Use::Ground, 0, own).unwrap_or(own);
    let mut looks = hovered(scene, colours);
    #[cfg(exact_focus_look)]
    for (row, _) in scene.rows::<exact_scene::FocusFeedback>().values() {
        use exact_scene::motion::hover_flag;
        let mut add = |other| {
            looks.push(Look {
                node: row.node,
                state: State::Keyed,
                element: row.node,
                other,
            })
        };
        if row.flags & hover_flag::HAS_BG != 0 {
            add(Other::Background(ground(
                row.node,
                [row.bg_light, row.bg_dark],
            )));
        }
        if row.flags & hover_flag::HAS_OPACITY != 0 {
            add(Other::Opacity(row.opacity));
        }
    }
    for (row, _) in scene.rows::<PressFeedback>().values() {
        let mut add = |other| {
            looks.push(Look {
                node: row.node,
                state: State::Held,
                element: row.node,
                other,
            });
        };
        if row.flags & press_flag::HAS_BG != 0 {
            add(Other::Background(ground(
                row.node,
                [row.bg_light, row.bg_dark],
            )));
        }
        if row.flags & press_flag::HAS_OPACITY != 0 {
            let rest = scene.row::<Effect>(row.node);
            let rest = rest.map_or(1., |(row, _)| row.opacity);
            let whole = row.flags & press_flag::OPACITY_ABSOLUTE != 0;
            add(Other::Opacity(row.opacity * if whole { 1. } else { rest }));
        }
    }
    looks.sort_by_key(|look| look.node);
    looks
}

/// The nodes that [`View::apart`] gives.
fn apart(scene: &Snapshot) -> Vec<u32> {
    let moved = scene.rows::<Transform>().values().map(|(row, _)| row);
    let moved = moved.filter(|row| !exact_painted::stays(row));
    let animated = scene.rows::<KeyframeAnim>().values();
    let dragged = scene
        .rows::<Gesture>()
        .values()
        .filter_map(|(row, clauses)| {
            // The app itself answers any other gesture. A handle moves a box around it.
            let programs = ["swipe", "detents", "height-drag", "photo-transform"];
            let moves = row.target_depth != 0 || programs.iter().any(|it| clauses.contains(it));
            let mut around = std::iter::successors(Some(row.node), |&node| scene.parent(node));
            around.nth(row.target_depth as usize).filter(|_| moves)
        });
    let mut nodes: Vec<u32> = moved.map(|row| row.node).collect();
    nodes.extend(animated.map(|(row, _)| row.node));
    nodes.extend(dragged);
    nodes.extend(scene.rows::<Material>().values().map(|(row, _)| row.node));
    #[cfg(exact_canvas_images)]
    {
        let styles = scene.rows::<exact_scene::ImageStyle>().values();
        let continued = styles.filter(|(row, _)| row.extend != 0);
        nodes.extend(continued.map(|(row, _)| row.node));
    }
    #[cfg(exact_box_edges)]
    nodes.extend(
        scene
            .rows::<exact_scene::BoxEdges>()
            .values()
            .map(|(row, _)| row.node),
    );
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}

/// The thread that [`View::prepare`] has started.
static PREPARES: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

impl View {
    /// Makes the GPU's device and its pipelines on another thread and drops them, while the app starts. Metal
    /// keeps what it takes long for, the process's connection to the GPU and the compiled shaders, so
    /// [`Self::open`] is quick after that. It takes as long as before where this was not called.
    pub fn prepare() {
        let thread = std::thread::spawn(|| {
            wanted_soon();
            // What fails here fails in `open` too, which says why.
            if let Ok(mut gpu) = Self::gpu() {
                gpu.prepare_display();
            }
        });
        *PREPARES.lock().unwrap() = Some(thread);
    }

    fn gpu() -> Result<Gpu, String> {
        let shader = include_bytes!(concat!(env!("OUT_DIR"), "/page.shader"));
        let shaders =
            exact_gpu_manifest::decode_metal_manifest(shader).map_err(|why| format!("{why:?}"))?;
        let has = |entry: &str| {
            let mut shaders = shaders.iter().map(|shader| &shader.reflection);
            let found = shaders.find(|it| it.entries.iter().any(|held| held.name == entry));
            found.map(|it| it.key).ok_or("the build has no shader")
        };
        let used = [has("fs_main")?, has("fs_display")?];
        let has = MetalDevice::supported_capabilities()?;
        // Some simulators do not have it.
        let asked = Capabilities(has.0 & Capabilities::BASE_INSTANCE.0);
        let mut device = MetalDevice::new(asked)?;
        device.register_shaders(shaders)?;
        Ok(Gpu::open(device, used, asked))
    }

    pub fn open(root: Retained<CALayer>) -> Result<Self, String> {
        if let Some(thread) = PREPARES.lock().unwrap().take() {
            let _ = thread.join();
        }
        let mut gpu = Self::gpu()?;
        let tiles = gpu.tiles();
        Ok(Self {
            gpu,
            scene: Snapshot::default(),
            system: System::default(),
            vectors: Vectors::default(),
            pictures: Pictures::default(),
            texts: Texts::default(),
            fonts: None,
            views: None,
            workers: Workers::start(wanted_soon),
            surfaces: HashMap::from([(PAGE, Surface::open(tiles, root.clone(), root))]),
            far: HashSet::new(),
            apart: vec![],
            spare: vec![],
            closing: vec![],
            scrollers: HashMap::new(),
            looks: vec![],
            lines: vec![],
            bordered: false,
            states: vec![],
            courses: Courses::default(),
            said: Said::default(),
            moved: false,
        })
    }

    /// Shows the node `top` and what is in it in a layer of its own from now on, and leaves it out
    /// of the part around it. `moves` says whether the platform turns or scales that layer. The second
    /// layer is that of the view that has the node. Without layers, leaves out what moves while it is far
    /// from the screen, and ends any other part.
    pub fn part(&mut self, top: u32, layers: Option<[Retained<CALayer>; 2]>, moves: bool) {
        let mut was_apart = self.far.remove(&top);
        if let Some(mut closed) = self.surfaces.remove(&top) {
            was_apart = true;
            closed.layers.clear();
            self.closing.push((closed.layers, closed.tiles));
            self.end_closed();
        }
        if let Some([root, whole]) = layers {
            let tiles = self.spare.pop().unwrap_or_else(|| self.gpu.tiles());
            let mut surface = Surface::open(tiles, root, whole);
            surface.layers.moves = moves;
            self.surfaces.insert(top, surface);
        } else if moves {
            self.far.insert(top);
        }
        let is_apart = self.surfaces.contains_key(&top) || self.far.contains(&top);
        for surface in self.surfaces.values_mut() {
            surface.changed |= was_apart != is_apart;
            surface.placed = true;
        }
    }

    /// The nodes to be drawn in their own views, in order: those that the platform moves, animates or
    /// continues into the safe area, and those with a `backgroundMaterial`, which their view has.
    pub fn apart(&self) -> &[u32] {
        &self.apart
    }

    /// Says where the corner of a part's top is in its layer, in points.
    pub fn place(&mut self, top: u32, corner: [f32; 2]) {
        let Some(surface) = self.surfaces.get_mut(&top) else {
            return;
        };
        surface.placed = true;
        if surface.corner != Some(corner) {
            (surface.corner, surface.lowered) = (Some(corner), None);
        }
    }

    /// Says whether another window than a part's has the keyboard.
    pub fn idle(&mut self, top: u32, idle: bool) {
        if let Some(surface) = self.surfaces.get_mut(&top)
            && surface.idle != idle
        {
            (surface.idle, surface.lowered) = (idle, None);
        }
    }

    /// Says whether the person asks for visible borders.
    pub fn bordered(&mut self, bordered: bool) {
        if self.bordered != bordered {
            self.bordered = bordered;
            self.surfaces.values_mut().for_each(|it| it.lowered = None);
        }
    }

    /// Applies a revision of the scene. Fails when it is not based on the scene that is held, and
    /// then takes only a whole one.
    pub fn apply(&mut self, revision: &Revision) -> Result<(), String> {
        for surface in self.surfaces.values_mut() {
            surface.changed = true;
        }
        self.letters(revision);
        let elements: Vec<_> = self.states.iter().map(|it| self.element(it.1)).collect();
        let course = self.vectors.course.borrow();
        let drawn: HashMap<_, _> = course
            .nodes()
            .map(|node| (node, self.element(node)))
            .collect();
        drop(course);
        let applied = self.texts.apply(&mut self.scene, revision);
        applied.inspect_err(|why| {
            self.scene = Snapshot::default();
            // The host answers any other failure with a whole scene.
            if revision.header.whole != 0 {
                eprintln!("The uniform renderer cannot read the scene: {why}");
            }
        })?;
        self.looks = looks(&self.scene, &self.system);
        self.lines = lines(&self.scene, &self.system);
        self.apart = apart(&self.scene);
        // The host says nothing more of an element that is gone, and another can get its number.
        let (mut states, mut elements) = (std::mem::take(&mut self.states), elements.into_iter());
        states.retain(|it| elements.next() == Some(self.element(it.1)));
        self.states = states;
        let mut course = self.vectors.course.borrow_mut();
        course.retain(|node| drawn[&node] == self.element(node));
        drop(course);
        Ok(())
    }

    /// Which of the elements that have had this number has it now.
    fn element(&self, node: u32) -> Option<u32> {
        self.scene.item(node).map(|item| item.node.generation)
    }

    /// Says whether an element is in a state, and whether what that changes may take its time. Whether
    /// that asks for a refresh.
    pub fn state(&mut self, state: State, element: u32, on: bool, moves: bool) -> bool {
        let known = self.states.iter().position(|it| *it == (state, element));
        match known {
            None if on => self.states.push((state, element)),
            Some(at) if !on => _ = self.states.swap_remove(at),
            _ => return false,
        }
        let now = CACurrentMediaTime();
        let mut changes = false;
        let looks = self.looks.iter();
        for look in looks.filter(|look| (look.state, look.element) == (state, element)) {
            let timing = if moves { self.timing(look) } else { None };
            self.courses.turn(look, on, timing, now);
            changes = true;
        }
        if changes {
            self.again();
        }
        changes
    }

    /// Has the picture of an image, which was given late, come over what stood in for it.
    pub fn arrives(&mut self, node: u32, seconds: f32) {
        let look = Look::played(node, Other::Arrival(1.));
        let timing = TimingFunction::Easing(Easing::Linear);
        let timing = Transition::new(TransitionProperty::All, seconds.into(), timing);
        let now = CACurrentMediaTime();
        // Another picture of the image can be on its way.
        self.courses.turn(&look, false, None, now);
        self.courses.turn(&look, true, Some(timing), now);
    }

    /// How what a look changes comes and goes. None is at once.
    fn timing(&self, look: &Look) -> Option<Transition> {
        if look.state == State::Held {
            let timing = TimingFunction::Easing(Easing::EaseOut);
            return Some(Transition::new(TransitionProperty::All, PRESS, timing));
        }
        let (row, _) = self.scene.row::<Transform>(look.node)?;
        let timing = match look.other {
            Other::Background(_) => row.background_timing,
            Other::Opacity(_) => row.opacity_timing,
            _ => return None,
        };
        let parameters = match timing.curve {
            5 => [timing.stiffness, timing.damping, timing.mass, 0.],
            _ => [timing.x1, timing.y1, timing.x2, timing.y2],
        };
        native::transition(
            TransitionProperty::All,
            timing.curve as i32,
            timing.duration.into(),
            timing.delay.into(),
            parameters.map(f64::from),
        )
    }

    pub fn fonts(&mut self, fonts: Fonts) {
        self.fonts = Some(fonts);
    }

    pub fn views(&mut self, views: Views) {
        self.views = Some(views);
    }

    /// Takes what the revision's new lines have in the platform's fonts.
    fn letters(&mut self, revision: &Revision) {
        let Some(fonts) = &self.fonts else { return };
        for row in &revision.glyph_lines {
            let start = row.wire_offset as usize;
            let wire = revision.utf8.get(start..start + row.wire_count as usize);
            let wire = wire.and_then(|wire| std::str::from_utf8(wire).ok());
            let Some(wire) = wire.filter(|wire| !wire.is_empty()) else {
                continue;
            };
            let lent = |face| Face::of(face).platform().is_some();
            let mut any = false;
            // Applying the scene reports lines that cannot be read.
            let _ = exgl::visit_run_fonts_base64(wire, |face, _| any |= lent(face));
            let Some(text) = any.then(|| exgl::decode_base64(wire).ok()).flatten() else {
                continue;
            };
            let runs = text.lines.iter().flat_map(|line| &line.runs);
            for run in runs.filter(|run| lent(run.face_index)) {
                let mut font = None;
                for glyph in &run.glyphs {
                    let key = LetterKey {
                        face: run.face_index,
                        size: run.size_bits,
                        glyph: glyph.gid,
                    };
                    if self.pictures.find_letter(&key).is_some() {
                        continue;
                    }
                    if font.is_none() {
                        font = fonts.font(key.face, key.size);
                    }
                    let Some(font) = &font else { break };
                    let letter = match drawn(font, key.glyph) {
                        Drawn::Form(form) => Letter::Form(form.into()),
                        Drawn::Picture(picture, edges) => {
                            let source = format!("letter {key:?}");
                            let number = self.pictures.insert(&source, picture.size());
                            self.workers.insert(number, picture);
                            Letter::Picture(number, edges)
                        }
                    };
                    self.pictures.letter(key, letter);
                }
            }
        }
    }

    /// Lowers the page again at the next refresh.
    fn again(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.lowered = None;
        }
    }

    /// Asks `ask` for the system's colours, also for those that the page has already.
    pub fn colours(&mut self, ask: SystemColour) {
        self.system = System {
            ask: Some(ask),
            ..Default::default()
        };
        self.looks = looks(&self.scene, &self.system);
        self.again();
    }

    /// Shows the colours as `raise` changes them.
    pub fn contrast(&mut self, raise: Option<(*mut c_void, RaisedPair)>) {
        self.system = System {
            raise,
            ..Default::default()
        };
        self.looks = looks(&self.scene, &self.system);
        self.lines = lines(&self.scene, &self.system);
        self.again();
    }

    /// Gives the app's drawings, as the build encodes them.
    pub fn drawings(&mut self, catalogue: &[u8]) -> Result<(), &'static str> {
        for (site, drawing) in shapes::Drawing::read_catalogue(catalogue)? {
            self.vectors.insert(site, drawing);
        }
        self.again();
        Ok(())
    }

    pub fn picture(&mut self, source: &str, picture: Encoded) {
        if let Some(before) = self.pictures.remove(source) {
            self.workers.remove(before);
            // A part lowers its page again for one that it lacks.
            self.again();
        }
        let number = self.pictures.insert(source, picture.size());
        self.workers.insert(number, picture);
    }

    /// Says how far a scroller has scrolled. Whether that asks for a refresh: a view that moves its
    /// content asks for none while the page has the tiles to show.
    pub fn scroll(&mut self, node: u32, to: [f32; 2]) -> bool {
        self.moved = true;
        let scroller = self.scrollers.entry(node).or_default();
        scroller.by = to;
        if scroller.layers.is_none() {
            return true;
        }
        let mut surfaces = self.surfaces.values();
        surfaces.any(|surface| {
            let Some((_, scale)) = surface.lowered.filter(|_| !surface.changed) else {
                return true;
            };
            let holds = || !surface.placed && surface.tiles.holds(node, scroller.offset(scale));
            surface.tiles.scrolls(node) && !holds()
        })
    }

    /// Shows what a scroller holds in the layer that its view moves, which goes `wider` than the
    /// scene says. Without a layer, moves it itself.
    pub fn carry(&mut self, node: u32, layers: Option<[Retained<CALayer>; 2]>, wider: [f32; 4]) {
        let scroller = self.scrollers.entry(node).or_default();
        scroller.layers = layers;
        self.surfaces.values_mut().for_each(|it| it.placed = true);
        if scroller.wider != wider {
            scroller.wider = wider;
            self.again();
        }
    }

    /// Ends the parts that closed, each once the GPU has drawn its last frame.
    fn end_closed(&mut self) {
        if self.closing.is_empty() {
            return;
        }
        let done = self.gpu.poll();
        for (mut layers, mut tiles) in std::mem::take(&mut self.closing) {
            layers.hear(&mut tiles, done);
            if layers.is_drawing() {
                self.closing.push((layers, tiles));
                continue;
            }
            self.gpu.end(&tiles.clear());
            self.gpu.submit(tiles.forget().commands);
            self.gpu.take_back(tiles.returned());
            tiles.trim();
            self.spare.push(tiles);
        }
    }

    /// Lets the system have the memory that nothing on the screen needs. Whether to call it again.
    pub fn tidy(&mut self) -> bool {
        self.end_closed();
        let done = self.gpu.poll();
        // A scroll takes back at once what is let go in the middle of it.
        let moves = std::mem::take(&mut self.moved);
        let mut is_drawing = moves || !self.closing.is_empty();
        for surface in self.surfaces.values_mut() {
            surface.layers.hear(&mut surface.tiles, done);
            is_drawing |= surface.layers.is_drawing();
        }
        if !is_drawing {
            for surface in self.surfaces.values_mut() {
                self.gpu.submit(surface.tiles.forget().commands);
                self.gpu.take_back(surface.tiles.returned());
            }
        }
        let waits = self.gpu.tidy(is_drawing) || moves || !self.closing.is_empty();
        if !waits {
            for surface in self.surfaces.values_mut() {
                surface.tiles.trim();
            }
            self.gpu.device.trim();
        }
        waits
    }

    /// Lets the system have the memory of what the parts show, while none is on a screen. The next
    /// refresh of each draws again what the system took.
    pub fn hide(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.layers.hide(&mut self.gpu, &mut surface.tiles);
        }
        self.gpu.hide();
        exact_uniform::forget_letters();
    }

    /// Draws what the refreshes since the last call asked for.
    pub fn draw(&mut self) {
        self.gpu.flush();
    }

    /// Shows a part of the page as it is now, over `ground` or over what is behind its layer, in
    /// a window with the colours of `display`. What it lacks is there once [`Self::draw`] has drawn it.
    pub fn refresh(
        &mut self,
        top: u32,
        size: Size,
        scale: f32,
        scheme: Scheme,
        ground: Option<[u8; 3]>,
        display: &CGColorSpace,
    ) -> Again {
        // The host can show its view before the first scene.
        if self.scene.header.revision == 0 {
            return Again::No;
        }
        self.moved = true;
        self.end_closed();
        if self.gpu.show_on(display) {
            for surface in self.surfaces.values() {
                surface.layers.relabel(&self.gpu);
            }
        }
        let now = CACurrentMediaTime();
        self.courses.settle(now);
        let Some(mut surface) = self.surfaces.remove(&top) else {
            return Again::No;
        };
        let links = !self.scene.rows::<ParagraphLinks>().is_empty();
        let turned = |(_, was): &(_, Scheme)| links && *was != scheme;
        if surface.changed || surface.read.as_ref().is_some_and(turned) {
            let apart: Vec<u32> = self.surfaces.keys().chain(&self.far).copied().collect();
            let varied = self.varied();
            let inner = self.surfaces.iter().filter(|(_, it)| it.layers.moves);
            let inner = inner.map(|(top, _)| *top);
            let inner = inner.chain(surface.layers.moves.then_some(top));
            let stays = |node: &u32| {
                self.scene.row::<Material>(*node).is_some()
                    && self.scene.row::<Transform>(*node).is_none()
                    && self.scene.row::<KeyframeAnim>(*node).is_none()
            };
            let materials: Vec<u32> = inner.filter(stays).collect();
            let part = Part {
                top: (top != PAGE).then_some(top),
                apart: &apart,
                pages_under: cfg!(target_os = "ios"),
                varied: &varied,
                materials: Some(&materials),
                ..Part::default()
            };
            match self.texts.read(&self.scene, part) {
                Ok(mut read) => {
                    read.raise();
                    if links {
                        self.mark(&mut read, scheme);
                    }
                    surface.read = Some((read, scheme));
                }
                Err(why) => self.say(why),
            }
            (surface.changed, surface.lowered) = (false, None);
        }
        let shift = surface.shift(&self.scene, top);
        let scrolled = |node: u32| match self.scrollers.get(&node) {
            Some(scroller) => scroller.offset(scale),
            None => [0, 0],
        };
        let mut page = surface.turning.take();
        // An image whose picture has come needs the one before it no longer.
        let has_come =
            |look: &Look| look.state == State::Played && self.courses.by(look, now).is_none();
        let come = page.iter().flat_map(|page| &page.changes);
        let come = come.map(|change| &change.look).any(has_come);
        if come
            || surface.moves
            || surface.lowered != Some((scheme, scale))
            || surface.tiles.lacks(size, [0; 2], &self.pictures, scrolled)
        {
            // The colours of the other scheme are there at once.
            let is_still = surface.shown != Some(scheme) || reduces_motion();
            let course = self.vectors.course.get_mut();
            course.seek(now, is_still);
            let read = surface.read.as_ref();
            let lowered = read.map(|(read, _)| self.page(read, shift, scheme, scale, surface.idle));
            page = lowered.map(|(page, refused)| {
                refused.into_iter().for_each(|why| self.say(why));
                page
            });
            surface.lowered = Some((scheme, scale));
            surface.shown = Some(scheme);
            surface.moves = self.vectors.course.get_mut().moves();
        }
        if let Some(page) = page {
            surface.apart = page.apart.iter().map(|part| part.node).collect();
            let goes = |look: &Look| self.courses.by(look, now);
            let mut looks = page.changes.iter().map(|change| &change.look);
            let turns = looks.any(|look| goes(look).is_some());
            surface.turning = turns.then(|| page.clone());
            let turned = page.turned(|look| self.by(look, now));
            if let Err(why) = surface.tiles.show(&turned) {
                self.say(why);
            }
        }
        let moves = surface.moves || surface.turning.is_some();
        self.surfaces.insert(top, surface);
        self.give(GIVEN, None);
        let (scrollers, scene, surfaces) = (&self.scrollers, &self.scene, &mut self.surfaces);
        let scrolled = |node: u32| match scrollers.get(&node) {
            Some(scroller) => scroller.offset(scale),
            None => [0, 0],
        };
        let later = |gpu: &Gpu| match gpu.waits() {
            _ if moves => Again::Moves,
            true => Again::Later,
            false => Again::No,
        };
        let surface = &surfaces[&top];
        let rests = !surface.placed && !surface.layers.is_drawing();
        if rests && surface.tiles.rests(size, ground, scrolled) {
            return later(&self.gpu);
        }
        let carrier = |node: u32| {
            let [layer, whole] = scrollers.get(&node)?.layers.clone()?;
            let (x, y, ..) = scene.window_frame(node)?;
            Some((layer, whole, [x + shift[0], y + shift[1]].map(f64::from)))
        };
        let views = &self.views;
        let whole = |node: &u32| match surfaces.get(node) {
            Some(part) => Some(part.whole.clone()),
            None => views.as_ref()?.layer(*node),
        };
        let parts: Vec<_> = surfaces[&top].apart.iter().map(whole).collect();
        let surface = surfaces.get_mut(&top).expect("a part that is shown");
        surface.placed = false;
        surface.layers.fit(size, scale.into());
        let tiles = &mut surface.tiles;
        let plan = surface
            .layers
            .refresh(&mut self.gpu, tiles, ground, scrolled, carrier, &parts);
        surface.asked.extend(&plan.wanted);
        let waits = !surface.asked.is_empty();
        let busy = plan.busy || plan.late || waits || surface.layers.is_drawing();
        self.workers.ask(plan.wanted);
        match busy {
            true => Again::Next,
            false if !moves && !self.closing.is_empty() => Again::Later,
            false => later(&self.gpu),
        }
    }

    /// Gives the parts what the workers have made for them, and `still` what it asked for.
    fn give(&mut self, most: usize, mut still: Option<(&mut Tiles, &mut HashSet<RasterKey>)>) {
        let (surfaces, gpu) = (&mut self.surfaces, &mut self.gpu);
        self.workers.give(most, |key, pixels| {
            let asked = surfaces.values_mut();
            let asked = asked.map(|it| (&mut it.tiles, &mut it.asked));
            let asked = asked.chain(
                still
                    .as_mut()
                    .map(|(tiles, asked)| (&mut **tiles, &mut **asked)),
            );
            let mut asked = asked.filter_map(|(tiles, asked)| asked.remove(&key).then_some(tiles));
            match pixels {
                Raster::Copied(pixels) => {
                    let Some(first) = asked.next() else { return };
                    asked.for_each(|tiles| tiles.give(key, pixels.clone()));
                    first.give(key, pixels);
                }
                Raster::Lent(lease) => asked.for_each(|tiles| {
                    if let Some(texture) = tiles.lend(key, lease.is_opaque()) {
                        gpu.lend(texture, lease.clone());
                    }
                }),
            }
        });
    }

    /// The nodes whose opacity a state can change, in order.
    fn varied(&self) -> Vec<u32> {
        let mut varied: Vec<_> = self.looks.iter().filter_map(Look::fades).collect();
        varied.dedup();
        varied
    }

    /// How much of a look shows at `now`, from 0 to 1.
    fn by(&self, look: &Look, now: f64) -> f32 {
        let is_in = || self.states.contains(&(look.state, look.element));
        let on_its_way = self.courses.by(look, now);
        on_its_way.unwrap_or_else(|| f32::from(u8::from(is_in())))
    }

    /// Gives the links of the texts their look.
    fn mark(&mut self, read: &mut Read, scheme: Scheme) {
        for drawing in &mut read.display {
            let links = self.scene.row::<ParagraphLinks>(drawing.node);
            if let (Some((_, links)), Some(text)) = (links, &mut drawing.glyphs) {
                let bytes = link_bytes(&text.source_text, links);
                let is_dark = scheme == Scheme::Dark;
                self.texts.mark(drawing.node, text, &bytes, is_dark, None);
            }
        }
    }

    /// The page without what this renderer does not draw, and why.
    fn page(
        &self,
        read: &Read,
        by: [f32; 2],
        scheme: Scheme,
        scale: f32,
        idle: bool,
    ) -> (Page, Vec<String>) {
        let (pictures, vectors) = (&self.pictures, &self.vectors);
        let mut looks = Cow::Borrowed(&self.looks[..]);
        if self.courses.played().next().is_some() {
            let looks = looks.to_mut();
            looks.extend(self.courses.played());
            looks.sort_by_key(|look| look.node);
        }
        let mut clippers = read.clippers.clone();
        for clipper in &mut clippers {
            let scroller = self.scrollers.get(&clipper.node);
            let [left, top, right, bottom] = scroller.map_or([0.; 4], |it| it.wider);
            let (x, y, width, height) = clipper.clip;
            clipper.clip = (
                x + by[0] - left,
                y + by[1] - top,
                width + left + right,
                height + top + bottom,
            );
        }
        let (of, all) = self.system.of(&self.scene, idle);
        let outlined = self.bordered.then(|| {
            let bits = |node| grouped(&self.scene, node);
            // AppKit's drawing has these.
            let ink = [0x00000080, 0xffffff8c];
            outlined(&read.display, &self.scene, &self.looks, ink, bits)
        });
        lower_rest(
            outlined.as_ref().unwrap_or(&read.display),
            &clippers,
            pictures,
            vectors,
            Manner {
                scheme,
                scale,
                by,
                looks: &looks,
                lines: &self.lines,
                colours: Colours { of: &of, all },
            },
        )
    }

    fn say(&mut self, why: String) {
        if self.said.is_new(&why) {
            eprintln!("The uniform renderer leaves this out: {why}");
        }
    }
}

#[cfg(all(test, exact_focus_look))]
#[test]
fn keyboard_paint_is_separate_from_the_pointer_on_the_same_box() {
    use exact_scene::{FocusFeedback, Item, Node, Producer, Side, Tables, motion::hover_flag};
    let mut page = Tables::default();
    page.roots.push(1);
    page.items.push(Item {
        node: Node {
            node: 1,
            generation: 1,
            ..Default::default()
        },
        children: vec![],
    });
    #[cfg(exact_hover_look)]
    {
        use exact_scene::HoverFeedback;
        let hover = HoverFeedback {
            node: 1,
            flags: hover_flag::HAS_OPACITY,
            opacity: 0.25,
            ..Default::default()
        };
        HoverFeedback::of_mut(&mut page.sides).insert(1, (hover, String::new()));
    }
    let focus = FocusFeedback {
        node: 1,
        flags: hover_flag::HAS_OPACITY | hover_flag::HAS_BG,
        opacity: 0.75,
        bg_light: 0xfacc15ff,
        bg_dark: 0x854d0eff,
        ..Default::default()
    };
    FocusFeedback::of_mut(&mut page.sides).insert(1, (focus, String::new()));
    let mut scene = Snapshot::default();
    scene
        .apply(&Producer::new(1, 1).unwrap().next(page).unwrap().unwrap())
        .unwrap();
    let expected = |state, other| Look {
        node: 1,
        element: 1,
        state,
        other,
    };
    assert_eq!(
        looks(&scene, &System::default()),
        [
            #[cfg(exact_hover_look)]
            expected(State::Over, Other::Opacity(0.25)),
            expected(
                State::Keyed,
                Other::Background([focus.bg_light, focus.bg_dark])
            ),
            expected(State::Keyed, Other::Opacity(0.75)),
        ]
    );
}

#[cfg(all(test, target_os = "macos", exact_canvas_images))]
fn white(side: usize) -> Encoded {
    use objc2_core_graphics::*;
    let mut pixels = vec![255_u8; side * side * 4];
    // SAFETY: `pixels` has the rows and outlives the context.
    let image = unsafe {
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            side,
            side,
            8,
            side * 4,
            Some(&crate::display::srgb()),
            CGImageAlphaInfo::NoneSkipLast.0,
        );
        CGBitmapContextCreateImage(context.as_deref()).unwrap()
    };
    Encoded::new(image).unwrap()
}

#[cfg(all(test, target_os = "macos", exact_canvas_images))]
#[test]
fn a_page_that_rests_lends_its_pictures_to_the_system() {
    use exact_scene::{
        ClipRect, ImageSource, Item, Kind, Node, Producer, ScrollExtent, Side, Tables,
    };
    const SIDE: usize = 200;
    const VIEW: [f32; 2] = [200., 640.];
    // A scroller with a photo that is past the tiles drawn ahead, and less than a screen away.
    let node = |node, kind: Kind, y, height, children| Item {
        node: Node {
            node,
            generation: 1,
            kind: kind as u32,
            y,
            width: SIDE as f32,
            height,
            ..Default::default()
        },
        children,
    };
    let mut scene = Tables::default();
    scene.roots.push(1);
    let photo = node(2, Kind::Image, 1100., SIDE as f32, vec![]);
    let scroller = node(1, Kind::Scroll, 0., VIEW[1], vec![2]);
    scene.items.extend([scroller, photo]);
    let clip = ClipRect {
        node: 1,
        x: 0.,
        y: 0.,
        width: VIEW[0],
        height: VIEW[1],
    };
    ClipRect::of_mut(&mut scene.sides).insert(1, (clip, String::new()));
    let extent = ScrollExtent::new(1, VIEW[0], 2000., 0, 0);
    ScrollExtent::of_mut(&mut scene.sides).insert(1, (extent, String::new()));
    let source = ImageSource {
        node: 2,
        ..Default::default()
    };
    ImageSource::of_mut(&mut scene.sides).insert(2, (source, "photo".into()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    view.picture("photo", white(SIDE));
    let refresh = |view: &mut View| {
        let [width, height] = VIEW.map(|side| side as u32);
        let (size, space) = (Size { width, height }, crate::display::srgb());
        let again = view.refresh(PAGE, size, 1., Scheme::Light, Some([0; 3]), &space);
        view.draw();
        std::thread::sleep(std::time::Duration::from_millis(1));
        again
    };
    refresh(&mut view);
    view.scroll(1, [0., 10.]);
    while refresh(&mut view) == Again::Next {}
    assert!(view.tidy());
    // A step of a scroll is no rest either, though nothing is refreshed for it.
    view.scroll(1, [0., 11.]);
    assert!(view.tidy());
    assert_eq!(view.gpu.lent.len(), 1, "the page moved a moment ago");
    while view.tidy() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(view.gpu.lent.is_empty());
}

#[cfg(test)]
#[test]
fn a_raised_contrast_changes_colours_but_not_those_of_a_shadow() {
    unsafe extern "C" fn raise(_: *mut c_void, both: *mut [u32; 2]) {
        let both = unsafe { &mut *both };
        if *both == [1, 2] {
            *both = [3, 4];
        }
    }
    let system = System {
        raise: Some((std::ptr::null_mut(), raise)),
        ..Default::default()
    };
    let scene = Snapshot::default();
    let (of, all) = system.of(&scene, false);
    assert!(all);
    assert_eq!(of(1, Use::Ground, 0, [1, 2]), Some([3, 4]));
    assert_eq!(of(1, Use::Ink, 0, [5, 6]), Some([5, 6]));
    assert_eq!(of(1, Use::Own, 0, [1, 2]), Some([1, 2]));
}

#[cfg(all(test, exact_native, exact_tier2_text))]
#[test]
fn a_link_in_a_text_has_its_colour_for_the_scheme() {
    use exact_scene::{GlyphLines, Item, Kind, Node, Producer, Side, Tables};
    let glyph = |source_start| exgl::ExglGlyph {
        source_start,
        source_end: source_start + 1,
        ..Default::default()
    };
    let run = exgl::ExglRun {
        glyphs: (0..3).map(glyph).collect(),
        ..Default::default()
    };
    let line = exgl::ExglLine {
        runs: vec![run],
        ..Default::default()
    };
    let text = exgl::ExglDocument {
        version: exgl::MAX_VERSION,
        source_text: "see".into(),
        lines: vec![line],
        ..Default::default()
    };
    let node = Node {
        node: 1,
        generation: 1,
        kind: Kind::Text as u32,
        width: 100.,
        height: 20.,
        ..Default::default()
    };
    let mut scene = Tables::default();
    scene.roots.push(1);
    scene.items.push(Item {
        node,
        children: vec![],
    });
    let lines = exgl::encode_base64(&exgl::encode_v3(&text));
    let row = GlyphLines {
        node: 1,
        ..Default::default()
    };
    GlyphLines::of_mut(&mut scene.sides).insert(1, (row, lines));
    let links = "1:2:https://example.org/\n".into();
    ParagraphLinks::of_mut(&mut scene.sides).insert(1, (ParagraphLinks::new(1), links));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    for (scheme, ink) in [(Scheme::Light, 0x0000_eeff), (Scheme::Dark, 0x9e9e_ffff)] {
        let (size, space) = (
            Size {
                width: 100,
                height: 20,
            },
            crate::display::srgb(),
        );
        view.refresh(PAGE, size, 1., scheme, None, &space);
        let (read, _) = view.surfaces[&PAGE].read.as_ref().unwrap();
        let runs = &read.display[0].glyphs.as_ref().unwrap().lines[0].runs;
        let shown = runs.iter().map(|run| (run.glyphs.len(), run.color_rgba));
        assert_eq!(shown.collect::<Vec<_>>(), [(1, 0), (2, ink)]);
    }
}

#[test]
fn a_box_that_only_curves_its_corners_is_no_part() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in 1..=4 {
        let children = (node < 4).then_some(node + 1).into_iter().collect();
        let node = Node {
            node,
            generation: 1,
            ..Default::default()
        };
        scene.items.push(Item { node, children });
        let transitions = u32::from(node.node == 3);
        let row = Transform {
            node: node.node,
            scale: 1.,
            scale_y: 1.,
            continuous: 1,
            transitions,
            ..Default::default()
        };
        Transform::of_mut(&mut scene.sides).insert(node.node.into(), (row, Default::default()));
    }
    // The handle in box 2 drags that.
    let handle = Gesture {
        node: 4,
        target_depth: 2,
        ..Default::default()
    };
    Gesture::of_mut(&mut scene.sides).insert(4, (handle, String::new()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    assert_eq!(view.apart(), [2, 3]);
}

#[test]
fn what_a_state_sets_takes_its_time() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    const SIDE: u32 = 20;
    let mut scene = Tables::default();
    for node in [1, 2] {
        let node = Node {
            node,
            generation: 1,
            width: SIDE as f32,
            height: SIDE as f32,
            ..Default::default()
        };
        scene.roots.push(node.node);
        scene.items.push(Item {
            node,
            children: vec![],
        });
    }
    let press = PressFeedback {
        node: 1,
        flags: press_flag::HAS_BG,
        bg_light: 0xff,
        ..Default::default()
    };
    PressFeedback::of_mut(&mut scene.sides).insert(1, (press, String::new()));
    let mut moves = Transform {
        node: 2,
        scale: 1.,
        scale_y: 1.,
        ..Default::default()
    };
    // `transition: background-color 0.2s linear`
    moves.background_timing.duration = 0.2;
    Transform::of_mut(&mut scene.sides).insert(2, (moves, String::new()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    let time = |state, other| {
        let look = Look {
            node: 2,
            element: 2,
            state,
            other,
        };
        let timing = view.timing(&look).filter(Transition::starts);
        timing.map_or(0., |timing| timing.duration as f32)
    };
    let ground = Other::Background([0xff; 2]);
    assert_eq!(time(State::Over, ground), 0.2);
    assert_eq!(time(State::Over, Other::Opacity(0.5)), 0.);
    assert_eq!(time(State::Held, Other::Opacity(0.5)), PRESS as f32);
    // The view asks for the next frame until the colour is there.
    let refresh = |view: &mut View| {
        let (size, space) = (
            Size {
                width: SIDE,
                height: SIDE,
            },
            crate::display::srgb(),
        );
        let again = view.refresh(PAGE, size, 1., Scheme::Light, None, &space);
        view.draw();
        (again, view.surfaces[&PAGE].turning.is_some())
    };
    assert!(view.state(State::Held, 1, true, true));
    let start = CACurrentMediaTime();
    while let (again, true) = refresh(&mut view) {
        assert!(matches!(again, Again::Next | Again::Moves));
    }
    let took = CACurrentMediaTime() - start;
    assert!((PRESS - 0.01..PRESS + 1.).contains(&took), "{took} s");
    assert!(view.state(State::Held, 1, false, false));
    assert!(!refresh(&mut view).1, "a still press moves");
}

#[test]
fn a_box_that_a_finger_moves_is_a_part() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in 1..=4 {
        let children = (node < 4).then_some(node + 1).into_iter().collect();
        let node = Node {
            node,
            generation: 1,
            ..Default::default()
        };
        scene.items.push(Item { node, children });
    }
    let mut add = |node: u32, target_depth: u32, clauses: &str| {
        let row = Gesture {
            node,
            target_depth,
            ..Default::default()
        };
        Gesture::of_mut(&mut scene.sides).insert(node.into(), (row, clauses.into()));
    };
    add(1, 0, "tap(taps=2)");
    add(2, 0, "swipe(both, knee=64)");
    add(4, 1, "");
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    assert_eq!(view.apart(), [2, 3]);
}

#[test]
fn a_view_opens_after_the_gpu_was_readied_and_without_that() {
    View::prepare();
    for _ in 0..2 {
        View::open(CALayer::new()).unwrap();
        assert!(PREPARES.lock().unwrap().is_none());
    }
}
