//! The videos of a GTK window (LLP 1042). An element keeps its player while it is mounted.
#[cfg(all(test, feature = "reads", feature = "context-menus"))]
mod feed_tests;
#[cfg(all(
    test,
    feature = "activity-trial",
    feature = "context-menus",
    feature = "signed-live"
))]
mod pair_tests;
mod player;
mod stream;
#[cfg(test)]
pub(super) mod stream_tests;
#[cfg(test)]
mod tests;
use super::{raster, worker::Target, Action, Control};
use exact_core_engine::{CoreEngine, VideoFacts};
use exact_plan::EventKind;
use exact_scene::{Paint, Snapshot};
use futures_channel::mpsc::unbounded;
use futures_util::{future::ready, Stream, StreamExt};
use gtk4::{cairo, gdk, gio, glib, graphene, prelude::*, subclass::prelude::*, Overflow, Widget};
use player::{Player, Said};
use std::{
    cell::{Cell, RefCell},
    sync::{mpsc::Sender, Arc, Mutex},
};
pub(super) use stream::Rates;
use stream::{Guide, Room};

/// What the app asks of a video.
pub(super) struct Packet {
    pub(super) facts: VideoFacts,
    /// Whether the window may read the address.
    pub(super) permitted: bool,
    pub(super) poster: Option<raster::Photo>,
    fit: u32,
    /// The widths of the top, right, bottom and left border, which the picture leaves free.
    edges: [f32; 4],
    /// Whether the video has an action for `timeupdate`.
    ticks: bool,
}

impl Packet {
    pub fn read(
        engine: &CoreEngine,
        scene: &Snapshot,
        companion: &exact_core_engine::TerminalCompanion,
        node: u32,
        sources: &exact_linux_api::videos::Sources,
    ) -> Option<Box<Self>> {
        let facts = companion.videos.get(&node)?.clone();
        let edges = |(p, _): &(Paint, _)| [p.top, p.right, p.bottom, p.left];
        Some(Box::new(Self {
            permitted: sources.permit(&facts.source),
            poster: None,
            facts,
            fit: companion.node(node).map_or(0, |meta| meta.object_fit),
            edges: scene.row::<Paint>(node).map_or([0.; 4], edges),
            ticks: engine.video_hears(node, EventKind::Timeupdate),
        }))
    }
}

/// What a player tells its app.
pub(super) struct Event {
    pub(super) target: Target,
    pub(super) source: String,
    pub(super) kind: EventKind,
    pub(super) time: Option<f64>,
}

impl Event {
    fn key(&self) -> (u32, u32) {
        (self.target.node, self.target.generation)
    }

    pub fn apply(self, engine: &mut CoreEngine) -> Result<(), String> {
        engine.video_event(self.key(), &self.source, self.kind, self.time)
    }

    #[cfg(feature = "origin")]
    pub fn collect(self, engine: &mut exact_engine_origin::Collecting) -> Result<(), String> {
        engine.video_event(self.key(), &self.source, self.kind, self.time)
    }
}

/// Keeps what the videos of a replaced page say from the next page, which can give its video the
/// same node and generation.
#[derive(Default)]
pub(super) struct Fence {
    /// The last visit of a screen that expired or of a release that an update replaced.
    retired: u64,
    /// What the videos said since the page froze for an update. A change of the page would end the
    /// update.
    #[cfg(feature = "signed-live")]
    held: Option<Vec<Box<Event>>>,
}

impl Fence {
    #[cfg(any(feature = "account", feature = "signed-live"))]
    pub fn retire(&mut self, visit: u64) {
        self.retired = visit;
        #[cfg(feature = "signed-live")]
        {
            self.held = None;
        }
    }

    #[cfg(feature = "signed-live")]
    pub fn freeze(&mut self) {
        self.held = Some(Vec::new());
    }

    /// The page goes on without the update and hears what its videos said.
    #[cfg(feature = "signed-live")]
    pub fn resume(&mut self) -> impl Iterator<Item = Action> {
        let held = self.held.take();
        held.into_iter().flatten().map(Action::Played)
    }

    /// Returns the event if the page hears it now.
    pub fn pass(&mut self, event: Box<Event>) -> Option<Action> {
        if event.target.visit <= self.retired {
            return None;
        }
        #[cfg(feature = "signed-live")]
        if let Some(held) = &mut self.held {
            held.push(event);
            return None;
        }
        Some(Action::Played(event))
    }
}

/// Hands the newest item to another thread. It replaces one that nobody has taken, so a window that
/// takes none holds one picture and not all of them.
fn newest<T>() -> (impl Fn(T), impl Stream<Item = T> + Unpin) {
    let slot = Arc::new(Mutex::new(None));
    let (told, hears) = unbounded();
    let taken = slot.clone();
    let give = move |item| {
        if slot.lock().unwrap().replace(item).is_none() {
            let _ = told.unbounded_send(());
        }
    };
    let next = hears.filter_map(move |()| ready(taken.lock().unwrap().take()));
    (give, next)
}

glib::wrapper! {
    /// Shows the last picture of a video.
    pub(super) struct View(ObjectSubclass<ViewData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
pub(super) struct ViewData {
    app: RefCell<Option<Sender<Action>>>,
    /// A video without an address, or with one that the window may not read, has no player.
    player: RefCell<Option<(VideoFacts, Option<Player>)>>,
    /// Chooses the renditions of the player's stream.
    guide: RefCell<Guide>,
    rates: RefCell<Rates>,
    picture: RefCell<Option<gdk::Texture>>,
    /// The video has played or moved, so its own picture shows in place of the poster.
    began: Cell<bool>,
    poster: RefCell<Poster>,
    /// How many players the view has had. The pictures of an older one no longer show.
    opened: Cell<u32>,
    fit: Cell<u32>,
    edges: Cell<[f32; 4]>,
    /// The size of the box, borders included.
    size: Cell<(i32, i32)>,
}

/// The poster as the box shows it.
#[derive(Default)]
struct Poster {
    drawing: raster::Drawing,
    /// The size of the box, the pixels of the screen in one of its own, and the dark look.
    place: ((i32, i32), i32, bool),
    drawn: Option<cairo::ImageSurface>,
}

#[glib::object_subclass]
impl ObjectSubclass for ViewData {
    const NAME: &'static str = "ExactVideo";
    type Type = View;
    type ParentType = Widget;
}
impl ObjectImpl for ViewData {}
impl WidgetImpl for ViewData {
    fn snapshot(&self, frame: &gtk4::Snapshot) {
        // The stage of the uniform renderer shows it.
        if !cfg!(feature = "uniform") {
            self.obj().paint(frame);
        }
    }
}

impl View {
    pub fn paint(&self, frame: &gtk4::Snapshot) {
        let (view, data) = (self, self.imp());
        let [top, right, bottom, left] = data.edges.get();
        let (w, h) = (
            view.width() as f32 - left - right,
            view.height() as f32 - top - bottom,
        );
        if let Some(drawn) = data
            .poster
            .borrow()
            .drawn
            .as_ref()
            .filter(|_| !data.began.get())
        {
            let cr = frame.append_cairo(&graphene::Rect::new(left, top, w, h));
            cr.translate(left.into(), top.into());
            let (wide, high) = (f64::from(drawn.width()), f64::from(drawn.height()));
            cr.scale(f64::from(w) / wide, f64::from(h) / high);
            let _ = cr
                .set_source_surface(drawn, 0., 0.)
                .and_then(|_| cr.paint());
            return;
        }
        let Some(picture) = &*data.picture.borrow() else {
            return;
        };
        let size = [picture.width(), picture.height()].map(f64::from);
        let place = crate::frame::image_box(data.fit.get(), w as i32, h as i32, size[0], size[1]);
        let [x, y, width, height] = place.map(|n| n as f32);
        frame.push_clip(&graphene::Rect::new(left, top, w, h));
        frame.append_texture(
            picture,
            &graphene::Rect::new(left + x, top + y, width, height),
        );
        frame.pop();
    }

    /// Draws the view again, or the stage that shows it.
    fn redraw(&self) {
        self.queue_draw();
        #[cfg(feature = "uniform")]
        super::uniform::redraw(self);
    }

    pub fn new(app: Sender<Action>, rates: Rates) -> Self {
        let view: Self = glib::Object::new();
        view.set_overflow(Overflow::Hidden);
        view.imp().app.replace(Some(app));
        view.imp().rates.replace(rates);
        view.connect_scale_factor_notify(|view| view.imp().guide.borrow().fit(view.room()));
        view
    }

    pub fn apply(&self, c: &Control, sources: &mut raster::Sources) {
        let Some(packet) = &c.video else { return };
        let data = self.imp();
        let framed = data.fit.replace(packet.fit) != packet.fit
            || data.edges.replace(packet.edges) != packet.edges;
        if framed {
            self.redraw();
        }
        let size = (c.rect.w, c.rect.h);
        if data.size.replace(size) != size || framed {
            data.guide.borrow().fit(self.room());
        }
        let mut player = data.player.borrow_mut();
        match &mut *player {
            Some((facts, player)) if facts.source == packet.facts.source => {
                if *facts != packet.facts {
                    facts.clone_from(&packet.facts);
                    if let Some(player) = player {
                        player.follow(packet.facts.clone());
                    }
                }
            }
            player => {
                data.picture.replace(None);
                data.began.set(false);
                self.redraw();
                *player = Some((packet.facts.clone(), self.open(c, packet)));
            }
        }
        self.show_poster(c, packet, sources);
    }

    pub fn seek(&self, second: f64) {
        if let Some((_, Some(player))) = &*self.imp().player.borrow() {
            player.seek(second);
        }
    }

    fn room(&self) -> Room {
        let data = self.imp();
        let ([top, right, bottom, left], (w, h)) = (data.edges.get(), data.size.get());
        let pixels = |length: i32, edges: f32| {
            ((length as f32 - edges).max(0.) * self.scale_factor() as f32).round() as u32
        };
        Room {
            size: (pixels(w, left + right), pixels(h, top + bottom)),
            fit: data.fit.get(),
        }
    }

    fn show_poster(&self, c: &Control, packet: &Packet, sources: &mut raster::Sources) {
        let mut poster = self.imp().poster.borrow_mut();
        let Some(photo) = packet.poster.as_ref().filter(|_| !self.imp().began.get()) else {
            if poster.drawn.is_some() {
                *poster = Poster::default();
                self.redraw();
            }
            return;
        };
        let [top, right, bottom, left] = packet.edges;
        let size = (
            c.rect.w - (left + right) as i32,
            c.rect.h - (top + bottom) as i32,
        );
        let (scale, dark) = (self.scale_factor(), c.palette.dark);
        let place = (size, scale, dark);
        let moved = std::mem::replace(&mut poster.place, place) != place;
        if !poster.drawing.changed(photo) && !moved {
            return;
        }
        let device = (size.0 * scale, size.1 * scale);
        poster.drawn = (size.0 > 0 && size.1 > 0)
            .then(|| photo.compose(size, device, sources, dark, self.color()))
            .flatten();
        self.redraw();
    }

    fn open(&self, c: &Control, packet: &Packet) -> Option<Player> {
        let source = &packet.facts.source;
        let number = self.imp().opened.get() + 1;
        self.imp().opened.set(number);
        if source.is_empty() {
            return None;
        }
        let app = self.imp().app.borrow().clone().unwrap();
        let (target, told) = (c.target, source.clone());
        let tell = move |kind, time| {
            let _ = app.send(Action::Played(Box::new(Event {
                target,
                source: told.clone(),
                kind,
                time,
            })));
        };
        if !packet.permitted {
            eprintln!("exact: video {source}: the app reads nothing from this server");
            tell(EventKind::Error, None);
            return None;
        }
        let uri = match exact_linux_api::read_url(source) {
            true => source.clone(),
            false => {
                let file = std::env::current_exe().unwrap_or_default();
                let file = file.with_file_name(source);
                glib::filename_to_uri(file, None).map_or(String::new(), Into::into)
            }
        };
        // A person can pay for each byte of a metered connection.
        let best = packet.facts.best && !gio::NetworkMonitor::default().is_network_metered();
        let guide = Guide::new(self.room(), best, self.imp().rates.borrow().clone());
        self.imp().guide.replace(guide.clone());
        let (show, mut pictures) = newest();
        let ticks = packet.ticks;
        let player = Player::open(uri, guide, packet.facts.clone(), move |said| match said {
            Said::Picture(picture) => {
                let ((w, h), format) = (picture.size, gdk::MemoryFormat::R8g8b8x8);
                let shown = gdk::MemoryTexture::new(w, h, format, &picture.rgbx, picture.stride);
                show((shown, picture.opens));
            }
            Said::Event(EventKind::Timeupdate, _) if !ticks => {}
            Said::Event(kind, time) => tell(kind, time),
        });
        let view = self.downgrade();
        glib::MainContext::default().spawn_local(async move {
            while let Some((picture, opens)) = pictures.next().await {
                let Some(view) = view.upgrade().filter(|v| v.imp().opened.get() == number) else {
                    return;
                };
                view.imp().picture.replace(Some(picture.upcast()));
                if !opens {
                    view.imp().began.set(true);
                    view.imp().poster.take();
                }
                view.redraw();
            }
        });
        Some(player)
    }
}
