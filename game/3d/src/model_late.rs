//! Models that come while a renderer runs, in places reserved when it is made
//! (LLP 1183.007 L6). A load gives a converted model's catalogue the place's
//! name and free layers, and then arrives as any group does.

use super::*;
use exact_game_render_core::Renderer;
use std::fmt;

/// Room a renderer keeps for models that come while it runs, such as a
/// creator's uploads. [`ModelAssets::reserve`] takes it before the renderer is
/// made, and [`ModelAssets::load`] or [`crate::AnimationState::load`] fills it.
///
/// `vertices`, `triangles`, `parts` and the morph counts are for one place.
/// Every place has them all, so a load never depends on what came before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LateModels {
    /// The names looks give the places, one for each model held at one time.
    pub places: Vec<Model>,
    /// 36 device bytes each, and 20 more where models are animated.
    pub vertices: u32,
    /// 24 device bytes each.
    pub triangles: u32,
    /// Parts, at most [`MODEL_PARTS`]. A look that names the place has a draw
    /// record for each, used or not.
    pub parts: u32,
    /// Morph weights of a model with targets. Zero refuses such a model.
    pub morph_weights: u32,
    /// Device words of its targets: one more than its vertices, and five for
    /// each vertex a target moves.
    pub morph_words: u32,
    /// Texture layers for base colour and emission at 256, 512, 1,024 and 2,048
    /// pixels a side, which all places share.
    pub colour_layers: [u32; 4],
    /// The same for normals, roughness and occlusion.
    pub data_layers: [u32; 4],
}

/// Why a model was not loaded. The place still draws what it drew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRefused {
    /// [`LateModels::places`] does not have the name.
    Unreserved,
    /// The catalogue names this many models and not one.
    Models(usize),
    /// The model needs more of `what` than was reserved, or than other places
    /// have left.
    Room {
        what: &'static str,
        needs: u32,
        holds: u32,
    },
    /// The model has joints, animations or morph targets, and this producer draws still models.
    Moving,
    /// The catalogue or a record is refused.
    Record(Refused),
    /// Another load or an unload took the place while this one was under way.
    Replaced,
}

impl From<Refused> for LoadRefused {
    fn from(why: Refused) -> Self {
        Self::Record(why)
    }
}

impl fmt::Display for LoadRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreserved => f.write_str("no reserved place has this name; add it to `places`"),
            Self::Models(n) => write!(f, "the catalogue names {n} models; load one at a time"),
            Self::Room { what, needs, holds } => {
                write!(
                    f,
                    "the model needs {needs} {what}, and its place has {holds}"
                )
            }
            Self::Moving => f.write_str(
                "the model moves; load a still one, or reserve with `Solids::animated_models`",
            ),
            Self::Record(why) => write!(f, "{}: {}", why.code(), why.fix()),
            Self::Replaced => f.write_str("another load or an unload took this place"),
        }
    }
}
impl std::error::Error for LoadRefused {}

pub(crate) fn room(what: &'static str, needs: u32, holds: u32) -> Result<(), LoadRefused> {
    match needs <= holds {
        true => Ok(()),
        false => Err(LoadRefused::Room { what, needs, holds }),
    }
}

/// In the order of [`NAMES`].
const LAYERS: [&str; POOLS] = [
    "colour layers of 256 pixels",
    "colour layers of 512 pixels",
    "colour layers of 1,024 pixels",
    "data layers of 256 pixels",
    "data layers of 512 pixels",
    "data layers of 1,024 pixels",
    "colour layers of 2,048 pixels",
    "data layers of 2,048 pixels",
];

/// The reservation, and who holds what of it.
#[derive(Clone)]
pub(super) struct Late {
    room: LateModels,
    /// How often each model's place was filled or emptied, by its index.
    turns: Vec<u32>,
    /// Each pool's first reserved layer, and the place that holds each layer.
    layers: [(u32, Vec<Option<usize>>); POOLS],
}

impl Late {
    fn holds(&self, e: &Entry) -> Result<(), LoadRefused> {
        let held = &self.room;
        room("vertices", e.size[0], held.vertices)?;
        room("triangles", e.size[1] / 3, held.triangles)?;
        room("parts", parts(e), held.parts)?;
        room("morph weights", e.origin[0], held.morph_weights)?;
        room("morph words", e.origin[1], held.morph_words)
    }

    /// Moves the pictures to layers that are free once `place` is empty, and
    /// returns each of those with its pool.
    fn place(&self, place: usize, pictures: &mut [Entry]) -> Result<Vec<[u32; 2]>, LoadRefused> {
        let mut taken = Vec::new();
        for size in 0..POOLS {
            let mut from: Vec<_> = pictures
                .iter()
                .filter(|e| pool(e) == size)
                .map(|e| (e.layer, e.digest))
                .collect();
            from.sort_unstable();
            from.dedup();
            // Only the first picture of a layer would be written.
            if from.windows(2).any(|w| w[0].0 == w[1].0) {
                return Err(Refused::Place.into());
            }
            let (first, holders) = &self.layers[size];
            let free: Vec<u32> = (*first..)
                .zip(holders)
                .filter(|(_, held)| held.is_none_or(|by| by == place))
                .map(|(layer, _)| layer)
                .collect();
            room(LAYERS[size], from.len() as u32, free.len() as u32)?;
            for e in pictures.iter_mut().filter(|e| pool(e) == size) {
                e.layer = free[from
                    .binary_search(&(e.layer, e.digest))
                    .expect("a listed layer")];
            }
            let used = &free[..from.len()];
            taken.extend(used.iter().map(|&layer| [size as u32, layer]));
        }
        Ok(taken)
    }

    fn release(&mut self, place: usize) {
        for (_, holders) in &mut self.layers {
            for held in holders.iter_mut().filter(|held| **held == Some(place)) {
                *held = None;
            }
        }
        self.turns[place] = self.turns[place].wrapping_add(1);
    }
}

fn parts(e: &Entry) -> u32 {
    match e.cells {
        Cells::Grid([parts, _]) => parts,
        _ => 0,
    }
}

impl State {
    fn late_place(&self, place: Model) -> Result<usize, LoadRefused> {
        if !self.registered {
            return Err(Refused::Place.into());
        }
        self.models
            .binary_search_by_key(&place.0, |m| m.entry.handle)
            .ok()
            .filter(|&i| self.models[i].late)
            .ok_or(LoadRefused::Unreserved)
    }

    /// Lets go of the model at a late place and of its layers.
    fn vacate(&mut self, place: usize) {
        let m = &mut self.models[place];
        m.ready = false;
        m.kinds.clear();
        m.parts.clear();
        m.nodes.clear();
        let late = self.late.as_mut().expect("a reservation");
        late.release(place);
    }
}

impl ModelAssets {
    /// The format for every picture converted for [`Self::reserve_for`].
    pub fn upload_encoding(caps: exact_gpu_device::Capabilities) -> Encoding {
        [Encoding::Astc4x4, Encoding::Bc7]
            .into_iter()
            .find(|e| encoding_supported(*e, caps))
            .unwrap_or_default()
    }

    /// Reserves [`LateModels`] beside the catalogue's models, before the
    /// producer takes them. A game that never calls this reserves no memory.
    ///
    /// Refused: a name the catalogue or another place has, places with no
    /// vertex, triangle or part, late layers of a size and use whose catalogued
    /// pictures are compressed, and more than the limit of
    /// [`with_limit`](Self::with_limit), which also decides here whether 2,048 px
    /// pictures are drawn at 1,024 px.
    pub fn reserve(self, room: LateModels) -> Result<Self, Refused> {
        self.reserve_for(room, Default::default())
    }

    /// Like [`Self::reserve`], with layers in [`Self::upload_encoding`] for the
    /// device's granted capabilities. The format must be supported by the
    /// capabilities passed at construction and match existing layers in the pool.
    pub fn reserve_for(
        self,
        room: LateModels,
        caps: exact_gpu_device::Capabilities,
    ) -> Result<Self, Refused> {
        let encoding = Self::upload_encoding(caps);
        let mut state = self.0.borrow_mut();
        let s = &mut *state;
        if s.registered || s.late.is_some() {
            return Err(Refused::Place);
        }
        if room.places.is_empty() {
            drop(state);
            return Ok(self);
        }
        if room.vertices == 0 || room.triangles == 0 || room.parts == 0 {
            return Err(Refused::Empty);
        }
        if room.parts > MODEL_PARTS {
            return Err(Refused::Bound);
        }
        let mut models = s.models.clone();
        for place in &room.places {
            models.push(HeldModel {
                entry: Entry {
                    handle: place.0,
                    digest: 0,
                    group: 0,
                    bytes: 0,
                    kind: Kind::Model,
                    place: exact_game_asset::Place::Unplaced,
                    sampling: exact_game_asset::Sampling::Nearest,
                    border: 0,
                    layer: 0,
                    origin: [room.morph_weights, room.morph_words],
                    size: [
                        room.vertices,
                        room.triangles.checked_mul(3).ok_or(Refused::Overflow)?,
                    ],
                    // A look may name any material: which there are is not known yet.
                    cells: Cells::Grid([room.parts, u32::MAX]),
                    keepers: 0,
                },
                first: 0,
                geometry: None,
                payloads: Vec::new(),
                parts: Vec::new(),
                kinds: vec![0; room.parts as usize],
                nodes: Vec::new(),
                ready: false,
                late: true,
                drawn: [[0; 2]; 4],
                stands: Vec::new(),
            });
        }
        models.sort_by_key(|m| m.entry.handle);
        if models
            .windows(2)
            .any(|m| m[0].entry.handle == m[1].entry.handle)
        {
            return Err(Refused::Order);
        }
        let mut first = 0u64;
        for m in &mut models {
            m.first = first as u32;
            first += m.kinds.len() as u64;
        }
        let mut layers = s.layers;
        let mut encodings = s.encodings;
        let mut held: [(u32, Vec<Option<usize>>); POOLS] = Default::default();
        let colour = CLASSES.into_iter().zip(room.colour_layers);
        let data = CLASSES.into_iter().zip(room.data_layers);
        let more = colour.map(|(side, n)| (pool_of(side, true), n));
        let more = more.chain(data.map(|(side, n)| (pool_of(side, false), n)));
        for (i, n) in more.filter(|(_, n)| *n > 0) {
            if !encoding_supported(encoding, s.capabilities)
                || (layers[i] > 0 && encodings[i] != encoding)
            {
                return Err(Refused::UnsupportedEncoding);
            }
            let total = layers[i].checked_add(n).filter(|n| *n <= 256);
            held[i] = (layers[i], vec![None; n.min(256) as usize]);
            (layers[i], encodings[i]) = (total.ok_or(Refused::Bound)?, encoding);
        }
        let geometry: u64 = models.iter().map(|m| geometry_bytes(&m.entry)).sum();
        if first >= 1 << 24 {
            return Err(Refused::Bound);
        }
        s.large = large_side(&layers, &encodings, geometry, s.most)?;
        s.unwritten_placeholders = placeholders(&layers, s.large);
        s.late = Some(Box::new(Late {
            turns: vec![0; models.len()],
            room,
            layers: held,
        }));
        (s.models, s.layers, s.encodings) = (models, layers, encodings);
        drop(state);
        Ok(self)
    }

    /// Starts to load one model into a reserved place, in place of the one there.
    ///
    /// `catalogue` names that model and its pictures, as
    /// `exact_game_glb::catalogue` writes it, and `records` holds their bytes by
    /// digest. Everything is checked first: a refusal leaves the place as it
    /// was. The old model then goes, and [`ModelLoad::step`] writes the new one.
    /// `bound` is the most bytes a step writes, at least 256.
    ///
    /// A producer of animated models loads through
    /// [`crate::AnimationState::load`].
    pub fn load(
        &self,
        renderer: &mut Renderer,
        place: Model,
        catalogue: &[u8],
        records: Vec<(u64, Vec<u8>)>,
        bound: u32,
    ) -> Result<ModelLoad, LoadRefused> {
        let given = (catalogue, records, bound);
        begin(
            self,
            renderer,
            place,
            given,
            |arrival, digest, bytes| {
                // A record states its kind and version here: a model moves in versions 2 and 3.
                let moves = matches!(bytes.get(4..6), Some([5, 2 | 3]));
                arrival.record(digest, bytes).map_err(|(why, _)| match why {
                    Refused::Version if moves => LoadRefused::Moving,
                    why => why.into(),
                })
            },
            |_, _, _| Ok(()),
        )
    }
}

impl<M: Mode> ModelAssets<M> {
    /// Empties a reserved place and frees its texture layers for the others.
    /// Looks that name it draw their stand-in, or nothing. An empty place stays so.
    pub fn unload(&self, renderer: &mut Renderer, place: Model) -> Result<(), LoadRefused> {
        let mut s = self.0.borrow_mut();
        let i = s.late_place(place)?;
        s.vacate(i);
        drop(s);
        self.closed(renderer, place);
        Ok(())
    }

    fn closed(&self, renderer: &mut Renderer, place: Model) {
        if let Some(motion) = self.1.motion() {
            motion.borrow_mut().close(place.0);
        }
        renderer.asset_ready();
    }
}

/// Records by their digests.
type Records = Vec<(u64, Vec<u8>)>;

/// Checks a model against its place, then takes the place for it. `fits` is
/// given the place's index, and the model's entry and record.
pub(crate) fn begin<M: Mode>(
    assets: &ModelAssets<M>,
    renderer: &mut Renderer,
    place: Model,
    (catalogue, mut records, bound): (&[u8], Records, u32),
    admit: impl Fn(&mut Arrival, u64, Vec<u8>) -> Result<(), LoadRefused>,
    fits: impl FnOnce(usize, &Entry, &[u8]) -> Result<(), LoadRefused>,
) -> Result<ModelLoad<M>, LoadRefused> {
    let mut s = assets.0.borrow_mut();
    let at = s.late_place(place)?;
    let c = Catalogue::read(catalogue)?;
    let entries = (0..c.len()).filter_map(|i| c.entry(i));
    let (models, mut entries): (Vec<_>, Vec<_>) = entries
        .filter(|e| matches!(e.kind, Kind::Model | Kind::ModelPicture))
        .partition(|e| e.kind == Kind::Model);
    let &[mut model] = &models[..] else {
        return Err(LoadRefused::Models(models.len()));
    };
    model.handle = place.0;
    let late = s.late.as_ref().expect("a reservation");
    late.holds(&model)?;
    let layers = late.place(at, &mut entries)?;
    if entries
        .iter()
        .any(|e| e.keepers != s.encodings[pool(e)] as u32)
    {
        return Err(Refused::UnsupportedEncoding.into());
    }
    // The place's name comes from the game, and a picture may have it too.
    if entries.iter().any(|e| e.handle == model.handle) {
        return Err(Refused::Order.into());
    }
    entries.push(model);
    entries.sort_unstable_by_key(|e| e.handle);
    let catalogue = exact_game_asset::catalogue::write(c.layer, [0; 2], &entries, &[]);
    let shelf = Shelf::default();
    let mut arrival = Arrival::models(&shelf, catalogue, model.group, bound)?;
    let record = records.iter().find(|r| r.0 == model.digest);
    fits(at, &model, &record.ok_or(Refused::Absent)?.1)?;
    // The model's record names the pictures to ask for next.
    loop {
        let next = arrival.wanted().next();
        let Some(digest) = next else { break };
        let found = records.iter().position(|r| r.0 == digest);
        let (_, bytes) = records.swap_remove(found.ok_or(Refused::Absent)?);
        admit(&mut arrival, digest, bytes)?;
    }

    // Nothing below can refuse the model.
    s.vacate(at);
    let m = &mut s.models[at];
    m.entry.size = model.size;
    m.kinds.resize(parts(&model) as usize, 0);
    for &[pool, layer] in &layers {
        s.resident[pool as usize][layer as usize / 64] &= !(1 << (layer % 64));
    }
    let late = s.late.as_mut().expect("a reservation");
    for &[pool, layer] in &layers {
        let (first, holders) = &mut late.layers[pool as usize];
        holders[(layer - *first) as usize] = Some(at);
    }
    let turn = late.turns[at];
    drop(s);
    assets.closed(renderer, place);
    Ok(ModelLoad {
        arrival: ModelArrival::of(assets.clone(), shelf, arrival, bound),
        place: at,
        layers,
        turn,
        shown: false,
    })
}

/// A model on its way into a reserved place, which stays empty until it is
/// there, also if this is dropped. A model with no picture whose bytes fit the
/// bound is drawn in the frame after its first step.
#[must_use = "step the load until it is done"]
pub struct ModelLoad<M: Mode = ()> {
    arrival: ModelArrival<M>,
    place: usize,
    /// The pool and layer of each of its pictures.
    layers: Vec<[u32; 2]>,
    turn: u32,
    shown: bool,
}

macro_rules! load {
    ($mode:ty; $($generic:tt)*) => {
        impl $($generic)* ModelLoad<$mode> {
            /// Writes at most the bound, and shows the model once the device has
            /// all of it: true from then on. Call it once before each frame. The
            /// frames submitted between the steps, or [`Renderer::upload`]'s,
            /// carry the pictures to the device.
            pub fn step(&mut self, renderer: &mut Renderer) -> Result<bool, LoadRefused> {
                let assets = self.arrival.assets().clone();
                let turn = |s: &State| s.late.as_ref().map(|late| late.turns[self.place]);
                if turn(&assets.0.borrow()) != Some(self.turn) {
                    return Err(LoadRefused::Replaced);
                }
                let written = self.arrival.step(renderer)?;
                if written && !self.shown {
                    let waits = |&[pool, layer]: &[u32; 2]| {
                        renderer.writing_layer(NAMES[pool as usize], layer)
                    };
                    self.shown = !self.layers.iter().any(waits);
                    let model = &mut assets.0.borrow_mut().models[self.place];
                    model.ready = self.shown;
                    if let Some(motion) = assets.1.motion().filter(|_| self.shown) {
                        motion.borrow_mut().shown(model.entry.handle);
                    }
                    renderer.asset_ready();
                }
                Ok(self.shown)
            }

            /// The most bytes each step from the next writes.
            pub fn bound(&mut self, bytes: u32) {
                self.arrival.bound(bytes);
            }

            /// Device bytes written by the most recent step.
            pub fn written(&self) -> u32 {
                self.arrival.written()
            }
        }
    };
}
load!((););
load!(M; <M: Moving>);
