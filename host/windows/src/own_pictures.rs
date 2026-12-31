//! Pictures that a module saved or the person chose (LLP 1271.003 D1).
use crate::detail::Detail;
use crate::picture::{shown, File, Shown};
use crate::Artwork;
use display::Picture;
use std::collections::HashMap;
use std::io::Read;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const ROOT: &str = "app:/data/";
const MOST_BYTES: u64 = 32 << 20;
/// How long a failure stands, and a finished picture waits for a page that moved on.
const KEPT: Duration = Duration::from_secs(10);

#[cfg(feature = "provider-images")]
type Selection = (Weak<std::fs::File>, std::ops::Range<u64>);

#[cfg(feature = "provider-images")]
pub(crate) type Picked = Arc<Mutex<HashMap<String, Selection>>>;

#[cfg(feature = "provider-images")]
pub(crate) fn picked(source: &str) -> bool {
    source.starts_with("app:/tmp/picked/")
        && source
            .rsplit_once('/')
            .is_some_and(|(_, index)| index.parse::<usize>().is_ok())
}

#[cfg(feature = "provider-images")]
impl Artwork {
    /// A selection shares one temporary file. Only the window keeps it alive.
    pub fn picked(&self, name: &str, copy: &Arc<std::fs::File>, span: std::ops::Range<u64>) {
        if let Some(decoders) = &self.decoders {
            let mut picked = decoders.1.lock().unwrap();
            // Sweep once per selection, even when a folder holds thousands of files.
            if name.ends_with("/0") {
                picked.retain(|_, (file, _)| file.strong_count() != 0);
            }
            picked.insert(name.into(), (Arc::downgrade(copy), span));
        }
    }

    fn selection(&self, source: &str) -> Result<Vec<u8>, String> {
        let (copy, span) = self
            .decoders
            .as_ref()
            .and_then(|d| d.1.lock().unwrap().get(source).cloned())
            .ok_or("Unknown selection")?;
        let copy = copy.upgrade().ok_or("The window released this selection")?;
        let size = span
            .end
            .checked_sub(span.start)
            .ok_or("Invalid file range")?;
        if size > MOST_BYTES {
            return Err("A chosen picture can have at most 32 MiB".into());
        }
        let mut bytes = vec![0; size as usize];
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            copy.read_exact_at(&mut bytes, span.start)
                .map_err(|e| e.to_string())?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let mut at = 0;
            while at < bytes.len() {
                let n = copy
                    .seek_read(&mut bytes[at..], span.start + at as u64)
                    .map_err(|e| e.to_string())?;
                if n == 0 {
                    return Err("The selected file ended early".into());
                }
                at += n;
            }
        }
        Ok(bytes)
    }
}

/// Whether `source` names a file of the app itself.
pub(crate) fn owns(source: &str) -> bool {
    #[cfg(feature = "clipboard-read-image")]
    if exact_linux_api::pasted::names(source) {
        return true;
    }
    #[cfg(feature = "provider-images")]
    if picked(source) {
        return true;
    }
    source.starts_with(ROOT)
}

enum State {
    /// With the natural size of the picture that the page shows until a larger one is here.
    Loading(Option<(f32, f32)>),
    Ready(Instant, Shown),
    /// The page holds the picture. One decoded still can be 64 MiB, so nothing else does.
    Taken((f32, f32)),
    Failed(Instant, Arc<str>),
}

type Held = Arc<Mutex<HashMap<String, State>>>;
type Wake = Box<dyn Fn() + Send>;

/// What became of each picture.
#[derive(Clone, Default)]
pub(crate) struct Own(Held);

impl Own {
    /// A picture's natural size, or its failure. `None` while it loads.
    pub(crate) fn outcome(&self, source: &str) -> Option<Result<(f32, f32), Arc<str>>> {
        match self.0.lock().unwrap().get(source)? {
            State::Loading(size) => size.map(Ok),
            State::Ready(_, shown) => Some(Ok(shown.natural)),
            State::Taken(size) => Some(Ok(*size)),
            State::Failed(_, error) => Some(Err(error.clone())),
        }
    }
}

/// The first request for a file starts the thread that reads it.
pub(crate) struct Files {
    own: Own,
    art: Arc<Artwork>,
    detail: Detail,
    wake: Option<Wake>,
    /// Each file's source, and whether it failed before.
    work: Option<mpsc::Sender<(String, bool)>>,
}

impl Files {
    pub(crate) fn new(
        art: Arc<Artwork>,
        detail: Detail,
        wake: Weak<impl Fn() + Send + Sync + 'static>,
    ) -> (Self, Own) {
        let own = Own::default();
        let wake = Box::new(move || {
            if let Some(wake) = wake.upgrade() {
                wake();
            }
        });
        let files = Self {
            own: own.clone(),
            art,
            detail,
            wake: Some(wake),
            work: None,
        };
        (files, own)
    }

    /// The picture once it is ready. The page asks again only after it has dropped it.
    pub(crate) fn ask(&mut self, source: &str) -> Option<Picture> {
        let mut held = self.own.0.lock().unwrap();
        match held.get(source) {
            Some(State::Loading(_)) => return None,
            Some(State::Failed(at, _)) if at.elapsed() < KEPT => return None,
            Some(State::Ready(_, shown)) => {
                let taken = State::Taken(shown.natural);
                let Some(State::Ready(_, shown)) = held.insert(source.into(), taken) else {
                    unreachable!()
                };
                self.detail.gives(source, &shown);
                return Some(shown.picture);
            }
            _ => (),
        }
        let shown = match held.get(source) {
            Some(State::Taken(size)) if self.detail.wants(source) => Some(*size),
            _ => None,
        };
        let before = held.insert(source.into(), State::Loading(shown));
        let again = matches!(before, Some(State::Failed(..)));
        drop(held);
        if let Some(wake) = self.wake.take() {
            let (work, asked) = mpsc::channel::<(String, bool)>();
            let own = self.own.0.clone();
            let (art, detail) = (self.art.clone(), self.detail.clone());
            std::thread::spawn(move || loop {
                let next = if expire(&own) {
                    asked.recv_timeout(KEPT)
                } else {
                    asked.recv().map_err(Into::into)
                };
                match next {
                    Ok((source, again)) => {
                        let state = match read(&art, &source, &detail) {
                            Ok(shown) => State::Ready(Instant::now(), shown),
                            Err(error) => {
                                if !again {
                                    eprintln!("Windows cannot show {source}: {error}");
                                }
                                State::Failed(Instant::now(), error.into())
                            }
                        };
                        let mut own = own.lock().unwrap();
                        let state = match (own.get(&source), state) {
                            // The page keeps the picture that it has.
                            (Some(State::Loading(Some(size))), State::Failed(..))
                                if !detail.empty(&source) =>
                            {
                                detail.holds(&source, None);
                                State::Taken(*size)
                            }
                            (_, state) => state,
                        };
                        own.insert(source, state);
                        drop(own);
                        wake();
                    }
                    Err(RecvTimeoutError::Timeout) => (),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            });
            self.work = Some(work);
        }
        let _ = self.work.as_ref()?.send((source.into(), again));
        None
    }
}

/// Drop the pictures that no page took in time. Whether others still wait.
fn expire(own: &Held) -> bool {
    let mut held = own.lock().unwrap();
    held.retain(|_, state| !matches!(state, State::Ready(at, _) if at.elapsed() >= KEPT));
    held.values().any(|state| matches!(state, State::Ready(..)))
}

fn read(art: &Artwork, source: &str, detail: &Detail) -> Result<Shown, String> {
    let within = |length: u64| match length {
        0..=MOST_BYTES => Ok(()),
        _ => Err(format!(
            "it has {length} bytes. The limit is {MOST_BYTES} (32 MiB)."
        )),
    };
    #[cfg(feature = "provider-images")]
    if picked(source) {
        let bytes = art.selection(source)?;
        if let Some(answer) = module(art, source, &bytes, detail.target(source)) {
            return answer;
        }
        return shown(
            Arc::new(bytes),
            File::Named,
            &art.codec,
            &detail.cover(source, false),
        );
    }
    let show = |bytes: Vec<u8>| {
        within(bytes.len() as u64)?;
        let cover = detail.cover(source, false);
        let bytes = Arc::new(bytes);
        #[cfg(feature = "provider-images")]
        let input = bytes.clone();
        let result = shown(bytes, File::Saved, &art.codec, &cover);
        #[cfg(feature = "provider-images")]
        if result.is_err() && source.starts_with(ROOT) {
            if let Some(answer) = module(art, source, &input, detail.target(source)) {
                return answer;
            }
        }
        result
    };
    #[cfg(feature = "clipboard-read-image")]
    if exact_linux_api::pasted::names(source) {
        let bytes = art
            .pasted
            .read(source, MOST_BYTES + 1)
            .ok_or("Unknown pasted picture")?;
        return show(bytes);
    }
    let folder = art.folder.as_ref().ok_or("Missing app folder")?;
    let file = exact_fs::open_data_file(folder, source).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    within(length)?;
    let mut bytes = Vec::with_capacity(length as usize);
    let read = file.take(MOST_BYTES + 1).read_to_end(&mut bytes);
    read.map_err(|e| e.to_string())?;
    // The module can still be writing, so check the length again.
    show(bytes)
}

#[cfg(feature = "provider-images")]
pub(crate) fn module(
    art: &Artwork,
    source: &str,
    bytes: &[u8],
    cover: Option<(u32, u32)>,
) -> Option<Result<Shown, String>> {
    let edge = u32::from(exact_linux_api::PACKAGED_EDGE);
    let target = cover
        .filter(|&(w, h)| w != 0 && h != 0)
        .unwrap_or((edge, edge));
    let answer = decode(art, source, bytes, target)?;
    Some(answer.and_then(|(raster, natural)| decoded(raster, natural, target)))
}

#[cfg(feature = "provider-images")]
pub(crate) type Decoded = Result<(exact_linux_api::Raster, (u32, u32)), String>;

/// The pixels that a module gives for `target`, and the size of the original. `None` if no module
/// can get or know the file.
#[cfg(feature = "provider-images")]
fn decode(art: &Artwork, source: &str, bytes: &[u8], target: (u32, u32)) -> Option<Decoded> {
    use exact_linux_api::providers::Saved;
    let decoders = &art.decoders.as_ref()?.0;
    if !Saved::accepts(source, bytes) {
        return None;
    }
    let _guard = art.codec.0.lock().unwrap();
    if exact_linux_api::own_file(source) {
        return decoders.get(Saved::owner(source)?)?(bytes, target);
    }
    decoders.values().find_map(|decode| decode(bytes, target))
}

/// What a module makes of the file that a declared source answered, for the size of the original.
#[cfg(feature = "provider-images")]
pub(crate) fn answered(art: &Artwork, bytes: &[u8]) -> Option<Decoded> {
    decode(art, exact_linux_api::SOURCE_PICTURE, bytes, (1, 1))
}

#[cfg(feature = "provider-images")]
fn decoded(
    raster: exact_linux_api::Raster,
    natural: (u32, u32),
    target: (u32, u32),
) -> Result<Shown, String> {
    let size = (raster.width, raster.height);
    // A decoder can choose a smaller level. Asking again for the same box would loop.
    let covered = (size.0.max(target.0), size.1.max(target.1));
    let limit = (size != natural).then_some(crate::detail::Limit::Covered(covered));
    #[cfg(all(windows, feature = "uniform"))]
    let file = Some(crate::uniform::File::pixels(raster, natural));
    #[cfg(all(windows, feature = "uniform"))]
    let picture = Picture {
        width: 1,
        height: 1,
        pixels: vec![0],
    };
    #[cfg(not(all(windows, feature = "uniform")))]
    let picture = crate::picture::fit(raster, u16::MAX)?;
    Ok(Shown {
        picture,
        natural: (natural.0 as f32, natural.1 as f32),
        limit,
        #[cfg(all(windows, feature = "uniform"))]
        file,
    })
}

#[cfg(all(test, feature = "provider-images"))]
#[test]
fn saved_decoder_respects_ownership_limits_and_an_unknown_box() {
    let mut art = Artwork::default();
    let decoder: exact_linux_api::providers::Decoder = Arc::new(|_, target| {
        assert_eq!(target, (2048, 2048));
        let raster = exact_linux_api::Raster {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        Some(Ok((raster, (4000, 3000))))
    });
    art.decoders
        .get_or_insert_with(Default::default)
        .0
        .insert("photo".into(), decoder);
    let source = "app:/data/modules/photo/file";
    let ask = |name, file: &[u8]| module(&art, name, file, Some((100, 0)));
    assert!(ask("app:/data/modules/other/file", b"DOT").is_none());
    assert!(ask(source, b"\x89PNG\r\n\x1a\n").is_none());
    let mut heic = include_bytes!("../tests/files/red.heic").to_vec();
    heic.resize((8 << 20) + 1, 0);
    assert!(ask(source, &heic).is_none());
    let shown = ask(source, b"DOT").unwrap().unwrap();
    assert_eq!(shown.natural, (4000., 3000.));
    assert_eq!(
        shown.limit,
        Some(crate::detail::Limit::Covered((2048, 2048)))
    );
}

#[cfg(all(test, feature = "provider-images"))]
#[test]
fn saved_decoder_keeps_the_thumbnail_when_growth_fails() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("modules/photo");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a"), b"DOT").unwrap();
    let source = "app:/data/modules/photo/a";
    let mut art = Artwork::default();
    art.folder = Some(data.path().to_owned());
    let decoder: exact_linux_api::providers::Decoder = Arc::new(|_, target| {
        if target == (80, 60) {
            return Some(Err("no larger picture".into()));
        }
        assert_eq!(target, (40, 30));
        let raster = exact_linux_api::Raster {
            width: 40,
            height: 30,
            rgba: vec![255; 40 * 30 * 4],
        };
        Some(Ok((raster, (4000, 3000))))
    });
    art.decoders
        .get_or_insert_with(Default::default)
        .0
        .insert("photo".into(), decoder);
    let (send, done) = mpsc::channel();
    let wake = Arc::new(move || send.send(()).unwrap());
    let detail = Detail::default();
    let (mut files, own) = Files::new(Arc::new(art), detail.clone(), Arc::downgrade(&wake));
    let ask = |files: &mut Files, size, growing| {
        detail.request(source, size);
        assert_eq!(detail.wants(source), growing);
        assert!(files.ask(source).is_none());
        done.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(own.outcome(source), Some(Ok((4000., 3000.))));
    };
    ask(&mut files, (40, 30), false);
    let _thumbnail = files.ask(source).unwrap();
    ask(&mut files, (80, 60), true);
    assert!(!detail.wants(source));
}

#[cfg(all(test, feature = "provider-images"))]
#[test]
fn a_new_selection_forgets_released_copies() {
    let mut art = Artwork::default();
    art.decoders = Some(Default::default());
    art.picked("old/0", &Arc::new(tempfile::tempfile().unwrap()), 0..1);
    let copy = Arc::new(tempfile::tempfile().unwrap());
    art.picked("new/0", &copy, 0..1);
    art.picked("new/1", &copy, 1..2);
    assert_eq!(art.decoders.unwrap().1.lock().unwrap().len(), 2);
}

#[cfg(all(test, feature = "provider-images"))]
#[test]
fn chosen_baseline_jpeg_uses_the_builtin_file_limit() {
    use std::io::Write;
    let mut art = Artwork::default();
    art.decoders = Some(Default::default());
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&crate::tests::large::jpeg(80, 60)).unwrap();
    let size = 9 << 20;
    file.set_len(size).unwrap();
    let copy = Arc::new(file);
    let name = "app:/tmp/picked/1/0";
    art.picked(name, &copy, 0..size);
    let detail = Detail::default();
    assert_eq!(read(&art, name, &detail).unwrap().natural, (80., 60.));
    art.picked(name, &copy, 0..MOST_BYTES + 1);
    assert!(art.selection(name).unwrap_err().contains("32 MiB"));
}
