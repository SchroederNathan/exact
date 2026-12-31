//! Models loaded into a renderer that is already drawing, judged by the pictures
//! of a renderer made with them.
#![cfg(not(target_arch = "wasm32"))]
use crate::converted_models::upload;
use crate::device;
use crate::model_scene::files as models;
use crate::morphs::face;
use exact_game_3d::*;
use exact_game_asset::catalogue::write;
use exact_game_asset::{Catalogue, Entry, Kind, Model, Refused, Shelf};
use exact_game_clips::{Clip, ClipId, FrameClips, Library, Mode, Playback, Playing, ONE};
use exact_game_core::math::{Pose, Quat, Vec3};
use exact_game_core::*;
use exact_game_glb::{catalogue, convert, digest, Budget, Converted};
use exact_game_post::{Grade, Post, ViewPost};
use exact_game_render_core::Renderer;
use exact_gpu_device::{Capabilities, Command, Frame};

#[path = "late_models/places.rs"]
mod places;
#[path = "../../asset-bake/tests/models/skin.rs"]
mod skin;

const LEFT: &str = "uploads/left.glb";
const RIGHT: &str = "uploads/right.glb";
/// The bytes a step writes: a picture of 256 pixels takes several.
const BOUND: u32 = 1 << 17;
/// Too few bytes a step for any model here.
const PART: u32 = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Data)]
struct Plan {
    /// The looks have a stand-in.
    stand: bool,
    /// The left model plays its clip `turn` and has a turned joint and a morph
    /// weight, and the right model is held at its joint `wrist`.
    moving: bool,
    /// The renderer has no such model, so nothing names it.
    no_left: bool,
    no_right: bool,
}
components! { resources: [Plan] }
struct Scene;
impl Game for Scene {
    type Args = Plan;
    fn registration() -> Registration {
        Registration::new()
            .list(list())
            .list(exact_game_clips::list())
            .list(exact_game_3d::list())
            .list(animation_list())
            .list(joint_list())
            .list(morph_list())
            .list(socket_list())
    }
    fn setup(w: &mut World, plan: &Plan) {
        w.insert_resource(*plan);
        let turn = Clip::build("turn", 1).finish().unwrap();
        w.insert_resource(Library::new(vec![turn], vec![]).unwrap());
        for x in [-0.9, 0.6] {
            let entity = w.spawn(Transform(Pose {
                translation: Vec3::new(x, -0.5, 0.0),
                ..Pose::IDENTITY
            }));
            let mut playing = Playing::new(ClipId::of("turn"), Mode::Once);
            playing.seek(ONE as u32 / 2);
            playing.set_rate(0);
            w.insert(entity, playing);
        }
    }
    fn tick(_: &mut World, _: &Input, _: &Plan) {}
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        let plan = *w.resource::<Plan>();
        let library = w.resource::<Library>();
        p.global(|out| {
            let sun = Sun::new(Vec3::new(-0.3, -0.3, -1.0), 1000.0);
            out.instance("sun").look(sun);
        });
        p.each::<Playing>(w, |e, playing, out| {
            let left = e.index == 0;
            if [plan.no_right, plan.no_left][usize::from(left)] {
                return;
            }
            let mut look = ModelLook::of(Model::named([RIGHT, LEFT][usize::from(left)]));
            if plan.stand {
                look = look.stand_in(Solid::new(ShapeId(0), MaterialId(0)));
            }
            out.look(look);
            if plan.moving && left {
                let turn = Quat::from_axis_angle(Vec3::Z, 0.4);
                out.look(Animate(FrameClips::read(
                    &library,
                    Playback::Playing(playing),
                )))
                .look(JointTurns::from([JointTurn::add("wrist", turn)]))
                .look(MorphWeights::from([("smile", 0.7)]));
            } else if plan.moving {
                let host = Entity {
                    index: 0,
                    generation: 0,
                };
                out.look(AtJoint::new(host, "wrist"));
            }
        });
    }
    fn view(_: &Read, v: &mut ViewTick) {
        let pose = Pose {
            translation: Vec3::new(0.0, 0.0, 5.0),
            ..Pose::IDENTITY
        };
        v.camera(Camera::new(pose, Lens::orthographic(3.0)));
        v.post(Grade {
            exposure: -8.0,
            ..Grade::default()
        });
    }
}

fn converted(name: &str, bytes: &[u8]) -> Converted {
    convert(bytes, name, 1, &Budget::default()).unwrap()
}
/// A textured triangle, whose four colours `turn` moves along.
fn painted(name: &str, turn: usize) -> Converted {
    converted(name, &upload(256, turn))
}
/// A textured triangle that also glows with another picture.
fn glowing(name: &str) -> Converted {
    let (json, mut bin) = models::split(&upload(256, 0));
    let (_, other) = models::split(&upload(256, 1));
    let png = other[116..].to_vec();
    let view = format!(
        r#""byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}}],"#,
        bin.len() - 116,
        bin.len(),
        png.len()
    );
    let was = format!(r#""byteLength":{}}}],"#, bin.len() - 116);
    let whole = bin.len();
    bin.extend(png);
    let image = r#"{"bufferView":5,"mimeType":"image/png"}"#;
    let glow = r#""emissiveFactor":[1,1,1],"emissiveTexture":{"index":1},"pbrMetallicRoughness""#;
    let json = json
        .replace(&was, &view)
        .replace(
            &format!(r#""byteLength":{whole}}}"#),
            &format!(r#""byteLength":{}}}"#, bin.len()),
        )
        .replace(image, &[image, &image.replace('5', "6")].join(","))
        .replace(r#"{"source":0}"#, r#"{"source":0},{"source":1}"#)
        .replace(r#""pbrMetallicRoughness""#, glow);
    converted(name, &models::glb(&json, bin))
}
/// A model's catalogue with each entry changed by `edit`.
fn listing(model: &Converted, edit: impl Fn(&mut Entry)) -> Vec<u8> {
    let listed = catalogue(None, std::slice::from_ref(model)).unwrap();
    let c = Catalogue::read(&listed).unwrap();
    let mut entries: Vec<_> = (0..c.len()).filter_map(|i| c.entry(i)).collect();
    entries.iter_mut().for_each(edit);
    entries.sort_unstable_by_key(|e| e.handle);
    write(c.layer, [0; 2], &entries, &[])
}
/// Three triangles in two parts, one of them of another material.
fn plain(name: &str) -> Converted {
    let (json, bin) = models::split(&models::triangle("", ""));
    let nodes = r#""nodes":[{"children":[1,2],"mesh":0},{"mesh":0,"scale":[-1,1,1]},{"mesh":1,"translation":[0,0.5,0]}]"#;
    let mesh = |material| {
        format!(
            r#"{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"COLOR_0":2}},"indices":3,"material":{material}}}]}}"#
        )
    };
    let red = r#""materials":[{},{"pbrMetallicRoughness":{"baseColorFactor":[1,0.2,0.2,1]}}]"#;
    let json = json
        .replace(r#""nodes":[{"mesh":0}]"#, nodes)
        .replace(&mesh(0), &[mesh(0), mesh(1)].join(","))
        .replace(r#""materials":[{}]"#, red);
    converted(name, &models::glb(&json, bin))
}
fn arm(name: &str) -> Converted {
    let (json, bin) = skin::source();
    converted(name, &models::glb(&json, bin))
}
fn smiling(name: &str) -> Converted {
    converted(name, &face::Face::small().glb())
}

/// A change to [`room`].
type Take = fn(&mut LateModels);

fn room() -> LateModels {
    LateModels {
        places: vec![Model::named(LEFT), Model::named(RIGHT)],
        vertices: 12,
        triangles: 4,
        parts: 4,
        morph_weights: 4,
        morph_words: 64,
        colour_layers: [1, 0, 0, 0],
        data_layers: [0; 4],
    }
}

enum Models {
    Rigid(ModelAssets),
    Moving(AnimationState<Morphed<Turned>>),
}
enum Load {
    Rigid(ModelLoad),
    Moving(ModelLoad<Animated>),
}

fn within(limit: u64, listed: &[u8]) -> ModelAssets {
    ModelAssets::with_limit(Shelf::default(), listed, Default::default(), limit).unwrap()
}

/// One renderer, and every frame its device is given.
struct Run {
    sim: Sim,
    view: View,
    renderer: Renderer,
    models: Models,
    frames: Vec<Frame>,
}
impl Run {
    /// A renderer with room for models, which draws a frame before any comes.
    fn late(plan: Plan) -> Self {
        Self::reserving(plan, room())
    }
    fn reserving(plan: Plan, room: LateModels) -> Self {
        let empty = catalogue(None, &[]).unwrap();
        let assets = ModelAssets::new(Shelf::default(), &empty).unwrap();
        let mut run = Self::of(plan, assets.reserve(room).unwrap());
        run.shoot();
        run
    }
    /// A renderer made with the models.
    fn made(plan: Plan, models: &[Converted]) -> Self {
        Self::made_within(u64::MAX, plan, models)
    }
    /// The same on a device with a limit for its models' bytes.
    fn made_within(limit: u64, plan: Plan, models: &[Converted]) -> Self {
        let absent = |name| !models.iter().any(|m| m.name == name);
        let plan = Plan {
            no_left: absent(LEFT),
            no_right: absent(RIGHT),
            ..plan
        };
        let listed = catalogue(None, models).unwrap();
        let mut run = Self::of(plan, within(limit, &listed));
        let records: Vec<_> = models
            .iter()
            .cloned()
            .flat_map(Converted::records)
            .collect();
        macro_rules! arrive {
            ($assets:expr) => {{
                let mut arrival = $assets.group("start", BOUND).unwrap();
                loop {
                    let next = arrival.wanted().next();
                    let Some(digest) = next else { break };
                    let (_, bytes) = records.iter().find(|r| r.0 == digest).unwrap();
                    arrival.record(digest, bytes.clone()).unwrap();
                }
                while !arrival.step(&mut run.renderer).unwrap() {}
            }};
        }
        match &run.models {
            Models::Rigid(assets) => arrive!(assets),
            Models::Moving(state) => arrive!(state.assets()),
        }
        while run.renderer.writing() {
            run.frames.push(run.renderer.upload());
        }
        run
    }
    fn of(plan: Plan, assets: ModelAssets) -> Self {
        Self::with_caps(plan, assets, Capabilities::default())
    }
    fn with_caps(plan: Plan, assets: ModelAssets, caps: Capabilities) -> Self {
        let mut solids = Solids::new();
        solids.shape(Shape::cuboid(Vec3::splat(0.3)));
        solids.material(Material::new([1.0; 3]));
        let mut renderer = Renderer::new(caps, 1, 1);
        let models = if plan.moving {
            let (solids, state) = solids
                .morphed_socket_models::<Turned>(assets, 2, 8)
                .unwrap();
            renderer.add(solids);
            Models::Moving(state)
        } else {
            solids.cull();
            solids.models(assets.clone());
            renderer.add(solids);
            Models::Rigid(assets)
        };
        renderer.add(Post::builtins().lit());
        let size = Size {
            width: 96.0,
            height: 64.0,
        };
        let mut run = Self {
            sim: Sim::new::<Scene>(plan, 1, Identity::default()).unwrap(),
            view: View::new(ViewId(0), size, 1.0).lit(),
            renderer,
            models,
            frames: Vec::new(),
        };
        let settings = Settings::default();
        run.renderer
            .advance(&mut run.sim, &mut [&mut run.view], 1, &settings);
        run
    }
    fn shoot(&mut self) {
        let first = !self.frames.iter().any(reads);
        let frame = crate::model_scene::frame(&self.sim, &self.view, &mut self.renderer, first);
        self.frames.push(frame);
    }
    fn start(&mut self, place: &str, model: &Converted) -> Result<Load, LoadRefused> {
        let listed = catalogue(None, std::slice::from_ref(model)).unwrap();
        self.give(place, &listed, model.clone().records())
    }
    fn give(
        &mut self,
        place: &str,
        listed: &[u8],
        records: Vec<(u64, Vec<u8>)>,
    ) -> Result<Load, LoadRefused> {
        let (place, r) = (Model::named(place), &mut self.renderer);
        Ok(match &self.models {
            Models::Rigid(m) => Load::Rigid(m.load(r, place, listed, records, BOUND)?),
            Models::Moving(m) => Load::Moving(m.load(r, place, listed, records, BOUND)?),
        })
    }
    /// Steps with frames that draw nothing, until the place shows the model.
    fn fill(&mut self, load: &mut Load) {
        while !self.step(load).unwrap() {
            self.frames.push(self.renderer.upload());
        }
    }
    fn step(&mut self, load: &mut Load) -> Result<bool, LoadRefused> {
        match load {
            Load::Rigid(load) => load.step(&mut self.renderer),
            Load::Moving(load) => load.step(&mut self.renderer),
        }
    }
    /// Loads a model, with a frame after each step, and returns how many.
    fn load(&mut self, place: &str, model: &Converted) -> usize {
        let mut load = self.start(place, model).unwrap();
        for frames in 1.. {
            if let Models::Moving(state) = &self.models {
                assert_eq!(state.clips(Model::named(place)), None);
            }
            let done = self.step(&mut load).unwrap();
            self.shoot();
            if done {
                return frames;
            }
        }
        unreachable!()
    }
    fn unload(&mut self, place: &str) {
        let (place, r) = (Model::named(place), &mut self.renderer);
        match &self.models {
            Models::Rigid(m) => m.unload(r, place),
            Models::Moving(m) => m.unload(r, place),
        }
        .unwrap();
        self.shoot();
    }
    /// The number of the last drawn frame.
    fn last(&self) -> usize {
        self.frames.iter().filter(|f| reads(f)).count() - 1
    }
    /// What each drawn frame shows. Makes a device, so ask once.
    fn pictures(&self) -> Vec<Vec<u8>> {
        let mut gpu = device::device().expect("late models need an adapter");
        device::draw(&mut gpu, &self.frames)
    }
}
fn reads(frame: &Frame) -> bool {
    let read = |c: &Command| matches!(c, Command::ReadTexture { .. });
    frame.commands.iter().any(read)
}
fn made(plan: Plan, models: &[Converted]) -> Vec<u8> {
    let mut run = Run::made(plan, models);
    run.shoot();
    run.pictures().remove(0)
}
fn lit(picture: &[u8]) -> usize {
    let (texels, _) = picture.as_chunks::<4>();
    texels.iter().filter(|p| p[..3] != [0; 3]).count()
}
#[track_caller]
fn same(ours: &[u8], theirs: &[u8], what: &str) {
    assert!(lit(theirs) > 50, "{what}: {} lit pixels", lit(theirs));
    let differ = ours.iter().zip(theirs).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "{what} draws another picture");
}

/// Loads, replaces and frees through one shared layer. No frame of a load shows
/// a part of the model or another one's picture, also when a frame sends less to
/// the device than a step writes.
#[test]
fn a_loaded_model_draws_as_in_a_renderer_made_with_it() {
    let plan = Plan::default();
    let mut run = Run::late(plan);
    run.renderer.layer_bound(BOUND / 4);
    run.load(LEFT, &painted(LEFT, 0));
    run.load(LEFT, &painted(LEFT, 1));
    let loads = run.last();

    // The place's layer goes to the other place once it is empty.
    let right = painted(RIGHT, 2);
    let full = LoadRefused::Room {
        what: "colour layers of 256 pixels",
        needs: 1,
        holds: 0,
    };
    assert_eq!(run.start(RIGHT, &right).err(), Some(full));
    run.unload(LEFT);
    let empty = run.last();
    run.load(RIGHT, &right);
    // One that needs no picture and fits a step is there in the next frame.
    assert_eq!(run.load(LEFT, &plain(LEFT)), 1);
    let pictures = run.pictures();

    let [first, second] = [0, 1].map(|turn| made(plan, &[painted(LEFT, turn)]));
    assert!(first != second, "the two uploads must look different");
    let mut shown = Vec::new();
    for picture in pictures[..=loads].iter().filter(|p| lit(p) > 0) {
        let which = [&first, &second].iter().position(|p| *p == picture);
        shown.push(which.expect("a frame shows a model that is not all there"));
    }
    assert_eq!(shown, [0, 1], "each load shows its model once it is there");
    assert_eq!(lit(&pictures[empty]), 0, "an empty place draws nothing");
    let both = made(plan, &[plain(LEFT), right]);
    same(pictures.last().unwrap(), &both, "both places");
}

/// A device that takes less than one row of the picture in a frame.
#[test]
fn a_picture_row_wider_than_a_frames_bound_is_split() {
    let mut run = Run::late(Plan::default());
    run.renderer.layer_bound(512);
    let mut load = run.start(LEFT, &painted(LEFT, 0)).unwrap();
    run.fill(&mut load);
    run.shoot();
    let expected = made(Plan::default(), &[painted(LEFT, 0)]);
    same(run.pictures().last().unwrap(), &expected, "split rows");
}

/// A device that has the bytes draws a late 2,048 px picture in full, and one
/// that has not draws it at 1,024 px, as either does with a model it starts with.
#[test]
fn a_large_picture_keeps_what_the_device_can_hold() {
    let budget = Budget {
        picture_side: 2048,
        ..Budget::default()
    };
    let model = convert(&crate::large_pictures::upload(), LEFT, 1, &budget).unwrap();
    let empty = catalogue(None, &[]).unwrap();
    let mut none = Run::late(Plan::default());
    let short = LoadRefused::Room {
        what: "colour layers of 2,048 pixels",
        needs: 1,
        holds: 0,
    };
    assert_eq!(none.start(LEFT, &model).err(), Some(short));

    let room = LateModels {
        colour_layers: [1, 0, 0, 1],
        data_layers: [0, 0, 0, 1],
        ..room()
    };
    let [full, halved] = [(u64::MAX, 0), (40 << 20, 2)].map(|(limit, shrunk)| {
        let assets = within(limit, &empty).reserve(room.clone()).unwrap();
        assert_eq!(assets.shrunk_pictures(), shrunk);
        let mut run = Run::of(Plan::default(), assets);
        run.shoot();
        let mut load = run.start(LEFT, &model).unwrap();
        run.fill(&mut load);
        run.shoot();
        let mut first = Run::made_within(limit, Plan::default(), std::slice::from_ref(&model));
        first.shoot();
        let (ours, theirs) = (run.pictures().pop().unwrap(), first.pictures().remove(0));
        same(&ours, &theirs, &format!("{shrunk} smaller pictures"));
        ours
    });
    assert!(full != halved, "the columns are lost at 1,024 px");
    assert_eq!(
        within(1 << 20, &empty).reserve(room).err(),
        Some(Refused::Bound),
        "a reservation keeps to the device's limit"
    );
}

/// A model waits for its own picture and for no other place's.
#[test]
fn a_load_does_not_wait_for_another() {
    let mut run = Run::late(Plan::default());
    run.renderer.layer_bound(BOUND / 4);
    let mut slow = run.start(RIGHT, &painted(RIGHT, 0)).unwrap();
    assert!(!run.step(&mut slow).unwrap());
    assert_eq!(run.load(LEFT, &plain(LEFT)), 1);
    let alone = run.last();
    run.fill(&mut slow);
    run.shoot();
    let pictures = run.pictures();
    let left = made(Plan::default(), &[plain(LEFT)]);
    same(&pictures[alone], &left, "the model without a picture");
    let both = made(Plan::default(), &[plain(LEFT), painted(RIGHT, 0)]);
    same(pictures.last().unwrap(), &both, "both places");
}

/// What is attached to a model shows with it, and not while the model is on its
/// way or after its load was dropped.
#[test]
fn an_attached_model_waits_for_its_host() {
    let plan = Plan {
        moving: true,
        ..Plan::default()
    };
    let (held, host) = (plain(RIGHT), arm(LEFT));
    let mut run = Run::late(plan);
    run.load(RIGHT, &held);
    for whole in [false, true] {
        let mut load = run.start(LEFT, &host).unwrap();
        let Load::Moving(moving) = &mut load else {
            unreachable!()
        };
        moving.bound(PART);
        assert!(!run.step(&mut load).unwrap());
        run.shoot();
        while whole && !run.step(&mut load).unwrap() {
            run.shoot();
        }
        drop(load);
        run.shoot();
    }
    let mut pictures = run.pictures();
    let shown = pictures.pop().unwrap();
    same(
        &shown,
        &made(plan, &[host, held]),
        "the host and what it holds",
    );
    for (frame, picture) in pictures.iter().enumerate() {
        assert_eq!(lit(picture), 0, "frame {frame} shows a part of the host");
    }
}

/// Every refusal names what is short, and the next frame is the one before it.
#[test]
fn a_load_that_does_not_fit_leaves_the_old_model() {
    let short = |what, needs, holds| LoadRefused::Room { what, needs, holds };
    let same: Take = |_| {};
    let large = converted(LEFT, &upload(512, 0));
    let layers = "colour layers of 512 pixels";
    let rows = "rows of nodes and joints";
    let cases: [(Take, bool, Converted, LoadRefused); 8] = [
        (
            |r| r.vertices = 8,
            false,
            plain(LEFT),
            short("vertices", 9, 8),
        ),
        (
            |r| r.triangles = 2,
            false,
            plain(LEFT),
            short("triangles", 3, 2),
        ),
        (|r| r.parts = 1, false, plain(LEFT), short("parts", 2, 1)),
        (same, false, large, short(layers, 1, 0)),
        (
            |r| r.morph_weights = 1,
            true,
            smiling(LEFT),
            short("morph weights", 2, 1),
        ),
        (
            |r| r.morph_words = 20,
            true,
            smiling(LEFT),
            short("morph words", 24, 20),
        ),
        // Eight nodes and two joints, in a producer with eight rows.
        (same, true, converted(LEFT, &chain(5)), short(rows, 10, 8)),
        // A producer without animations has no reader for one.
        (same, false, arm(LEFT), LoadRefused::Moving),
    ];
    for (take, moving, model, why) in cases {
        let plan = Plan {
            moving,
            ..Plan::default()
        };
        let mut reserved = room();
        take(&mut reserved);
        let mut run = Run::reserving(plan, reserved);
        run.load(LEFT, &painted(LEFT, 0));
        run.shoot();
        let before = run.frames.last().unwrap().clone();
        assert_eq!(run.start(LEFT, &model).err(), Some(why));
        assert!(!run.renderer.writing(), "{why}: a refused load wrote");
        run.shoot();
        assert!(run.frames.last() == Some(&before), "{why}: another frame");
    }

    // A picture that was damaged or lost on its way.
    let mut run = Run::late(Plan::default());
    run.load(LEFT, &painted(LEFT, 0));
    run.shoot();
    let before = run.frames.last().unwrap().clone();
    let sent = painted(LEFT, 1);
    let listed = catalogue(None, std::slice::from_ref(&sent)).unwrap();
    let mut records = sent.records();
    *records[1].1.last_mut().unwrap() ^= 1;
    let damaged = run.give(LEFT, &listed, records.clone()).err();
    assert_eq!(damaged, Some(Refused::Digest.into()));
    records.truncate(1);
    let lost = run.give(LEFT, &listed, records).err();
    assert_eq!(lost, Some(Refused::Absent.into()));
    run.shoot();
    assert!(run.frames.last() == Some(&before));

    // A catalogue that says less of the morph targets than the record has.
    let mut run = Run::late(Plan {
        moving: true,
        ..Plan::default()
    });
    run.load(LEFT, &painted(LEFT, 0));
    run.shoot();
    let before = run.frames.last().unwrap().clone();
    let sent = smiling(LEFT);
    let listed = listing(&sent, |e| e.origin = [0; 2]);
    let unlike = run.give(LEFT, &listed, sent.records()).err();
    assert_eq!(unlike, Some(Refused::Unlike.into()));
    run.shoot();
    assert!(run.frames.last() == Some(&before));

    let unknown = run.start("uploads/unknown.glb", &plain(LEFT)).err();
    assert_eq!(unknown, Some(LoadRefused::Unreserved));
    let both = catalogue(None, &[plain(LEFT), plain(RIGHT)]).unwrap();
    let two = run.give(LEFT, &both, vec![]).err();
    assert_eq!(two, Some(LoadRefused::Models(2)));
}

/// A catalogue and records that do not fit together, as a server or a creator
/// may send them, are refused by name, and the model there stays.
#[test]
fn a_damaged_upload_is_refused_by_name() {
    let sent = painted("fox.glb", 1);
    let place = Model::named(LEFT).0;
    let taken = listing(&sent, |e| {
        if e.kind == Kind::ModelPicture {
            e.handle = place;
        }
    });
    let two = glowing(LEFT);
    let shared = listing(&two, |e| e.layer = 0);
    for moving in [false, true] {
        let plan = Plan {
            moving,
            ..Plan::default()
        };
        let mut run = Run::late(plan);
        run.load(LEFT, &painted(LEFT, 0));
        run.shoot();
        let before = run.frames.last().unwrap().clone();

        // A picture with the name of the place.
        let why = run.give(LEFT, &taken, sent.clone().records()).err();
        assert_eq!(why, Some(Refused::Order.into()));
        // Two pictures on one layer, of which one would be drawn as both.
        let why = run.give(LEFT, &shared, two.clone().records()).err();
        assert_eq!(why, Some(Refused::Place.into()));
        // A model record with a byte changed anywhere.
        let listed = listing(&sent, |_| {});
        // Byte 5 says whether the model moves, and 1 ^ 3 says that it does.
        for (at, change) in [
            (0, 0x7f),
            (5, 0x7f),
            (5, 3),
            (8, 0x7f),
            (40, 0x7f),
            (60, 0x7f),
        ] {
            let mut records = sent.clone().records();
            records[0].1[at] ^= change;
            let why = run.give(LEFT, &listed, records).err();
            assert_eq!(why, Some(Refused::Digest.into()), "byte {at}");
        }
        // A picture of a version that no reader has. Only a model can move.
        let mut records = sent.clone().records();
        let named = listing(&sent, |_| {});
        let named = Catalogue::read(&named).unwrap();
        let picture = |digest| {
            let mut entries = (0..named.len()).filter_map(|i| named.entry(i));
            entries.any(|e| e.kind == Kind::ModelPicture && e.digest == digest)
        };
        let (name, bytes) = records.iter_mut().find(|r| picture(r.0)).unwrap();
        let was = *name;
        bytes[5] = 3;
        *name = digest(bytes);
        let now = *name;
        let listed = listing(&sent, |e| {
            if e.digest == was {
                e.digest = now;
            }
        });
        let why = run.give(LEFT, &listed, records).err();
        assert_eq!(why, Some(Refused::Version.into()));
        run.shoot();
        assert!(run.frames.last() == Some(&before));
    }
}

/// The arm with `more` nodes that move nothing.
fn chain(more: usize) -> Vec<u8> {
    let (json, bin) = skin::source();
    let spare: String = (0..more)
        .map(|i| format!(r#"{{"name":"spare{i}"}},"#))
        .collect();
    let nodes = r#""nodes": ["#;
    let at = json.rfind(nodes).unwrap() + nodes.len();
    let roots: String = (0..more).map(|i| format!("{},", i + 3)).collect();
    let mut json = json;
    json.insert_str(at, &roots);
    let end = json.find(r#""skins":"#).unwrap();
    let end = json[..end].rfind(']').unwrap();
    json.insert_str(end, &format!(",{}", spare.trim_end_matches(',')));
    models::glb(&json, bin)
}

/// A hundred loads and unloads make no device resource and give back all they took.
#[test]
fn loading_and_unloading_keeps_what_is_reserved() {
    for moving in [false, true] {
        let plan = Plan {
            moving,
            ..Plan::default()
        };
        let mut run = Run::late(plan);
        let uploads = [painted(LEFT, 0), plain(LEFT), painted(LEFT, 1)];
        run.load(LEFT, &uploads[0]);
        run.unload(LEFT);
        let (warm, queued) = (run.frames.len(), run.renderer.layer_queue_capacity());
        for i in 0..100 {
            run.load(LEFT, &uploads[i % 3]);
            run.unload(LEFT);
        }
        let made = |c: &&Command| format!("{c:?}").starts_with("Create");
        let after = run.frames[warm..].iter().flat_map(|f| &f.commands);
        assert_eq!(after.filter(made).count(), 0, "a load made a resource");
        assert_eq!(run.renderer.layer_queue_capacity(), queued);
        // The one layer is free again.
        run.load(RIGHT, &painted(RIGHT, 0));
    }
}

/// Skins, clips, joint turns, morph weights and an attached model follow what is
/// in the place, whatever was there before.
#[test]
fn animated_models_replace_one_another() {
    let plan = Plan {
        moving: true,
        ..Plan::default()
    };
    let held = plain(RIGHT);
    let uploads = [arm(LEFT), smiling(LEFT), painted(LEFT, 0)];
    let mut run = Run::late(plan);
    run.load(RIGHT, &held);
    let clips = |run: &Run| {
        let Models::Moving(state) = &run.models else {
            unreachable!()
        };
        state.clips(Model::named(LEFT))
    };
    assert_eq!(clips(&run), None);
    let unattached = run.last();
    let order = [0, 1, 2, 1, 0];
    let shown = order.map(|i| {
        run.load(LEFT, &uploads[i]);
        let expected = uploads[i]
            .clips
            .iter()
            .map(|clip| (clip.name().to_owned(), clip.length()))
            .collect();
        assert_eq!(clips(&run), Some(expected));
        run.last()
    });
    run.unload(LEFT);
    assert_eq!(clips(&run), None);
    let pictures = run.pictures();
    let expected = uploads.map(|model| made(plan, &[model, held.clone()]));
    assert!(expected[0] != expected[1] && expected[1] != expected[2]);
    for (i, frame) in order.into_iter().zip(shown) {
        same(
            &pictures[frame],
            &expected[i],
            &format!("upload {i} in frame {frame}"),
        );
    }
    assert_eq!(lit(&pictures[unattached]), 0, "nothing to be attached to");
    assert_eq!(
        lit(pictures.last().unwrap()),
        0,
        "what was attached went too"
    );
}

/// A stand-in is drawn whenever its place is empty.
#[test]
fn a_stand_in_comes_back_when_its_model_goes() {
    for moving in [false, true] {
        let plan = Plan {
            stand: true,
            moving,
            ..Plan::default()
        };
        let mut run = Run::late(plan);
        run.load(LEFT, &plain(LEFT));
        let loaded = run.last();
        // A look first drawn while the model is there has its stand-in too.
        let fresh = Plan {
            no_right: true,
            ..plan
        };
        for plan in [
            Plan {
                no_left: true,
                ..plan
            },
            fresh,
        ] {
            run.sim.edit(|w| *w.resource_mut::<Plan>() = plan);
            let settings = Settings::default();
            run.renderer
                .advance(&mut run.sim, &mut [&mut run.view], 1, &settings);
        }
        run.unload(LEFT);
        let pictures = run.pictures();
        assert!(pictures[loaded] != pictures[0]);
        let stand = lit(pictures.last().unwrap());
        assert!(stand > 50, "the stand-in covers {stand} pixels");
    }
}

/// A load whose place was taken meanwhile writes nothing more.
#[test]
fn a_replaced_load_stops() {
    let mut run = Run::late(Plan::default());
    let mut slow = run.start(LEFT, &painted(LEFT, 0)).unwrap();
    assert!(!run.step(&mut slow).unwrap());
    run.load(LEFT, &plain(LEFT));
    run.shoot();
    let before = run.frames.last().unwrap().clone();
    assert_eq!(run.step(&mut slow), Err(LoadRefused::Replaced));
    assert!(!run.renderer.writing());
    run.shoot();
    assert!(run.frames.last() == Some(&before));
    let mut gone = run.start(LEFT, &plain(LEFT)).unwrap();
    run.unload(LEFT);
    assert_eq!(run.step(&mut gone), Err(LoadRefused::Replaced));
}

#[test]
fn a_reservation_is_checked_before_the_renderer_is_made() {
    let reserve = |models: &[Converted], room| {
        let listed = catalogue(None, models).unwrap();
        let assets = ModelAssets::new(Shelf::default(), &listed).unwrap();
        assets.reserve(room).err()
    };
    let with = |edit: Take| {
        let mut room = room();
        edit(&mut room);
        room
    };
    assert_eq!(reserve(&[plain("own.glb")], room()), None);
    assert_eq!(reserve(&[], LateModels::default()), None);
    let cases: [(Take, Refused); 6] = [
        (|r| r.places.push(r.places[0]), Refused::Order),
        (|r| r.vertices = 0, Refused::Empty),
        (|r| r.parts = 257, Refused::Bound),
        (|r| r.colour_layers[0] = 257, Refused::Bound),
        (|r| r.triangles = u32::MAX, Refused::Overflow),
        (|r| r.vertices = 8 << 20, Refused::Bound),
    ];
    for (edit, why) in cases {
        assert_eq!(reserve(&[], with(edit)), Some(why));
    }
    assert_eq!(reserve(&[plain(LEFT)], room()), Some(Refused::Order));

    // An unload before the producer is added is refused and gives nothing away.
    let empty = catalogue(None, &[]).unwrap();
    let assets = ModelAssets::new(Shelf::default(), &empty).unwrap();
    let assets = assets.reserve(room()).unwrap();
    let mut renderer = Renderer::new(Default::default(), 1, 1);
    let early = assets.unload(&mut renderer, Model::named(LEFT));
    let mut run = Run::of(Plan::default(), assets);
    run.shoot();
    run.load(LEFT, &plain(LEFT));
    assert_eq!(early, Err(Refused::Place.into()));
}

#[path = "../../glb/tests/files/mod.rs"]
mod images;

#[test]
fn ktx2_layers_fit_their_encoded_budget_and_draw_like_rgba() {
    use exact_game_asset::model_picture::{Encoding, Mips};
    use exact_gpu_device::Capabilities as C;
    use exact_gpu_wgpu::WgpuDevice;

    for image in [images::UASTC, images::ETC1S] {
        let bytes = images::basisu(&[image]);
        let mut reference = None::<Vec<u8>>;
        for (caps, encoding) in [
            (C::default(), Encoding::Rgba8),
            (C::TEXTURE_COMPRESSION_ASTC, Encoding::Astc4x4),
            (C::TEXTURE_COMPRESSION_BC, Encoding::Bc7),
        ] {
            let budget = Budget {
                picture_bytes: 2 * encoding.chain_bytes(256) as u64,
                ..Budget::default()
            };
            let chosen = ModelAssets::upload_encoding(caps);
            let short = Budget {
                picture_bytes: budget.picture_bytes - 1,
                ..budget
            };
            let refusal =
                exact_game_glb::convert_encoded(&bytes, LEFT, 1, &short, chosen).unwrap_err();
            assert!(refusal.message.contains("picture_bytes"));
            assert_eq!(chosen, encoding);
            let model = exact_game_glb::convert_encoded(&bytes, LEFT, 1, &budget, chosen).unwrap();
            assert_eq!(model.pictures.len(), 2);
            for p in &model.pictures {
                assert_eq!(Mips::read(&p.record).unwrap().encoding, encoding);
            }
            let empty = catalogue(None, &[]).unwrap();
            let assets = ModelAssets::with_limit(
                Shelf::default(),
                &empty,
                caps,
                budget.picture_bytes + 4096,
            )
            .unwrap();
            let mut reservation = room();
            reservation.data_layers[0] = 1;
            let assets = assets.reserve_for(reservation, caps).unwrap();
            let mut run = Run::with_caps(
                Plan {
                    no_right: true,
                    ..Plan::default()
                },
                assets,
                caps,
            );
            run.shoot();
            run.load(LEFT, &model);
            let commands = run.frames.iter().flat_map(|frame| &frame.commands);
            let mut pools = Vec::new();
            let mut written = 0;
            for command in commands {
                match command {
                    Command::CreateMipTexture(t, desc, _) if desc.size.width == 256 => {
                        pools.push(*t)
                    }
                    Command::WriteTexture(t, _, bytes, ..)
                    | Command::WriteTextureMip(t, _, bytes, ..)
                        if pools.contains(t) =>
                    {
                        written += u64::from(bytes.length)
                    }
                    _ => {}
                }
            }
            assert_eq!(written, budget.picture_bytes);
            let Ok(mut gpu) = pollster::block_on(WgpuDevice::new(caps)) else {
                assert_ne!(encoding, Encoding::Rgba8);
                continue;
            };
            let pixels = device::draw(&mut gpu, &run.frames).pop().unwrap();
            assert!(lit(&pixels) > 50);
            if let Some(original) = &reference {
                let sum: f64 = pixels
                    .iter()
                    .zip(original)
                    .map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2))
                    .sum();
                let error = (sum / pixels.len() as f64).sqrt();
                eprintln!("{encoding:?} {} bytes, RMSE {error}", budget.picture_bytes);
                assert!(error < 4.);
            } else {
                reference = Some(pixels);
            }
        }
    }
}

#[test]
fn late_layers_require_the_grants_used_to_open_the_catalogue() {
    let empty = catalogue(None, &[]).unwrap();
    for caps in [
        Capabilities::TEXTURE_COMPRESSION_ASTC,
        Capabilities::TEXTURE_COMPRESSION_BC,
    ] {
        let assets = ModelAssets::new(Shelf::default(), &empty).unwrap();
        assert!(matches!(
            assets.reserve_for(room(), caps),
            Err(Refused::UnsupportedEncoding)
        ));
    }
}
