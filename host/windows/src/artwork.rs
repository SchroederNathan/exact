//! The pictures, symbols and vectors packed with an app (LLP 1271.003).
use crate::detail::Detail;
use crate::picture::File;
use crate::web_pictures::Web;
use display::frame::Place;
use display::host::artwork::{Art, Artist, Near, Part, Subject};
use display::{Picture, Pictures};
use exact_core_plan::vocab::{NodeType, PropId};
use exact_plan::{BindingKind, Plan};
use exact_vector::record::{decode_runtime, Dynamic, Record, Row};
use exact_vector::shapes::{Drawing, Element, ShapeValues};
use exact_windows_raster::Inks;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The most pixels one drawing holds. A larger box stretches a drawing of this size.
const DRAWN: u64 = 16 << 20;
/// Drawings kept between frames, in pixels.
const KEPT: usize = 4 << 20;
/// How long a finished picture waits for a page that moved on.
const UNTAKEN: Duration = Duration::from_secs(10);

#[cfg(feature = "provider-images")]
#[derive(Clone, Default)]
pub struct Decoders(
    pub BTreeMap<String, exact_linux_api::providers::Decoder>,
    pub(crate) crate::own_pictures::Picked,
);

#[cfg(feature = "provider-images")]
impl std::fmt::Debug for Decoders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.0.keys()).finish()
    }
}

/// What a package holds beside its plan.
#[derive(Clone, Debug, Default)]
pub struct Artwork {
    /// Encoded files by the source an image names.
    pub pictures: BTreeMap<String, Vec<u8>>,
    symbols: BTreeMap<String, Record>,
    vectors: BTreeMap<u32, Drawing>,
    /// Decodes the HEIC and AVIF stills of the network and the app's folder.
    pub codec: crate::Codec,
    /// Where the app saves files, which `app:/data/` names.
    #[cfg(feature = "own-pictures")]
    pub folder: Option<std::path::PathBuf>,
    #[cfg(feature = "provider-images")]
    pub decoders: Option<Box<Decoders>>,
    #[cfg(feature = "clipboard-read-image")]
    pub(crate) pasted: exact_linux_api::pasted::Pasted,
}

impl Artwork {
    /// Symbols go by their name after `symbol:`, and vectors by their place in the plan.
    pub fn read(
        pictures: BTreeMap<String, Vec<u8>>,
        symbols: &BTreeMap<String, Vec<u8>>,
        vectors: &BTreeMap<u32, Vec<u8>>,
    ) -> Result<Self, String> {
        fn read<K: Clone + Ord, V>(
            all: &BTreeMap<K, Vec<u8>>,
            one: impl Fn(&[u8]) -> Result<V, &'static str>,
        ) -> Result<BTreeMap<K, V>, String> {
            all.iter()
                .map(|(key, bytes)| Ok((key.clone(), one(bytes)?)))
                .collect()
        }
        Ok(Self {
            pictures,
            symbols: read(symbols, decode_runtime)?,
            vectors: read(vectors, Drawing::read)?,
            codec: Default::default(),
            #[cfg(feature = "own-pictures")]
            folder: None,
            #[cfg(feature = "provider-images")]
            decoders: None,
            #[cfg(feature = "clipboard-read-image")]
            pasted: Default::default(),
        })
    }

    /// The drawing of each `svg` by its place in the plan.
    #[cfg(all(windows, feature = "uniform"))]
    pub(crate) fn vectors(&self) -> &BTreeMap<u32, Drawing> {
        &self.vectors
    }

    /// The drawing of each symbol by its name.
    #[cfg(all(windows, feature = "uniform"))]
    pub(crate) fn symbols(&self) -> impl Iterator<Item = (&str, Option<Drawing>)> {
        let read = |symbol| Drawing::read(&exact_vector::record::try_encode(symbol).ok()?).ok();
        let all = self.symbols.iter();
        all.map(move |(name, symbol)| (name.as_str(), read(symbol)))
    }

    /// Whether a plan shows a picture or a drawing.
    pub fn needed(plan: &Plan) -> bool {
        let shows = [NodeType::Image as u8, NodeType::Svg as u8];
        plan.nodes.iter().any(|n| shows.contains(&n.node_type))
            || cfg!(feature = "video-feed") && exact_core_plan::native_tables::video_poster(plan)
    }

    fn owns(_source: &str) -> bool {
        #[cfg(feature = "own-pictures")]
        return crate::own_pictures::owns(_source);
        #[cfg(not(feature = "own-pictures"))]
        false
    }

    /// Every picture and drawing required by the plan is here.
    pub(crate) fn covers(&self, plan: &Plan) -> Result<(), String> {
        for source in sources(plan)
            .into_iter()
            .flat_map(|domain| exact_linux_api::packaged_sources(plan, domain))
        {
            let held = match source.strip_prefix("symbol:") {
                Some(name) => self.symbols.contains_key(name),
                None => {
                    source.is_empty()
                        || self.pictures.contains_key(&source)
                        || exact_linux_api::read_url(&source)
                        || Self::owns(&source)
                }
            };
            if !held {
                return Err(format!("The app's package has no picture `{source}`."));
            }
        }
        let drawn = |node: &exact_plan::NodesRow| node.node_type == NodeType::Svg as u8;
        for (site, _) in plan.nodes.iter().enumerate().filter(|(_, n)| drawn(n)) {
            if !self.vectors.contains_key(&(site as u32)) {
                return Err("The app's package has no drawing for an `svg`.".into());
            }
        }
        Ok(())
    }
}

/// Each image's literal sources, or `None` for a source that data supplies.
fn sources(plan: &Plan) -> Vec<Option<BTreeSet<String>>> {
    let mut found = Vec::new();
    for node in plan.nodes.iter() {
        for b in node.bindings.iter().map(|id| plan.binding(id)) {
            if b.kind == BindingKind::Prop
                && matches!(
                    PropId::from_wire(b.id),
                    Some(PropId::ImageSource | PropId::Poster)
                )
            {
                found.push(exact_linux_api::image_sources(plan, &node, &b));
            }
        }
    }
    found
}

/// Whether an image can name a picture outside the package.
pub(crate) fn remote(plan: &Plan) -> bool {
    let web = |names: BTreeSet<String>| names.iter().any(|s| exact_linux_api::read_url(s));
    sources(plan).into_iter().any(|names| names.is_none_or(web))
}

/// The file of a picture in the package.
struct Packed(Arc<Artwork>, String);

impl AsRef<[u8]> for Packed {
    fn as_ref(&self) -> &[u8] {
        &self.0.pictures[&self.1]
    }
}

/// The package's own pictures, each decoded when an image first shows it.
type Sizes = Arc<Mutex<HashMap<String, Result<(f32, f32), Arc<str>>>>>;

/// Give each image its picture from the package, the app's folder or the network.
pub(crate) fn pictures(
    artwork: Arc<Artwork>,
    mut web: Option<(Pictures, Web)>,
    detail: Detail,
    wake: std::sync::Weak<impl Fn() + Send + Sync + 'static>,
) -> (Pictures, Box<dyn Artist>) {
    let sizes = Sizes::default();
    #[cfg(feature = "own-pictures")]
    let mut own = {
        let enabled = artwork.folder.is_some();
        #[cfg(feature = "provider-images")]
        let enabled = enabled || artwork.decoders.is_some();
        enabled
            .then(|| crate::own_pictures::Files::new(artwork.clone(), detail.clone(), wake.clone()))
    };
    let painter = Painter {
        artwork: artwork.clone(),
        local: sizes.clone(),
        web: web.as_ref().map(|(_, web)| web.clone()),
        #[cfg(feature = "own-pictures")]
        own: own.as_ref().map(|(_, own)| own.clone()),
        detail: detail.clone(),
        wake: Box::new({
            let wake = wake.clone();
            move || {
                if let Some(wake) = wake.upgrade() {
                    wake();
                }
            }
        }),
        drawings: HashMap::new(),
        kept: 0,
    };
    let large = crate::picture::Decodes::default();
    let provide = move |source: &str| {
        if source.starts_with("symbol:") {
            return None;
        }
        if let Some(bytes) = artwork.pictures.get(source) {
            if matches!(sizes.lock().unwrap().get(source), Some(Err(_))) {
                return None;
            }
            // The uniform renderer decodes on threads of its own.
            let small = cfg!(feature = "uniform")
                || !(exact_linux_api::large_jpeg(bytes) || detail.can_wait(source));
            #[cfg(feature = "provider-images")]
            let ask = artwork.decoders.is_some()
                && (exact_linux_api::heif(bytes)
                    || exact_linux_api::providers::Saved::accepts(source, bytes));
            #[cfg(feature = "provider-images")]
            let small = small && !ask;
            let (packed, detail_of) = (artwork.clone(), detail.clone());
            let decode = move |source: &str| {
                #[cfg(feature = "provider-images")]
                if ask {
                    if let Some(answer) = crate::own_pictures::module(
                        &packed,
                        source,
                        &packed.pictures[source],
                        detail_of.target(source),
                    ) {
                        return answer;
                    }
                }
                let codec = packed.codec.clone();
                let bytes = Arc::new(Packed(packed, source.to_owned()));
                crate::picture::shown(bytes, File::Named, &codec, &detail_of.cover(source, true))
            };
            let shown = match large.take(source) {
                Some(Some(shown)) => shown,
                Some(None) => return None,
                None if small => decode(source),
                // The next one that is done wakes the page, which asks again.
                None if large.full() => return None,
                None => {
                    let wake = wake.clone();
                    let done = move || {
                        if let Some(wake) = wake.upgrade() {
                            wake();
                        }
                    };
                    large.start(source.to_owned(), UNTAKEN, decode, done);
                    return None;
                }
            };
            let size = match &shown {
                Ok(shown) => Ok(shown.natural),
                Err(error) => {
                    eprintln!("Windows cannot show {source}: {error}");
                    #[cfg(feature = "provider-images")]
                    if ask && detail.has_thumbnail(source) {
                        detail.holds(source, None);
                        return None;
                    }
                    Err(error.as_str().into())
                }
            };
            sizes.lock().unwrap().insert(source.to_owned(), size);
            let shown = shown.ok()?;
            detail.gives(source, &shown);
            return Some(shown.picture);
        }
        #[cfg(feature = "own-pictures")]
        if crate::own_pictures::owns(source) {
            return own.as_mut()?.0.ask(source);
        }
        web.as_mut().and_then(|(ask, _)| ask(source))
    };
    (Box::new(provide), Box::new(painter))
}

#[derive(Eq, Hash, PartialEq)]
enum Name {
    Symbol(String),
    Vector(u32),
    /// A drawing with loops, and the place in the scene of each element in it.
    Loops(u32, Vec<(u32, Option<u32>, u32)>),
}

/// What makes two pictures of a drawing equal: its name, colours, bound shapes and size. A drawing
/// with loops has the colours and shapes of all its elements.
type Key = (Name, Inks, Vec<Option<ShapeValues>>, (u32, u32));

struct Painter {
    artwork: Arc<Artwork>,
    local: Sizes,
    web: Option<Web>,
    #[cfg(feature = "own-pictures")]
    own: Option<crate::own_pictures::Own>,
    detail: Detail,
    wake: Box<dyn Fn()>,
    drawings: HashMap<Key, Rc<Picture>>,
    kept: usize,
}

impl Artist for Painter {
    fn draw(&mut self, art: &Art<'_>) -> Option<Rc<Picture>> {
        let parts = match art.subject {
            Subject::Vector { parts, .. } => parts,
            Subject::Symbol(_) => &[],
        };
        let part = |site| parts.iter().find(|part| part.site == site);
        let (name, rows) = match art.subject {
            Subject::Symbol(name) => (
                Name::Symbol(name.to_owned()),
                &*self.artwork.symbols.get(name)?.rows,
            ),
            Subject::Vector { site, .. } => {
                let drawing = self.artwork.vectors.get(&site)?;
                let place = |part: &Part<'_>| (part.node, part.parent, part.site);
                let name = match drawing.has_loops() {
                    true => Name::Loops(site, parts.iter().map(place).collect()),
                    false => Name::Vector(site),
                };
                (name, drawing.rows())
            }
        };
        // A part inside a branch that is not shown has no colour.
        let ink = |row: &Row, part: Option<&Part<'_>>| {
            part.map_or(0, |part| match row.what {
                Dynamic::Fill => part.fill,
                Dynamic::Stroke => part.stroke,
                _ => part.current,
            })
        };
        let inks = |bound| Inks {
            current: art.ink,
            bound,
            dark: art.dark,
        };
        let size = bounded(art.size);
        let (bound, shapes) = if let Name::Loops(..) = name {
            let colours = parts.iter().flat_map(|p| [p.current, p.fill, p.stroke]);
            let shapes = parts.iter().map(|part| Some(part.shape.clone()));
            (colours.collect(), shapes.collect())
        } else {
            let follows = rows.iter().filter(|row| row.what.shape().is_some());
            let shapes = follows.map(|row| part(row.site).map(|part| part.shape.clone()));
            let colours = rows.iter().map(|row| ink(row, part(row.site)));
            (colours.collect(), shapes.collect())
        };
        let key = (name, inks(bound), shapes, size);
        if let Some(picture) = self.drawings.get(&key) {
            return Some(picture.clone());
        }
        let pixels = match art.subject {
            Subject::Symbol(name) => {
                exact_windows_raster::draw(self.artwork.symbols.get(name)?, &key.1, size)?
            }
            Subject::Vector { site, .. } => {
                let elements: Vec<_> = parts.iter().map(element).collect();
                let now = self.artwork.vectors.get(&site)?.now(&elements);
                let rows = now.record.rows.iter().zip(&now.from);
                let bound = rows.map(|(row, from)| ink(row, from.map(|i| &parts[i])));
                exact_windows_raster::draw(&now.record, &inks(bound.collect()), size)?
            }
        };
        if self.kept + pixels.len() > KEPT {
            self.drawings.clear();
            self.kept = 0;
        }
        self.kept += pixels.len();
        let picture = Rc::new(Picture {
            width: size.0,
            height: size.1,
            pixels,
        });
        self.drawings.insert(key, picture.clone());
        Some(picture)
    }

    fn drawn(&mut self, source: &str, place: Place) {
        if self.detail.drawn(source, place) {
            (self.wake)();
        }
    }

    fn expects(&mut self, source: &str, near: Near) {
        self.detail.expects(source, near);
    }

    fn keeps(&mut self, sources: &[&str], left: bool) {
        self.detail.keeps(sources, left);
    }

    fn wants(&self, source: &str) -> bool {
        self.detail.wants(source)
    }

    fn outcome(&mut self, source: &str) -> Option<Result<(f32, f32), Arc<str>>> {
        if self.artwork.pictures.contains_key(source) {
            return self.local.lock().unwrap().get(source).cloned();
        }
        #[cfg(feature = "own-pictures")]
        if crate::own_pictures::owns(source) {
            return self.own.as_ref()?.outcome(source);
        }
        self.web.as_ref()?.outcome(source)
    }
}

fn element<'a>(part: &Part<'a>) -> Element<'a> {
    Element {
        node: part.node,
        parent: part.parent,
        site: part.site,
        shape: part.shape,
    }
}

/// Reduce a very large box, keeping its shape.
fn bounded((w, h): (u32, u32)) -> (u32, u32) {
    let area = u64::from(w) * u64::from(h);
    let scale = (DRAWN as f64 / area as f64).sqrt();
    let side = |n: u32| match scale < 1.0 {
        true => ((f64::from(n) * scale) as u32).clamp(1, exact_windows_raster::LARGEST),
        false => n.min(exact_windows_raster::LARGEST),
    };
    (side(w), side(h))
}

#[cfg(all(test, feature = "provider-images"))]
#[test]
fn failed_packaged_enlargement_keeps_the_thumbnail() {
    let source = "assets/photo.jxl";
    let mut art = Artwork::default();
    art.pictures.insert(source.into(), b"custom".to_vec());
    art.decoders.get_or_insert_with(Default::default).0.insert(
        "photo".into(),
        Arc::new(|_, target| {
            if target != (40, 30) {
                return Some(Err("cannot enlarge".into()));
            }
            let raster = exact_linux_api::Raster {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            };
            Some(Ok((raster, (400, 300))))
        }),
    );
    let (send, done) = std::sync::mpsc::channel();
    let wake = Arc::new(move || send.send(()).unwrap());
    let detail = Detail::default();
    let (mut provide, mut painter) =
        pictures(Arc::new(art), None, detail.clone(), Arc::downgrade(&wake));
    for target in [(40, 30), (80, 60)] {
        detail.request(source, target);
        assert!(provide(source).is_none());
        done.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        assert_eq!(provide(source).is_some(), target == (40, 30));
        assert_eq!(painter.outcome(source), Some(Ok((400., 300.))));
        assert!(!painter.wants(source));
    }
}
