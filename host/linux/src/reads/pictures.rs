//! The pictures that declared sources answer (LLP 1162.003). Each stays in memory while a
//! resource holds it.
use super::{allow, failure, refused, response, room, Response};
use crate::HttpAnswer;
use exact_core_engine::{Capability, Picture};
use exact_engine_api::{FailureKind, Reply, Work};
use exact_linux_api::SOURCE_PICTURE;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{mpsc, Arc, Mutex, PoisonError};

#[cfg(feature = "picture-cache")]
mod cache;

#[cfg(feature = "picture-cache")]
impl super::Reads {
    pub fn cached(
        root: std::path::PathBuf,
        policy: exact_linux_api::PictureCache,
    ) -> Result<Self, String> {
        let path = root.display().to_string();
        let cache = cache::Cache::open(root, policy)
            .map_err(|e| format!("Cannot open pictureCache in {path}: {e}"))?;
        let mut reads = Self::open()?;
        Arc::get_mut(&mut reads.pictures).unwrap().cache = Some(Box::new(cache));
        Ok(reads)
    }
}

const MOST: usize = 16 << 20;
const WORKERS: usize = 4;

struct Fetch {
    #[cfg(feature = "picture-cache")]
    entry: Option<cache::Entry>,
    url: String,
    headers: Vec<(String, String)>,
    answer: HttpAnswer,
}

type Forget = Box<dyn Fn(&str) + Send>;
type Preview = Arc<dyn Fn(&str, exact_linux_api::Raster) + Send + Sync>;

#[derive(Default)]
struct Display {
    forget: Option<Forget>,
    preview: Option<(u32, Preview)>,
}

struct Checked {
    size: (u32, u32),
    preview: Option<(Preview, exact_linux_api::Raster)>,
}

/// Decodes a HEIC or AVIF still and gives its upright size.
type Codec = Box<dyn Fn(&[u8]) -> Result<(u32, u32), String> + Send>;

#[derive(Default)]
struct Held {
    last: u64,
    files: HashMap<String, Arc<Vec<u8>>>,
}

#[derive(Default)]
struct Store {
    held: Mutex<Held>,
    display: Mutex<Option<Box<Display>>>,
    /// One worker at a time decodes with it, because a codec holds the whole photo.
    codec: Mutex<Option<Codec>>,
    #[cfg(feature = "provider-images")]
    modules: Mutex<Option<exact_linux_api::providers::Decoder>>,
}

impl Store {
    /// Keep the bytes until the resource lets go of `picture`, and answer with its `Image`.
    fn keep(self: &Arc<Self>, picture: &Picture, bytes: Vec<u8>, checked: Checked) -> Reply {
        let key = {
            let mut held = self.held.lock().unwrap();
            held.last += 1;
            let key = format!("{SOURCE_PICTURE}{}", held.last);
            held.files.insert(key.clone(), bytes.into());
            key
        };
        let (width, height) = checked.size;
        if let Some((preview, pixels)) = checked.preview {
            preview(&key, pixels);
        }
        let body = format!(r#"{{"src":"{key}","width":{width},"height":{height}}}"#);
        let store = Arc::downgrade(self);
        picture.on_release(move || {
            if let Some(store) = store.upgrade() {
                store.release(&key);
            }
        });
        Reply::Response {
            status: 200,
            headers: Vec::new(),
            body: body.into_bytes(),
        }
    }

    /// The upright size of a picture that decodes to its end with the decoder that will show it.
    fn check(&self, bytes: &[u8]) -> Result<Checked, String> {
        let checked = self.built_in(bytes);
        #[cfg(feature = "provider-images")]
        if checked.is_err() {
            if let Some(size) = self.module(bytes) {
                return size.map(|size| Checked {
                    size,
                    preview: None,
                });
            }
        }
        checked
    }

    /// The size that a module of the app gives, or `None` if none can get or know the file.
    #[cfg(feature = "provider-images")]
    fn module(&self, bytes: &[u8]) -> Option<Result<(u32, u32), String>> {
        if !exact_linux_api::providers::Saved::accepts(SOURCE_PICTURE, bytes) {
            return None;
        }
        let decode = self.modules.lock().unwrap().clone()?;
        let _turn = self.codec.lock().unwrap_or_else(PoisonError::into_inner);
        Some(decode(bytes, (1, 1))?.map(|(_, natural)| natural))
    }

    fn built_in(&self, bytes: &[u8]) -> Result<Checked, String> {
        if !exact_linux_api::heif(bytes) {
            // A box of one pixel has a large JPEG reduced the most.
            let still = exact_linux_api::own_still(bytes, (1, 1))?;
            let size = still.natural;
            let preview = self
                .display
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|display| display.preview.as_ref())
                .filter(|(edge, _)| !still.large && size.0.max(size.1) <= *edge)
                .map(|(_, preview)| (preview.clone(), still.raster));
            return Ok(Checked { size, preview });
        }
        exact_linux_api::heif_fits(bytes)?;
        let codec = self.codec.lock().unwrap_or_else(PoisonError::into_inner);
        let size = codec.as_ref().ok_or("this host has no codec for it")?(bytes)?;
        Ok(Checked {
            size,
            preview: None,
        })
    }

    fn release(&self, key: &str) {
        self.held.lock().unwrap().files.remove(key);
        if let Some(forget) = self
            .display
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|display| display.forget.as_ref())
        {
            forget(key);
        }
    }
}

/// A page of pictures waits in a queue of its own, so it cannot fill the one of the data reads.
pub struct SourcePictures {
    #[cfg(feature = "picture-cache")]
    pub(crate) cache: Option<Box<cache::Cache>>,
    store: Arc<Store>,
    agent: ureq::Agent,
    queue: Mutex<Option<mpsc::Sender<Fetch>>>,
}

impl SourcePictures {
    pub(super) fn new(agent: ureq::Agent) -> Self {
        let pictures = Self {
            #[cfg(feature = "picture-cache")]
            cache: None,
            store: Arc::default(),
            agent,
            queue: Mutex::default(),
        };
        #[cfg(all(target_os = "linux", feature = "reads"))]
        pictures.decode_with(Box::new(crate::desktop::heif_size));
        pictures
    }

    /// Read HEIC and AVIF with the `codec` of the computer. Without one they are no pictures.
    pub fn decode_with(&self, codec: Codec) {
        *self.store.codec.lock().unwrap() = Some(codec);
    }

    /// Ask the app's modules for the size of a picture that the computer cannot read.
    #[cfg(feature = "provider-images")]
    pub fn ask_modules(&self, decoder: Option<exact_linux_api::providers::Decoder>) {
        *self.store.modules.lock().unwrap() = decoder;
    }

    /// The file at an address that a resource still holds.
    pub fn get(&self, source: &str) -> Option<Arc<Vec<u8>>> {
        self.store.held.lock().unwrap().files.get(source).cloned()
    }

    /// How many pictures the resources hold.
    pub fn count(&self) -> usize {
        self.store.held.lock().unwrap().files.len()
    }

    /// Offer a complete raster to the display before queuing its answer.
    pub fn preview_with(&self, edge: u32, preview: Preview) {
        self.store
            .display
            .lock()
            .unwrap()
            .get_or_insert_default()
            .preview = Some((edge, preview));
    }

    /// Call `forget` with the address of each picture that a resource lets go of.
    pub fn forget_with(&self, forget: Forget) {
        self.store
            .display
            .lock()
            .unwrap()
            .get_or_insert_default()
            .forget = Some(forget);
    }

    pub(super) fn submit(&self, work: &Work<Capability>, answer: HttpAnswer) {
        self.submit_source(work, answer, "");
    }

    pub(crate) fn submit_source(&self, work: &Work<Capability>, answer: HttpAnswer, _source: &str) {
        if !sendable(work) {
            return answer.give(refused("a picture needs a GET to its declared address"));
        }
        let fetch = Fetch {
            #[cfg(feature = "picture-cache")]
            entry: self
                .cache
                .as_ref()
                .and_then(|cache| cache.entry(_source, &work.url, work.forced)),
            url: work.url.clone(),
            headers: work.headers.clone(),
            answer,
        };
        let mut queue = self.queue.lock().unwrap();
        if queue.is_none() {
            match self.open() {
                Ok(opened) => *queue = Some(opened),
                Err(_) => return fetch.answer.give(refused("no thread for the picture")),
            }
        }
        // The workers end only when this sender does. A dropped answer fails its request.
        let _ = queue.as_ref().unwrap().send(fetch);
    }

    fn open(&self) -> std::io::Result<mpsc::Sender<Fetch>> {
        let (send, receive) = mpsc::channel::<Fetch>();
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..WORKERS {
            let (receive, agent, store) = (receive.clone(), self.agent.clone(), self.store.clone());
            std::thread::Builder::new()
                .name("exact-picture".into())
                .spawn(move || loop {
                    let next = receive.lock().unwrap().recv();
                    let Ok(fetch) = next else { break };
                    // The row can have left before its turn came.
                    if !fetch.answer.closed() {
                        let reply = store.fetch(&agent, &fetch).unwrap_or_else(failure);
                        fetch.answer.give(reply);
                    }
                })?;
        }
        Ok(send)
    }
}

impl Store {
    fn fetch(self: &Arc<Self>, agent: &ureq::Agent, fetch: &Fetch) -> Result<Reply, ureq::Error> {
        let Some(picture) = fetch.answer.picture() else {
            return Ok(refused("the request wants no picture"));
        };
        #[cfg(feature = "picture-cache")]
        if let Some(bytes) = fetch.entry.as_ref().and_then(cache::Entry::load) {
            if let Ok(checked) = self.check(&bytes) {
                return Ok(self.keep(picture, bytes, checked));
            }
        }
        let mut request = allow(agent.get(&fetch.url), fetch.answer.limit);
        for (name, value) in &fetch.headers {
            request = request.header(name, value);
        }
        let reply = request.call()?;
        if !reply.status().is_success() {
            return response(reply);
        }
        #[cfg(feature = "picture-cache")]
        let save = fetch.entry.as_ref().filter(|_| cache::permitted(&reply));
        let Some(bytes) = body(reply, &fetch.answer)? else {
            return Ok(refused("the picture is larger than 16 MiB"));
        };
        let checked = match self.check(&bytes) {
            Ok(checked) => checked,
            Err(error) => {
                eprintln!("A source answered no picture that can be shown: {error}");
                return Ok(Reply::Failed {
                    kind: FailureKind::Decode,
                    message: "the reply is no picture".into(),
                });
            }
        };
        #[cfg(feature = "picture-cache")]
        if let Some(entry) = save.filter(|_| !fetch.answer.closed()) {
            entry.save(&bytes);
        }
        Ok(self.keep(picture, bytes, checked))
    }
}

/// The body, or `None` above the limit. It stops once nobody wants the picture.
fn body(mut reply: Response, answer: &HttpAnswer) -> Result<Option<Vec<u8>>, ureq::Error> {
    let most = MOST as u64 + 1;
    let mut bytes = room(&reply, most);
    let mut reader = reply
        .body_mut()
        .with_config()
        .limit(most + 1)
        .reader()
        .take(most);
    while !answer.closed() {
        if (&mut reader).take(64 << 10).read_to_end(&mut bytes)? == 0 {
            break;
        }
    }
    Ok(Some(bytes).filter(|bytes| bytes.len() <= MOST))
}

/// Admission checked the plan. A parameter can still have made another address.
pub(crate) fn sendable(work: &Work<Capability>) -> bool {
    work.method == "GET" && work.body.is_empty() && exact_linux_api::read_url(&work.url)
}

#[cfg(test)]
pub(crate) mod tests;
