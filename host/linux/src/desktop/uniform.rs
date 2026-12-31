//! The page as the uniform renderer draws it, behind the window's own controls (LLP 1172.023.007 D18).
use super::*;
use crate::navigation::Navigation;
use exact_core_engine::{
    CoreEngine, ImageNodeRow, ReorderPart, TerminalCompanion, TerminalNodeMeta,
};
use exact_uniform_linux as uniform;
use gtk4::{gdk::prelude::*, ScrolledWindow};
use std::{borrow::Cow, collections::HashSet, sync::Arc, time::Duration};
use uniform::{
    hovered, Colours, Layer, LayerMemory, Lines, Memory, RowLine, Scheme, Shape, Shows, Sight,
    Size, State, Use,
};
pub(super) use uniform::{Look, Other};

mod eased;
mod fonts;
mod moving;
mod pictures;
#[cfg(all(test, feature = "context-menus"))]
mod tests;
mod views;
mod words;
use eased::Eased;
pub(super) use eased::{End, Plays, SIDES};
use moving::{Brush, Moves, Moving, Parts};
pub(super) use pictures::File;
#[cfg(any(feature = "videos", feature = "surfaces"))]
pub(super) use views::redraw;
pub(super) use views::{paint_others, Board};
use views::{View, Views};
pub(super) use words::Words;

/// How long nothing is drawn before the memory for the next scroll goes.
const REST: Duration = Duration::from_secs(1);

/// What a frame shows, and what a transition eases in it.
#[derive(Default)]
pub(super) struct Sheets {
    all: Vec<Sheet>,
    views: Vec<View>,
    eased: Vec<Eased>,
}

/// The page, a dialog or popover over it, or a box that moves in one of them.
struct Sheet {
    shows: Part,
    /// Where the box is in the page, in CSS pixels.
    frame: (f32, f32, f32, f32),
    sheet: uniform::Sheet<File>,
}

/// What a sheet shows.
enum Part {
    /// The page, with the colour behind it.
    Page([u8; 3]),
    Over(u32),
    Moving(Moving),
}

impl Part {
    /// The box, if it is not the page.
    fn node(&self) -> Option<u32> {
        match self {
            Self::Page(_) => None,
            Self::Over(node) => Some(*node),
            Self::Moving(moving) => Some(moving.node),
        }
    }
}

/// Makes the page of each scene, on the thread that has the engine.
pub(super) struct Painter {
    reader: uniform::Reader<File>,
    /// The file that the reader has of each source.
    files: HashMap<String, File>,
    scale: f32,
    /// The boxes with a motion that had tiles of their own, each with its generation.
    moved: HashSet<(u32, u32)>,
}

impl Painter {
    pub fn new(
        drawings: &vector::Catalogue,
        symbols: &HashMap<String, Arc<exact_vector::record::Record>>,
        scale: i32,
    ) -> Self {
        let mut vectors = uniform::Vectors::default();
        for (site, drawing) in drawings {
            vectors.insert(*site, drawing.as_ref().clone());
        }
        for (source, symbol) in symbols {
            let name = source.strip_prefix("symbol:").unwrap_or(source);
            vectors.symbol(name, |_| {
                let bytes = exact_vector::record::try_encode(symbol).ok()?;
                exact_vector::shapes::Drawing::read(&bytes).ok()
            });
        }
        Self {
            reader: uniform::Reader::new(vectors, fonts::letter),
            files: HashMap::new(),
            scale: scale.max(1) as f32,
            moved: HashSet::new(),
        }
    }

    /// The page without what the navigation hides, the `dialog` and the popovers that are open, and the
    /// boxes that move.
    pub fn read(
        &mut self,
        (scene, companion, nav): (&exact_scene::Snapshot, &TerminalCompanion, &Navigation),
        (controls, reorder, dialog): (
            &[Control],
            &HashMap<u32, ReorderPart>,
            Option<&worker::Modal>,
        ),
        rows: &[ImageNodeRow],
        cache: &raster::Cache,
        (palette, bits): (crate::paint::Palette, Option<impl Fn(u32) -> u32>),
    ) -> Sheets {
        let mut scene = Cow::Borrowed(scene);
        for (list, amount) in &nav.expand {
            scene.to_mut().extend_up(*list, *amount as f32);
        }
        let scene = &*scene;
        let reader = &mut self.reader;
        let sources = || rows.iter().flat_map(|row| pictures::sources(scene, row));
        let named = |source: &str| sources().any(|named| named == source);
        self.files.retain(|source, _| {
            let named = named(source);
            if !named {
                reader.forget(source);
            }
            named
        });
        let dark = palette.dark;
        // The last picture of an image that has nothing to show yet, as if its new source had it.
        let last = rows.iter().filter_map(|row| {
            let mut sources = pictures::sources(scene, row).filter(|source| !source.is_empty());
            let source = sources.next()?;
            let is_there = |source: &str| cache.file(source, dark).is_some();
            if self.files.contains_key(source) || is_there(source) || sources.any(is_there) {
                return None;
            }
            Some((source, cache.file(cache.last(scene, row)?, dark)?))
        });
        let last: Vec<_> = last.collect();
        let ready = sources().filter_map(|source| Some((source, cache.file(source, dark)?)));
        for (source, (file, size)) in ready.chain(last) {
            if self.files.get(source).is_some_and(|known| known.is(&file)) {
                continue;
            }
            self.files.insert(source.to_owned(), file.clone());
            match file {
                File::Still(_) => reader.picture(source, size, file),
                File::Drawing(..) => {
                    reader.reduced_picture(source, size, [i32::MAX as u32; 2], file)
                }
            }
        }
        let scheme = match palette.dark {
            true => Scheme::Dark,
            false => Scheme::Light,
        };
        // One with a target is the button that opens it.
        let pops = |meta: &TerminalNodeMeta| {
            let popover = meta.popover.as_ref();
            popover.is_some_and(|popover| popover.target.is_none())
        };
        let layer =
            |meta: &TerminalNodeMeta| pops(meta) || meta.semantic_tag.as_deref() == Some("dialog");
        let layers = companion.nodes.iter().filter(|(_, meta)| layer(meta));
        let layers = layers.map(|(node, _)| node).chain(&nav.hidden);
        let layers: Vec<u32> = layers.copied().collect();
        let links = controls.iter().filter(|c| !text::links(c).is_empty());
        let links = links.map(|c| {
            let bytes = text::links(c).iter().map(|(bytes, _)| bytes.clone());
            (c.target.node, bytes.collect(), c.palette.dark)
        });
        let colours = Colours {
            of: &colours(scene, companion, palette, nav),
            all: companion.has_colour_scopes() || nav.has_transparent(),
        };
        let popovers = controls
            .iter()
            .filter(|c| pops(&c.meta))
            .map(|c| c.target.node);
        let dialog = dialog.map(|modal| modal.target.node);
        let over: Vec<u32> = dialog.into_iter().chain(popovers).collect();
        let mut looks = looks(scene, (companion, controls), (palette, colours));
        let eased = eased::eased(scene, controls, &mut looks);
        let page = (scene, companion);
        let moving = self.moving(page, (controls, reorder), (&layers, &over), &looks);
        let views = controls.iter().filter(|c| views::shows(c));
        let views = views.filter_map(|c| {
            let node = c.target.node;
            let (x, y, ..) = scene.window_frame(node)?;
            Some(View {
                node,
                within: layer_of(scene, node, &layers),
                at: [x, y],
                covered: false,
            })
        });
        let mut views: Vec<_> = views.collect();
        let mut gtks: Vec<u32> = controls
            .iter()
            .filter(|c| !draws(c))
            .map(|c| c.target.node)
            .collect();
        gtks.sort_unstable();
        let line = worker::lines::colour(palette);
        let lines = bits.and_then(|bits| Some(RowLine::of_scene(scene, [line?; 2], bits)));
        let known = uniform::Known {
            layers: &layers,
            moving: &moving.iter().map(|box_| box_.node).collect::<Vec<_>>(),
            links: &links.collect::<Vec<_>>(),
            faded: &[],
            looks: &looks,
            lines: &lines.unwrap_or_default(),
            colours,
            posed: &[],
            raised: &[],
            over: &gtks,
            forced: None,
            framed: &views.iter().map(|view| view.node).collect::<Vec<_>>(),
        };
        let [red, green, blue, _] = palette.canvas().to_be_bytes();
        let parts = std::iter::once(Part::Page([red, green, blue]))
            .chain(over.into_iter().map(Part::Over))
            .chain(moving.into_iter().map(Part::Moving));
        let (reader, scale) = (&mut self.reader, self.scale);
        let read = parts.filter_map(|shows| {
            let top = shows.node();
            let sheet = match &shows {
                Part::Moving(Moving {
                    node, grows, by, ..
                }) => reader.read_posed(scene, *node, &known, scheme, scale * grows, *by),
                _ => reader.read(scene, top, &known, scheme, scale),
            };
            Some(Sheet {
                frame: top.map_or(Some(Default::default()), |top| scene.window_frame(top))?,
                sheet: sheet?,
                shows,
            })
        });
        let all: Vec<_> = read.collect();
        let places = all.iter().flat_map(|sheet| &sheet.sheet.page.apart);
        let covered = |node: &u32| gtks.binary_search(node).is_ok();
        let covered: HashSet<u32> = places.map(|place| place.node).filter(covered).collect();
        let covered = controls.iter().filter(|c| covered.contains(&c.target.node));
        views.extend(covered.filter_map(|c| {
            let node = c.target.node;
            let (x, y, ..) = scene.window_frame(node)?;
            Some(View {
                node,
                within: layer_of(scene, node, &layers),
                at: [x - c.rect.x as f32, y - c.rect.y as f32],
                covered: true,
            })
        }));
        Sheets { all, views, eased }
    }
}

/// The dialog or popover that a node is in, if it is not one itself.
fn layer_of(scene: &exact_scene::Snapshot, node: u32, layers: &[u32]) -> Option<u32> {
    let mut around = std::iter::successors(scene.parent(node), |node| scene.parent(*node));
    around.find(|node| layers.contains(node))
}

/// Each node's colours, as the host has them for the controls.
fn colours<'a>(
    scene: &'a exact_scene::Snapshot,
    companion: &'a exact_core_engine::TerminalCompanion,
    palette: crate::paint::Palette,
    nav: &'a Navigation,
) -> impl Fn(u32, Use, u32, [u32; 2]) -> Option<[u32; 2]> + 'a {
    let palettes = palette.each(scene, companion);
    move |node, of, role, own| {
        if matches!(of, Use::Ground | Use::Edge) && nav.transparent(node) {
            return Some([0; 2]);
        }
        let palette = palettes(node);
        if of == Use::Line && palette.contrast().is_some() {
            return None;
        }
        let role = palette.role(exact_scene::ColourRole::of(role)?);
        Some([role.unwrap_or_else(|| palette.pick(own)); 2])
    }
}

/// What the page shows otherwise under the pointer, with the keyboard's focus and while pressed, and
/// what the player can give another colour.
fn looks(
    scene: &exact_scene::Snapshot,
    (companion, controls): (&TerminalCompanion, &[Control]),
    (palette, colours): (crate::paint::Palette, Colours),
) -> Vec<Look> {
    let held = companion.nodes.iter();
    let held = held.filter_map(|(node, meta)| Some((*node, meta.held.as_deref()?)));
    let held = held.flat_map(|(node, held)| {
        [
            (State::Keyed, node, held.focus),
            (State::Held, node, held.press),
        ]
    });
    let mut looks = hovered(scene, colours);
    looks.extend(held.flat_map(|(state, node, row)| Look::of(scene, state, node, &row, colours)));
    for c in controls.iter().filter(|c| draws(c)) {
        let tints = c.motion.as_ref().map_or([false; 2], |m| m.tints());
        let others = [Other::Background([0; 2]), Other::Ink([0; 2])];
        let others = others.into_iter().zip(tints).filter(|(_, tints)| *tints);
        looks.extend(others.map(|(other, _)| Look::played(c.target.node, other)));
    }
    if palette.contrast().is_some() {
        // The system's colours replace the app's in each state too.
        looks.retain(|look| look.fades().is_some());
    }
    looks.sort_by_key(|look| look.node);
    looks
}

#[cfg(not(exact_tier2_text))]
compile_error!("the uniform renderer lays its own text out, which needs --cfg exact_tier2_text");

/// The lines of a text as the scene has them.
pub(super) fn lines(scene: &exact_scene::Snapshot, node: u32) -> String {
    let lines = scene.row::<exact_scene::GlyphLines>(node);
    lines.map_or_else(String::new, |(_, lines)| lines.clone())
}

/// Has the page say what the renderer reads: its text is measured in the fonts that are drawn, and a
/// symbol has the name of its drawing in the package.
pub(super) fn measure(engine: &mut CoreEngine) {
    engine.set_portable_symbols(true);
    engine.set_tier2_layout_factory(
        Box::new(|| {
            exact_core_layout::driver_all_with_inline(Rc::new(RefCell::new(fonts::shaper())))
        }),
        Box::new(()),
    );
}

/// The class of a widget that shows nothing but that it has the keyboard's focus.
pub(super) const DRAWN: &str = "exact-drawn";
const LOOKS: &str = ".exact-drawn { all: unset; } \
     exact-words.exact-drawn { color: alpha(@theme_selected_bg_color, 0.35); } \
     .exact-drawn:focus:focus-visible { outline: 2px solid @theme_selected_bg_color; outline-offset: 1px; }";

/// Whether the renderer draws what this control shows, so that its widget only takes input and speaks.
pub(super) fn draws(c: &Control) -> bool {
    let kind = matches!(
        c.kind,
        Kind::Box | Kind::Text | Kind::Image | Kind::Svg | Kind::Pressable | Kind::Scroll
    );
    kind && c.symbol.is_none() || views::shows(c)
}

glib::wrapper! {
    /// A widget that draws nothing.
    pub(super) struct Quiet(ObjectSubclass<QuietData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
pub(super) struct QuietData;

#[glib::object_subclass]
impl ObjectSubclass for QuietData {
    const NAME: &'static str = "ExactQuiet";
    type Type = Quiet;
    type ParentType = Widget;

    fn class_init(class: &mut Self::Class) {
        class.set_accessible_role(gtk4::AccessibleRole::Label);
    }
}
impl ObjectImpl for QuietData {}
impl WidgetImpl for QuietData {
    fn snapshot(&self, _: &gtk4::Snapshot) {}
}

pub(super) fn quiet() -> Widget {
    glib::Object::new::<Quiet>().upcast()
}

/// What the stages of a window share: one GPU queue, and what GTK has of the tiles.
struct Shared {
    view: uniform::View<File>,
    /// By the numbers of the tiles' textures.
    textures: HashMap<u32, gdk::Texture>,
    /// The next moment to let go of memory at, if nothing is drawn until then.
    rest: Option<glib::SourceId>,
}

impl Shared {
    fn open(name: &str) -> Result<Self, String> {
        let read = gdk::Display::default().map(|display| {
            let formats = display.dmabuf_formats();
            let formats = (0..formats.n_formats()).map(|at| formats.format(at));
            let ours = formats.filter(|(code, _)| *code == LayerMemory::FOURCC);
            ours.map(|(_, modifier)| modifier).collect()
        });
        let cache = glib::user_cache_dir().join(name);
        std::fs::create_dir_all(&cache).map_err(|why| why.to_string())?;
        let cache = cache.join("uniform.shaders");
        Ok(Self {
            view: uniform::View::open(cache, read.unwrap_or_default())?,
            textures: HashMap::new(),
            rest: None,
        })
    }

    fn forget(&mut self) {
        for gone in self.view.gone() {
            self.textures.remove(&gone);
        }
    }

    fn texture(&mut self, tile: uniform::Handle<uniform::TextureView>) -> Option<gdk::Texture> {
        if let Some(texture) = self.textures.get(&tile.index) {
            return Some(texture.clone());
        }
        let texture = texture(self.view.memory(tile)?)
            .map_err(|why| eprintln!("GTK cannot show a tile: {why}"))
            .ok()?;
        self.textures.insert(tile.index, texture.clone());
        Some(texture)
    }

    /// Lets go of memory a while after the last drawing.
    fn rest_later(this: &Rc<RefCell<Result<Self, String>>>) {
        let weak = Rc::downgrade(this);
        let rest = glib::timeout_add_local_once(REST, move || {
            let Some(shared) = weak.upgrade() else { return };
            let mut shared = shared.borrow_mut();
            let Ok(shared) = shared.as_mut() else { return };
            shared.rest = None;
            shared.view.rest();
            shared.forget();
        });
        if let Ok(shared) = &mut *this.borrow_mut() {
            shared.wake();
            shared.rest = Some(rest);
        }
    }

    fn wake(&mut self) {
        if let Some(rest) = self.rest.take() {
            rest.remove();
        }
    }
}

glib::wrapper! {
    /// Shows the tiles of the page, or of a dialog or popover, and those of what moves in it.
    pub(super) struct Stage(ObjectSubclass<StageData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

pub(super) struct StageData {
    /// Why there is no renderer, if there is none.
    shared: RefCell<Rc<RefCell<Result<Shared, String>>>>,
    surface: Cell<u32>,
    /// The colour behind the page. A dialog has its own.
    ground: Cell<Option<[u8; 3]>>,
    /// Whether there is something to show.
    shows: Cell<bool>,
    /// Where the page scrolls, if this shows all of it, and otherwise where in it the box is.
    page: glib::WeakRef<ScrolledWindow>,
    place: Cell<[f32; 2]>,
    /// The scrollers in the page by their nodes.
    scrollers: RefCell<HashMap<u32, glib::WeakRef<ScrolledWindow>>>,
    /// The elements whose states change the page.
    elements: RefCell<HashMap<u32, Element>>,
    /// Whether one of them can have another state than the page was drawn for.
    turned: Cell<bool>,
    /// The states that they were in,
    states: RefCell<Vec<(State, u32)>>,
    /// and what the player gave boxes.
    played: RefCell<Vec<Look>>,
    player: RefCell<Option<Rc<dyn Plays>>>,
    /// What a transition eases in the window, and where this last told the player to bring it.
    eased: RefCell<Rc<Vec<Eased>>>,
    ends: RefCell<Vec<End>>,
    parts: RefCell<Parts>,
    views: RefCell<Views>,
    /// What looks after each layout whether to draw again, while something can move or change colour.
    follows: Cell<bool>,
    told: RefCell<Option<(gdk::FrameClock, [glib::SignalHandlerId; 2])>>,
}

/// A widget that has an element's states, and what tells of them.
struct Element {
    widget: glib::WeakRef<Widget>,
    told: [glib::SignalHandlerId; 2],
}

impl Element {
    fn of(widget: &Widget, stage: &Stage) -> Self {
        let turn = {
            let stage = stage.downgrade();
            move || {
                if let Some(stage) = stage.upgrade() {
                    stage.imp().turned.set(true);
                    stage.queue_draw();
                    // The player hears of it before this is drawn.
                    if let Some(clock) = stage.frame_clock() {
                        clock.request_phase(gdk::FrameClockPhase::LAYOUT);
                    }
                }
            }
        };
        let too = turn.clone();
        Self {
            widget: widget.downgrade(),
            told: [
                widget.connect_state_flags_changed(move |_, _| turn()),
                widget.connect_css_classes_notify(move |_| too()),
            ],
        }
    }

    fn states(&self) -> impl Iterator<Item = State> {
        let widget = self.widget.upgrade();
        let has = |flag| {
            let widget = widget.as_ref();
            widget.is_some_and(|widget| widget.state_flags().contains(flag))
        };
        let states = [
            (State::Over, has(gtk4::StateFlags::PRELIGHT)),
            (
                State::Keyed,
                widget.as_ref().is_some_and(native::hover::keyed),
            ),
            (State::Held, has(gtk4::StateFlags::ACTIVE)),
        ];
        states
            .into_iter()
            .filter_map(|(state, on)| on.then_some(state))
    }

    fn close(self) {
        if let Some(widget) = self.widget.upgrade() {
            self.told
                .into_iter()
                .for_each(|told| widget.disconnect(told));
        }
    }
}

#[glib::object_subclass]
impl ObjectSubclass for StageData {
    const NAME: &'static str = "ExactUniformStage";
    type Type = Stage;
    type ParentType = Widget;

    fn new() -> Self {
        Self {
            shared: RefCell::new(Rc::new(RefCell::new(Err("it is not open yet".into())))),
            surface: Cell::default(),
            ground: Cell::default(),
            shows: Cell::default(),
            page: glib::WeakRef::new(),
            place: Cell::default(),
            scrollers: RefCell::default(),
            elements: RefCell::default(),
            turned: Cell::default(),
            states: RefCell::default(),
            played: RefCell::default(),
            player: RefCell::default(),
            eased: RefCell::default(),
            ends: RefCell::default(),
            parts: RefCell::default(),
            views: RefCell::default(),
            follows: Cell::default(),
            told: RefCell::default(),
        }
    }
}
impl ObjectImpl for StageData {}
impl WidgetImpl for StageData {
    fn realize(&self) {
        self.parent_realize();
        self.follow();
    }

    fn unrealize(&self) {
        self.unfollow();
        self.parent_unrealize();
    }

    fn snapshot(&self, snapshot: &gtk4::Snapshot) {
        let shared = self.shared.borrow().clone();
        let drawn = {
            let mut shared = shared.borrow_mut();
            match &mut *shared {
                Ok(shared) if self.shows.get() => {
                    shared.wake();
                    self.draw(shared, snapshot)
                }
                // A dialog leaves it to the page.
                Err(why) if self.page.upgrade().is_some() => return self.say(why, snapshot),
                _ => return,
            }
        };
        match drawn {
            Ok(false) => Shared::rest_later(&shared),
            Ok(true) => {
                self.obj().add_tick_callback(|stage, _| {
                    stage.queue_draw();
                    glib::ControlFlow::Break
                });
            }
            Err(why) => {
                eprintln!("The uniform renderer stopped: {why}");
                drop(shared.replace(Err(why)));
                self.obj().queue_draw();
            }
        }
    }
}

fn colour([red, green, blue]: [u8; 3]) -> gdk::RGBA {
    let part = |channel: u8| f32::from(channel) / 255.;
    gdk::RGBA::new(part(red), part(green), part(blue), 1.)
}

impl StageData {
    /// Says in the window why it shows nothing.
    fn say(&self, why: &str, snapshot: &gtk4::Snapshot) {
        let stage = self.obj();
        let text = format!("This app cannot draw on this computer: {why}");
        let layout = stage.create_pango_layout(Some(&text));
        layout.set_alignment(gtk4::pango::Alignment::Center);
        layout.set_width(stage.width().max(1) * gtk4::pango::SCALE);
        let down = (stage.height() - layout.pixel_size().1).max(0) / 2;
        snapshot.translate(&graphene::Point::new(0., down as f32));
        snapshot.append_layout(&layout, &stage.color());
    }

    /// Looks after each layout, once the player has moved the widgets, whether to draw again.
    fn follow(&self) {
        let stage = self.obj();
        let Some(clock) = stage.frame_clock().filter(|_| self.follows.get()) else {
            return self.unfollow();
        };
        if self.told.borrow().is_some() {
            return;
        }
        let weak = stage.downgrade();
        let told = clock.connect_local("layout", true, move |_| {
            let stage = weak.upgrade()?;
            let this = stage.imp();
            if this.turned.get() {
                this.ease();
            }
            let played = this.shown();
            let states = this.states.borrow();
            if *this.played.borrow() != played || this.parts.borrow().moved(&states, &played) {
                stage.queue_draw();
            }
            None
        });
        // GTK tells only the widgets around one that it has changed.
        let weak = stage.downgrade();
        let paints = clock.connect_before_paint(move |_| {
            let stage = weak.upgrade();
            let stage = stage.filter(|it| it.imp().views.borrow().covered().next().is_some());
            stage.iter().for_each(Stage::queue_draw);
        });
        self.told.replace(Some((clock, [told, paints])));
    }

    fn unfollow(&self) {
        if let Some((clock, told)) = self.told.take() {
            told.into_iter().for_each(|told| clock.disconnect(told));
        }
    }

    /// What nodes show in place of what the page and the states of elements say.
    fn shown(&self) -> Vec<Look> {
        let player = self.player.borrow();
        player.as_ref().map_or(vec![], |player| player.played())
    }

    /// The states that elements are in.
    fn now(&self) -> Vec<(State, u32)> {
        let elements = self.elements.borrow();
        let elements = elements.iter();
        let states =
            elements.flat_map(|(node, element)| element.states().map(|state| (state, *node)));
        states.collect()
    }

    /// Shows the box of a widget by itself, if it has tiles of its own.
    fn alone(&self, snapshot: &gtk4::Snapshot, widget: &Widget, scale: f32) -> bool {
        let parts = self.parts.borrow();
        let shared = self.shared.borrow().clone();
        let mut shared = shared.borrow_mut();
        let (Some(part), Ok(shared)) = (parts.of(widget), &mut *shared) else {
            return false;
        };
        let mut brush = Brush {
            shared,
            parts: &parts,
            views: &self.views.borrow(),
            states: &self.states.borrow(),
            played: &self.played.borrow(),
            window: scale,
            scale,
            by: [0.; 2],
        };
        brush.alone(snapshot, part, native::hollowed(widget));
        true
    }

    /// Whether to draw again for the next refresh.
    fn draw(&self, shared: &mut Shared, snapshot: &gtk4::Snapshot) -> Result<bool, String> {
        let (stage, surface) = (self.obj(), self.surface.get());
        let scale = stage.native().and_then(|n| n.surface());
        let scale = scale.map_or(1., |surface| surface.scale());
        let pixels = |side: i32| (f64::from(side) * scale).round() as u32;
        let size = Size {
            width: pixels(stage.width()),
            height: pixels(stage.height()),
        };
        if size.width == 0 || size.height == 0 {
            return Ok(false);
        }
        let at = |port: &ScrolledWindow, grows: f64| {
            [port.hadjustment(), port.vadjustment()]
                .map(|axis| (axis.value() * scale * grows).round() as i32)
        };
        let mut parts = self.parts.borrow_mut();
        parts.release(&mut shared.view);
        let surfaces = || std::iter::once((surface, 1.)).chain(parts.surfaces());
        for (node, port) in &*self.scrollers.borrow() {
            if let Some(port) = port.upgrade() {
                for (surface, grows) in surfaces() {
                    let by = at(&port, grows.into()).map(|by| -by);
                    shared.view.scroll(surface, *node, by);
                }
            }
        }
        let played = self.shown();
        if self.turned.take() || *self.played.borrow() != played {
            let states = self.now();
            for (surface, _) in surfaces() {
                shared.view.turn(surface, states.clone(), &played)?;
            }
            self.states.replace(states);
            self.played.replace(played);
        }
        let place = self.place.get();
        let place = place.map(|side| (f64::from(side) * scale).round() as i32);
        let corner = self.page.upgrade().map_or(place, |page| at(&page, 1.));
        let (ground, scale) = (self.ground.get(), scale as f32);
        let mut sights = vec![Sight {
            of: surface,
            size,
            corner,
            ground,
            shows: true,
            whole: false,
        }];
        parts.sights(&stage, &mut shared.view, scale, &mut sights);
        let busy = shared.view.refresh(&sights)?;
        shared.forget();
        if let Some(ground) = ground {
            let whole = rect([0, 0, size.width as i32, size.height as i32], scale);
            snapshot.append_color(&colour(ground), &whole);
        }
        snapshot.save();
        let back = corner.map(|by| -by as f32 / scale);
        snapshot.translate(&graphene::Point::new(back[0], back[1]));
        let mut brush = Brush {
            shared,
            parts: &parts,
            views: &self.views.borrow(),
            states: &self.states.borrow(),
            played: &self.played.borrow(),
            window: scale,
            scale,
            by: [0.; 2],
        };
        brush.draw(snapshot, surface, false);
        snapshot.restore();
        Ok(busy)
    }
}

/// A picture of a widget with what its stage draws for it. A box that has tiles of its own is alone in it,
/// and another one has the page behind it.
pub(super) fn image(widget: &Widget) -> Option<gdk::Paintable> {
    use graphene::{Point, Rect, Size};
    let stage = views::stage(widget)?;
    let native = widget.native()?;
    let scale = native.surface()?.scale() as f32;
    let [wide, high] = [widget.width(), widget.height()].map(|side| side as f32);
    let snapshot = gtk4::Snapshot::new();
    snapshot.scale(scale, scale);
    if !stage.imp().alone(&snapshot, widget, scale) {
        let at = stage.compute_point(widget, &Point::zero())?;
        snapshot.push_clip(&Rect::new(0., 0., wide, high));
        snapshot.translate(&at);
        let page = gtk4::WidgetPaintable::new(Some(&stage)).current_image();
        page.snapshot(&snapshot, stage.width().into(), stage.height().into());
        snapshot.translate(&Point::new(-at.x(), -at.y()));
        snapshot.pop();
    }
    let own = gtk4::WidgetPaintable::new(Some(widget)).current_image();
    own.snapshot(&snapshot, wide.into(), high.into());
    let node = snapshot.to_node()?;
    // The tiles are drawn again when the page changes, so this is a copy.
    let whole = node.bounds().round_extents();
    let texture = native.renderer()?.render_texture(node, Some(&whole));
    let copy = gtk4::Snapshot::new();
    copy.append_texture(&texture, &whole.scale(1. / scale, 1. / scale));
    copy.to_paintable(Some(&Size::new(wide, high)))
}

/// The CSS pixels of device pixels.
fn rect(edges: [i32; 4], scale: f32) -> graphene::Rect {
    let [x, y, to_x, to_y] = edges.map(|edge| edge as f32 / scale);
    graphene::Rect::new(x, y, to_x - x, to_y - y)
}

/// Cuts what comes after this in the snapshot, and gives how often to pop that.
fn cut(snapshot: &gtk4::Snapshot, clip: [i32; 4], round: Option<&Shape>, scale: f32) -> usize {
    if let Some(shape) = round {
        let [left, top, right, bottom] = shape.edges.map(|edge| edge / scale);
        let bounds = graphene::Rect::new(left, top, right - left, bottom - top);
        let corner = |at: usize| {
            let radius = [shape.corners.x[at], shape.corners.y[at]].map(|side| side / scale);
            graphene::Size::new(radius[0], radius[1])
        };
        let round = gsk::RoundedRect::new(bounds, corner(0), corner(1), corner(2), corner(3));
        snapshot.push_rounded_clip(&round);
    }
    snapshot.push_clip(&rect(clip, scale));
    1 + usize::from(round.is_some())
}

fn show(
    snapshot: &gtk4::Snapshot,
    layer: &Layer,
    scale: f32,
    mut texture: impl FnMut(uniform::Handle<uniform::TextureView>) -> Option<gdk::Texture>,
) {
    let cuts = cut(snapshot, layer.clip, layer.round.as_ref(), scale);
    for tile in &layer.tiles {
        let [left, top] = layer.offset;
        let [x, y, to_x, to_y] = tile.edges;
        let bounds = rect([x + left, y + top, to_x + left, to_y + top], scale);
        match tile.shows {
            Shows::Colour(rgb) => snapshot.append_color(&colour(rgb), &bounds),
            Shows::Drawn(view) => {
                if let Some(texture) = texture(view) {
                    snapshot.append_texture(&texture, &bounds);
                }
            }
        }
    }
    (0..cuts).for_each(|_| snapshot.pop());
}

fn texture(memory: &Memory) -> Result<gdk::Texture, String> {
    let memory = match memory {
        Memory::Shared(memory) => memory,
        Memory::Copied([width, height], pixels) => {
            let format = gdk::MemoryFormat::R8g8b8a8Premultiplied;
            let row = *width as usize * 4;
            let (width, height) = (*width as i32, *height as i32);
            let pixels = glib::Bytes::from_owned(pixels.clone());
            return Ok(gdk::MemoryTexture::new(width, height, format, &pixels, row).upcast());
        }
    };
    let display = gdk::Display::default().ok_or("no display")?;
    let [width, height] = memory.size();
    let mut builder = gdk::DmabufTextureBuilder::new()
        .set_display(&display)
        .set_width(width)
        .set_height(height)
        .set_fourcc(LayerMemory::FOURCC)
        .set_modifier(memory.modifier())
        .set_premultiplied(true);
    let planes: Vec<_> = memory.planes().collect();
    builder = builder.set_n_planes(planes.len() as u32);
    for (plane, (offset, stride)) in (0..).zip(planes) {
        builder = builder.set_offset(plane, offset).set_stride(plane, stride);
        // SAFETY: As below.
        builder = unsafe { builder.set_fd(plane, std::os::fd::AsRawFd::as_raw_fd(&memory.fd())) };
    }
    let kept = memory.clone();
    // SAFETY: The file is open until the texture is gone, as the closure owns the memory that has it.
    let texture = unsafe { builder.build_with_release_func(move || drop(kept)) };
    texture.map_err(|why| why.to_string())
}

impl Stage {
    fn on(shared: Rc<RefCell<Result<Shared, String>>>) -> Self {
        let stage: Self = glib::Object::new();
        stage.set_can_target(false);
        stage.set_accessible_role(gtk4::AccessibleRole::Presentation);
        if let Ok(shared) = &mut *shared.borrow_mut() {
            stage.imp().surface.set(shared.view.surface());
        }
        stage.imp().shared.replace(shared);
        stage
    }

    /// The stage behind `page`, which scrolls the whole page of the app `name`.
    pub fn new(name: &str, page: &ScrolledWindow) -> Self {
        let shared = Shared::open(name);
        if let Err(why) = &shared {
            eprintln!("The uniform renderer cannot draw: {why}");
        }
        if let Some(display) = gdk::Display::default() {
            let looks = gtk4::CssProvider::new();
            looks.load_from_string(LOOKS);
            let priority = gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION;
            gtk4::style_context_add_provider_for_display(&display, &looks, priority);
        }
        let stage = Self::on(Rc::new(RefCell::new(shared)));
        stage.imp().page.set(Some(page));
        stage.follow(page);
        stage
    }

    /// Draws again when a scroller moves.
    fn follow(&self, port: &ScrolledWindow) {
        for axis in [port.hadjustment(), port.vadjustment()] {
            let stage = self.downgrade();
            axis.connect_value_changed(move |_| {
                stage.upgrade().iter().for_each(|stage| stage.queue_draw());
            });
        }
    }

    /// Shows a sheet with the boxes that move in it. `widget` gives those of the elements.
    fn show(&self, sheet: Sheet, moving: Vec<Moves>, widget: impl Fn(u32) -> Option<Widget>) {
        let stage = self.imp();
        let (x, y, width, height) = sheet.frame;
        match sheet.shows {
            Part::Page(ground) => stage.ground.set(Some(ground)),
            _ => {
                stage.place.set([x, y]);
                self.set_size_request(width.ceil() as i32, height.ceil() as i32);
            }
        }
        let sheets = std::iter::once(&sheet.sheet).chain(moving.iter().map(|(.., sheet)| sheet));
        let changes: Vec<_> = sheets.flat_map(|sheet| &sheet.page.changes).collect();
        let tints = changes
            .iter()
            .any(|change| change.look.state == State::Played);
        let states = changes
            .iter()
            .filter(|change| change.look.state != State::Played);
        let mut elements: Vec<_> = states.map(|change| change.look.element).collect();
        for (moving, ..) in &moving {
            elements.extend(moving.fades.iter().map(|(_, element, _)| *element));
        }
        self.elements(elements, &widget);
        stage.ease();
        let played = stage.shown();
        let mut parts = stage.parts.borrow_mut();
        if let Ok(shared) = &mut *stage.shared.borrow().borrow_mut() {
            match shared.view.show(stage.surface.get(), sheet.sheet, &played) {
                Ok(()) => stage.shows.set(true),
                Err(why) => eprintln!("The uniform renderer cannot show the page: {why}"),
            }
            parts.take(&mut shared.view, moving, &widget, (self, &played));
        }
        stage.played.replace(played);
        let eases = !stage.ends.borrow().is_empty();
        let covers = stage.views.borrow().covered().next().is_some();
        stage
            .follows
            .set(tints || eases || covers || !parts.is_empty());
        stage.follow();
        self.queue_draw();
    }

    /// Takes the scrollers that the page has now.
    fn scrollers<'a>(&self, ports: impl Iterator<Item = (u32, &'a ScrolledWindow)>) {
        let mut scrollers = self.imp().scrollers.borrow_mut();
        let mut before = std::mem::take(&mut *scrollers);
        for (node, port) in ports {
            let same = |old: &glib::WeakRef<_>| old.upgrade().as_ref() == Some(port);
            let same = before.remove(&node).filter(same).unwrap_or_else(|| {
                self.follow(port);
                port.downgrade()
            });
            scrollers.insert(node, same);
        }
    }

    /// Takes the widgets of the elements whose states change the page.
    fn elements(&self, changing: Vec<u32>, widget: &impl Fn(u32) -> Option<Widget>) {
        let mut elements = self.imp().elements.borrow_mut();
        let mut before = std::mem::take(&mut *elements);
        for node in changing {
            if elements.contains_key(&node) {
                continue;
            }
            let Some(widget) = widget(node) else {
                continue;
            };
            let old = before.remove(&node);
            let element = match old {
                Some(old) if old.widget.upgrade().as_ref() == Some(&widget) => old,
                old => {
                    old.into_iter().for_each(Element::close);
                    Element::of(&widget, self)
                }
            };
            elements.insert(node, element);
        }
        before.into_values().for_each(Element::close);
        self.imp().turned.set(!elements.is_empty());
    }

    fn close(&self) {
        let stage = self.imp();
        for (_, element) in stage.elements.borrow_mut().drain() {
            element.close();
        }
        stage.views.borrow_mut().take(std::iter::empty(), |_| None);
        stage.eased.take();
        stage.ease();
        if let Ok(shared) = &mut *stage.shared.borrow().borrow_mut() {
            stage.parts.borrow_mut().close(&mut shared.view);
            shared.view.close(stage.surface.get());
            shared.forget();
        }
        if let Some(around) = self.parent().and_downcast::<Fixed>() {
            around.remove(self);
        }
    }
}

/// The stages of a window.
pub(super) struct Stages {
    pub page: Stage,
    /// Those of the dialogs and popovers that are open, by their nodes.
    over: RefCell<HashMap<u32, Stage>>,
}

impl Stages {
    /// `player` is that of the window, if it has one.
    pub fn new(page: Stage, player: Option<Rc<dyn Plays>>) -> Self {
        page.imp().player.replace(player);
        Self {
            page,
            over: Default::default(),
        }
    }

    /// Has GTK put the tiles together with Vulkan too, where a GPU draws them. GTK's renderer for
    /// OpenGL compiles its shaders at each start, but is the faster one without a GPU. The window
    /// takes its renderer as it opens. GTK reads this name before `GSK_RENDERER`, which would also
    /// pass to the programs that the app starts, and takes another renderer if this one fails.
    pub fn prefer_vulkan(&self) {
        use glib::object::ObjectType;
        let shared = self.page.imp().shared.borrow();
        let mut shared = shared.borrow_mut();
        let gpu = shared.as_mut().is_ok_and(|shared| shared.view.has_gpu());
        if !gpu || std::env::var_os("GSK_RENDERER").is_some() {
            return;
        }
        let Some(display) = gdk::Display::default() else {
            return;
        };
        // SAFETY: The display is alive, and GTK only reads the name, which is a constant.
        unsafe {
            glib::gobject_ffi::g_object_set_data(
                display.as_ptr().cast(),
                c"gsk-renderer".as_ptr(),
                c"vulkan".as_ptr().cast_mut().cast(),
            );
        }
    }

    /// Shows each sheet, those over the page in the widgets of their boxes, and in `card` that of the
    /// dialog.
    pub fn present(
        &self,
        Sheets {
            all,
            mut views,
            eased,
        }: Sheets,
        (dialog, card): (Option<u32>, &native::DialogSlot),
        shown: &HashMap<Target, Native>,
    ) {
        let ports = shown.iter();
        let ports = ports.filter_map(|(t, n)| Some((t.node, &n.scroll.as_ref()?.window)));
        let widget = |node: u32| {
            let (_, native) = shown.iter().find(|(target, _)| target.node == node)?;
            Some(native.widget.clone())
        };
        let around = |node: u32| match dialog == Some(node) {
            true => Some(card.popup().clone()),
            false => widget(node)?.downcast().ok(),
        };
        let mut over = self.over.borrow_mut();
        over.retain(|node, stage| {
            let mut sheets = all.iter();
            let open = sheets.any(|it| matches!(it.shows, Part::Over(open) if open == *node));
            let open = open && stage.parent() == around(*node).map(|around| around.upcast());
            if !open {
                stage.close();
            }
            open
        });
        let (mut own, mut moving) = (vec![], vec![]);
        for sheet in all {
            let Sheet {
                shows,
                frame,
                sheet,
            } = sheet;
            match shows {
                Part::Moving(it) => moving.push((it, frame, sheet)),
                shows => own.push(Sheet {
                    shows,
                    frame,
                    sheet,
                }),
            }
        }
        let eased = Rc::new(eased);
        for sheet in own {
            let node = sheet.shows.node();
            let stage = match node {
                None => &self.page,
                Some(node) => {
                    let Some(around) = around(node) else { continue };
                    over.entry(node).or_insert_with(|| {
                        let page = self.page.imp();
                        let stage = Stage::on(page.shared.borrow().clone());
                        stage.imp().player.replace(page.player.borrow().clone());
                        around.put(&stage, 0., 0.);
                        // Behind what takes the input.
                        stage.insert_before(&around, around.first_child().as_ref());
                        stage
                    })
                }
            };
            stage.imp().eased.replace(eased.clone());
            stage.scrollers(ports.clone());
            let inside = views.extract_if(.., |view| view.within == node);
            stage.imp().views.borrow_mut().take(inside, widget);
            let inside = moving.extract_if(.., |(it, ..)| it.within == node);
            stage.show(sheet, inside.collect(), widget);
        }
    }
}
