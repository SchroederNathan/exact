//! The boxes that move, fade or hide by themselves. Each has tiles of its own, which the stage shows
//! where GTK has the box's widget.
use super::*;
use exact_core_engine::{ReorderPart, TerminalCompanion};
use exact_scene::Snapshot;
use graphene::{Point, Rect};
use uniform::Place;

/// How many boxes can have tiles of their own. A page shows more of them where they do not move.
const MOST: usize = 256;
/// Up to how many times as long as the window a box is one tile.
const WHOLE: f32 = 1.5;

/// Such a box, as the worker knows it.
pub(super) struct Moving {
    pub node: u32,
    /// The dialog or popover that it is in.
    pub within: Option<u32>,
    /// Where the layout puts its widget in the one around it.
    rest: (i32, i32),
    opacity: f32,
    /// Its opacity while elements are in states.
    pub fades: Vec<(State, u32, f32)>,
    /// The player gives the widget that opacity.
    eased: bool,
    /// How many times as large as its layout it is where it rests. Its tiles have that size.
    pub grows: f32,
    /// How far they have it from its place in the page, so that its corner is that of a pixel.
    pub by: [f32; 2],
}

/// One, where the page has it and its sheet.
pub(super) type Moves = (Moving, (f32, f32, f32, f32), uniform::Sheet<File>);

impl Painter {
    /// The boxes that have tiles of their own, in paint order. A box that can move keeps them once it
    /// has moved.
    pub(super) fn moving(
        &mut self,
        (scene, companion): (&Snapshot, &TerminalCompanion),
        (controls, reorder): (&[Control], &HashMap<u32, ReorderPart>),
        (layers, open): (&[u32], &[u32]),
        looks: &[Look],
    ) -> Vec<Moving> {
        let scale = self.scale;
        let before = std::mem::take(&mut self.moved);
        // The host takes away what a server's region has in it when the server's widgets come.
        #[cfg(feature = "showcase")]
        let stands_in = |c: &&Control| {
            let around = scene.parent(c.target.node);
            let mut regions = controls.iter().filter(|c| c.region.is_some());
            regions.any(|region| Some(region.target.node) == around)
        };
        #[cfg(not(feature = "showcase"))]
        let stands_in = |_: &&Control| false;
        let moves = |c: &&Control| {
            let motion = c.motion.as_deref();
            c.meta.has_gesture
                || c.sticky.is_some()
                || c.pinned
                || c.hover.as_ref().is_some_and(|hover| hover.scales())
                || motion.is_some_and(|motion| motion.moves(c.meta.opacity))
                || motion.is_some() && before.contains(&(c.target.node, c.target.generation))
                || matches!(reorder.get(&c.target.node), Some(ReorderPart::Row { .. }))
                || stands_in(c)
        };
        let drawn = |c: &&Control| draws(c) && !layers.contains(&c.target.node);
        let moving = controls.iter().filter(drawn).filter(moves);
        let mut moving: HashSet<u32> = moving.map(|c| c.target.node).collect();
        let views = controls.iter().filter(|c| views::shows(c) || !draws(c));
        let views: Vec<_> = views.map(|c| c.target.node).collect();
        if moving.is_empty() && views.is_empty() {
            return vec![];
        }
        // What fades in the page is put together there, with nothing of a box that has its own tiles.
        let fades = |node: &u32| {
            let meta = companion.nodes.get(node);
            meta.is_some_and(|meta| meta.opacity < 1.)
                || looks.iter().any(|look| look.fades() == Some(*node))
        };
        let around = |node: u32| {
            std::iter::successors(scene.parent(node), |node| scene.parent(*node))
                .take_while(|node| !layers.contains(node))
        };
        for node in moving.clone() {
            moving.extend(around(node).filter(fades));
        }
        for node in views {
            moving.extend(std::iter::once(node).chain(around(node)).filter(fades));
        }
        let grown = controls.iter().filter_map(|c| {
            let grows = c.motion.as_ref()?.grows();
            (grows > 1.).then_some((c.target.node, grows))
        });
        let grown: HashMap<u32, f32> = grown.collect();
        let own = controls.iter().filter(drawn);
        let own = own.filter(|c| moving.contains(&c.target.node)).take(MOST);
        let own = own.filter_map(|c| {
            let node = c.target.node;
            let within = layer_of(scene, node, layers);
            if within.is_some_and(|within| !open.contains(&within)) {
                return None;
            }
            if c.motion.is_some() {
                self.moved.insert((node, c.target.generation));
            }
            let looks = looks.iter().filter(|look| look.node == node);
            let fades = looks.filter_map(|look| match look.other {
                Other::Opacity(opacity) => Some((look.state, look.element, opacity)),
                _ => None,
            });
            let inside = std::iter::once(node).chain(around(node));
            let grows: f32 = inside.filter_map(|node| grown.get(&node)).product();
            let (left, top, ..) = scene.window_frame(node)?;
            let by = |at: f32| {
                let pixel = at * scale * grows;
                (pixel.round() - pixel) / (scale * grows)
            };
            Some(Moving {
                node,
                within,
                rest: (c.rect.x, c.rect.y),
                opacity: c.meta.opacity,
                fades: fades.collect(),
                eased: (c.motion.as_ref())
                    .is_some_and(|motion| motion.passes(exact_motion::Property::Opacity)),
                grows,
                by: match grows > 1. {
                    true => [left, top].map(by),
                    false => [0.; 2],
                },
            })
        });
        own.collect()
    }
}

/// Such a box in a window.
pub(super) struct Part {
    pub surface: u32,
    moving: Moving,
    /// Where its tiles have it.
    at: [f32; 2],
    widget: glib::WeakRef<Widget>,
    told: [glib::SignalHandlerId; 3],
    /// How it was shown last, and by which surface in which place.
    shown: Cell<Option<Pose>>,
    home: Cell<Option<(u32, Place)>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Pose {
    /// The matrix from its place in the page.
    to: [f32; 6],
    opacity: f32,
    /// Whether only what is in it shows.
    hollow: bool,
}

impl Part {
    fn of(moving: Moving, at: [f32; 2], widget: &Widget, surface: u32, stage: &Stage) -> Self {
        let draw = || {
            let stage = stage.downgrade();
            move |_: &Widget| {
                if let Some(stage) = stage.upgrade() {
                    stage.queue_draw();
                }
            }
        };
        Self {
            surface,
            moving,
            at,
            widget: widget.downgrade(),
            told: [
                widget.connect_opacity_notify(draw()),
                widget.connect_map(draw()),
                widget.connect_unmap(draw()),
            ],
            shown: Cell::default(),
            home: Cell::default(),
        }
    }

    fn is_of(&self, widget: &Widget) -> bool {
        self.widget.upgrade().as_ref() == Some(widget)
    }

    /// Whether its widget is still in a window, as while it plays an exit.
    fn stays(&self) -> bool {
        self.widget.upgrade().is_some_and(|w| w.root().is_some())
    }

    fn close(self, view: &mut uniform::View<File>) {
        view.close(self.surface);
        if let Some(widget) = self.widget.upgrade() {
            let told = self.told.into_iter();
            told.for_each(|told| widget.disconnect(told));
        }
    }

    /// How it shows now, or none while it is hidden.
    fn pose(&self, states: &[(State, u32)], played: &[Look]) -> Option<Pose> {
        let widget = self.widget.upgrade().filter(|w| w.is_mapped())?;
        let (a, b, c, d, x, y) = widget.compute_transform(&widget.parent()?)?.to_2d()?;
        let (left, top) = self.moving.rest;
        let to = [a, b, c, d, x - f64::from(left), y - f64::from(top)];
        // The style sheet has an opacity that a state changes, and the widget has any other.
        let styled = !self.moving.fades.is_empty() && !self.moving.eased;
        let styled = styled.then(|| {
            let node = self.moving.node;
            let mut played = played.iter().filter(|look| look.node == node);
            let played = played.find_map(|look| Some(look.opacity()?.1));
            let on = self.moving.fades.iter();
            let on = on.filter(|(state, element, _)| states.contains(&(*state, *element)));
            let state = on.max_by_key(|(state, ..)| *state);
            played
                .or(state.map(|(.., opacity)| *opacity))
                .unwrap_or(self.moving.opacity)
        });
        Some(Pose {
            to: to.map(|part| part as f32),
            opacity: widget.opacity() as f32 * styled.unwrap_or(1.),
            hollow: native::hollowed(&widget),
        })
    }

    /// What a refresh has to draw of it for this window, or none if that is nothing.
    fn sight(&self, stage: &Stage, view: &uniform::View<File>, scale: f32) -> Option<Sight> {
        let widget = self.widget.upgrade().filter(|w| w.is_mapped())?;
        let (grows, edges) = (self.moving.grows, view.extent(self.surface));
        let scale = scale * grows;
        let [left, top, right, bottom] = edges.map(|edge| edge as f32 / scale);
        let [wide, high] = [right - left, bottom - top];
        if wide <= 0. || high <= 0. {
            return None;
        }
        let to = widget.compute_transform(stage)?;
        let [x, y] = self.at;
        let seen = to.transform_bounds(&Rect::new(left - x, top - y, wide, high));
        let [across, down] = [stage.width(), stage.height()].map(|side| side as f32);
        let window = Rect::new(0., 0., across, down);
        let near = window.inset_r(-across, -down);
        seen.intersection(&near)?;
        let whole = wide * grows <= WHOLE * across && high * grows <= WHOLE * down;
        let mut shown = edges;
        if !whole {
            let seen = to.inverse()?.transform_bounds(&window);
            let start = [seen.x() + x, seen.y() + y].map(|side| (side * scale).floor() as i32);
            let sides = [seen.width(), seen.height()].map(|side| (side * scale).ceil() as i32);
            // What is not much wider than the window has the same tiles wherever it goes.
            let from = usize::from(wide * grows <= 2. * across);
            for axis in from..2 {
                (shown[axis], shown[axis + 2]) = (start[axis], start[axis] + sides[axis]);
            }
        }
        let [left, top, right, bottom] = shown;
        Some(Sight {
            of: self.surface,
            size: Size {
                width: (right - left).max(1) as u32,
                height: (bottom - top).max(1) as u32,
            },
            corner: [left, top],
            ground: None,
            shows: seen.intersection(&window).is_some(),
            whole,
        })
    }
}

/// The boxes of a stage that have tiles of their own.
#[derive(Default)]
pub(super) struct Parts {
    /// By their nodes.
    shown: HashMap<u32, Part>,
    /// Those that the scene has no more, and that play an exit.
    leaving: Vec<Part>,
}

impl Parts {
    /// Takes the boxes that a new scene has.
    pub fn take(
        &mut self,
        view: &mut uniform::View<File>,
        sheets: Vec<Moves>,
        widget: impl Fn(u32) -> Option<Widget>,
        (stage, played): (&Stage, &[Look]),
    ) {
        let mut before = std::mem::take(&mut self.shown);
        for (moving, (left, top, ..), sheet) in sheets {
            let [across, down] = moving.by;
            let (node, at) = (moving.node, [left + across, top + down]);
            let widget = widget(node);
            let same = |old: &Part| widget.as_ref().is_some_and(|widget| old.is_of(widget));
            let old = before.remove(&node);
            let old = match old {
                Some(old) if same(&old) => Some(old),
                Some(old) if old.stays() => {
                    self.leaving.push(old);
                    None
                }
                old => {
                    old.into_iter().for_each(|old| old.close(view));
                    None
                }
            };
            let part = widget.map(|widget| match old {
                Some(old) => Part { moving, at, ..old },
                None => Part::of(moving, at, &widget, view.surface(), stage),
            });
            // Its pictures are for the others too.
            let surface = part.as_ref().map_or(0, |part| part.surface);
            if let Err(why) = view.show(surface, sheet, played) {
                eprintln!("The uniform renderer cannot show a box: {why}");
            }
            self.shown.extend(part.map(|part| (node, part)));
        }
        self.leaving.extend(before.into_values());
        self.release(view);
    }

    /// Lets go of those whose exit is over.
    pub fn release(&mut self, view: &mut uniform::View<File>) {
        for over in self.leaving.extract_if(.., |part| !part.stays()) {
            over.close(view);
        }
    }

    pub fn close(&mut self, view: &mut uniform::View<File>) {
        let shown = self.shown.drain().map(|(_, part)| part);
        shown
            .chain(self.leaving.drain(..))
            .for_each(|part| part.close(view));
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty() && self.leaving.is_empty()
    }

    fn all(&self) -> impl Iterator<Item = &Part> {
        self.shown.values().chain(&self.leaving)
    }

    /// The surface of each, and how many times as large as in the page it is drawn.
    pub fn surfaces(&self) -> impl Iterator<Item = (u32, f32)> + '_ {
        self.all().map(|part| (part.surface, part.moving.grows))
    }

    /// Whether one of them is not where it was drawn, or shows otherwise.
    pub fn moved(&self, states: &[(State, u32)], played: &[Look]) -> bool {
        self.all()
            .any(|part| part.shown.get() != part.pose(states, played))
    }

    /// What a refresh has to draw of them. Those that are far from the window let go of their tiles.
    pub fn sights(
        &self,
        stage: &Stage,
        view: &mut uniform::View<File>,
        scale: f32,
        sights: &mut Vec<Sight>,
    ) {
        for part in self.all() {
            match part.sight(stage, view, scale) {
                Some(sight) => sights.push(sight),
                None => view.drop_tiles(part.surface),
            }
        }
    }

    /// The one that this widget is of.
    pub fn of(&self, widget: &Widget) -> Option<&Part> {
        self.all().find(|part| part.is_of(widget))
    }

    fn in_place(&self, surface: u32, node: u32) -> Option<&Part> {
        let mut leaving = self.leaving.iter();
        let leaves = |part: &&Part| {
            let home = part.home.get().map(|(home, _)| home);
            part.moving.node == node && home == Some(surface)
        };
        leaving.find(leaves).or_else(|| self.shown.get(&node))
    }
}

/// What a stage draws with.
pub(super) struct Brush<'a> {
    pub shared: &'a mut Shared,
    pub parts: &'a Parts,
    pub views: &'a Views,
    pub states: &'a [(State, u32)],
    pub played: &'a [Look],
    /// Of the window, and of the surface that is drawn.
    pub window: f32,
    pub scale: f32,
    /// How far that surface has everything from its place in the page.
    pub by: [f32; 2],
}

impl Brush<'_> {
    /// Shows the tiles of a surface, unless it is hollow, and the boxes that have others between them.
    pub fn draw(&mut self, snapshot: &gtk4::Snapshot, surface: u32, hollow: bool) {
        let places = self.shared.view.places(surface);
        let mut next = 0;
        let layers = match hollow {
            true => vec![],
            false => self.shared.view.layers(surface).to_vec(),
        };
        for layer in layers {
            while next < places.len().min(layer.over) {
                self.place(snapshot, surface, &places[next]);
                next += 1;
            }
            let shared = &mut *self.shared;
            show(snapshot, &layer, self.scale, |tile| shared.texture(tile));
        }
        for place in &places[next..] {
            self.place(snapshot, surface, place);
        }
        // What plays an exit is over what stays.
        for part in &self.parts.leaving {
            let node = part.moving.node;
            let homeless = places.iter().all(|place| place.node != node);
            let home = part.home.get().filter(|(home, _)| *home == surface);
            if let Some((_, place)) = home.filter(|_| homeless) {
                self.place(snapshot, surface, &place);
            }
        }
    }

    /// Shows a box by itself, with its corner at the origin.
    pub fn alone(&mut self, snapshot: &gtk4::Snapshot, part: &Part, hollow: bool) {
        let [left, top] = part.at;
        snapshot.save();
        snapshot.translate(&Point::new(-left, -top));
        self.own(snapshot, part, hollow);
        snapshot.restore();
    }

    fn own(&mut self, snapshot: &gtk4::Snapshot, part: &Part, hollow: bool) {
        let own = (self.window * part.moving.grows, part.moving.by);
        let around = (self.scale, self.by);
        (self.scale, self.by) = own;
        self.draw(snapshot, part.surface, hollow);
        (self.scale, self.by) = around;
    }

    /// How far a place is from where the layout has it.
    fn offset(&self, place: &Place) -> [f32; 2] {
        std::array::from_fn(|axis| place.offset[axis] as f32 / self.scale + self.by[axis])
    }

    fn place(&mut self, snapshot: &gtk4::Snapshot, surface: u32, place: &Place) {
        let parts = self.parts;
        let part = parts.in_place(surface, place.node);
        let Some(part) = part.filter(|part| part.surface != surface) else {
            let cuts = cut(snapshot, place.clip, place.round.as_ref(), self.scale);
            snapshot.save();
            let [right, down] = self.offset(place);
            snapshot.translate(&Point::new(right, down));
            self.views.show(snapshot, place.node);
            snapshot.restore();
            (0..cuts).for_each(|_| snapshot.pop());
            return;
        };
        let pose = part.pose(self.states, self.played);
        part.shown.set(pose);
        part.home.set(Some((surface, *place)));
        let Some(pose) = pose.filter(|pose| pose.opacity > 0.) else {
            return;
        };
        let cuts = cut(snapshot, place.clip, place.round.as_ref(), self.scale);
        snapshot.save();
        let [a, b, c, d, x, y] = pose.to;
        let [left, top] = part.at;
        let [right, down] = self.offset(place);
        let [across, below] = part.moving.by;
        let mut to = [right + x - across, down + y - below];
        let whole = self.window * part.moving.grows / self.scale;
        let rests = [b, c] == [0.; 2] && [a, d].iter().all(|by| (by - whole).abs() < 1e-3);
        if part.moving.grows > 1. && rests {
            // The pixels of its tiles are those of the window.
            for (to, at) in to.iter_mut().zip(part.at) {
                let corner = (*to + at) * self.scale;
                *to += (corner.round() - corner) / self.scale;
            }
        }
        snapshot.translate(&Point::new(to[0], to[1]));
        if [a, b, c, d] != [1., 0., 0., 1.] {
            let at = gsk::Transform::new().translate(&Point::new(left, top));
            let at = motion::turned(at, [a, b, c, d, 0., 0.]);
            snapshot.transform(Some(&at.translate(&Point::new(-left, -top))));
        }
        if pose.opacity < 1. {
            snapshot.push_opacity(pose.opacity.into());
        }
        self.own(snapshot, part, pose.hollow);
        if pose.opacity < 1. {
            snapshot.pop();
        }
        snapshot.restore();
        (0..cuts).for_each(|_| snapshot.pop());
    }
}
