//! Stills an app names by URL (LLP 1197 D1). Their workers are separate from the
//! data reads, so a page of pictures cannot fill the queue a source needs.
use crate::detail::Detail;
use crate::picture::{decodes, shown, Codec, File, Shown};
use display::reads::{Reads, SourcePictures};
use display::Pictures;
use exact_linux_api::SOURCE_PICTURE;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// The decoded bytes kept for sources that leave the display and can return.
const KEPT: usize = 32 << 20;
/// The bytes of the files kept beside them, for pictures that wait for the view or can grow.
const FILES: usize = 64 << 20;
const RETRY: Duration = Duration::from_secs(10);
/// What `error` gets for a picture that no decoder saw.
const UNREAD: &str = "error";

enum State {
    /// With the picture that the page shows until the larger one is here.
    Loading(Option<Shown>),
    /// Whether the page has yet to take it, and the file while a larger box would get more
    /// pixels from it.
    Ready(Shown, bool, Option<Arc<Vec<u8>>>),
    Failed(Arc<str>),
}

#[derive(Default)]
struct Kept(HashMap<String, (Instant, State)>);

impl Kept {
    fn start(&mut self, url: &str, submit: impl FnOnce(Option<Arc<Vec<u8>>>) -> bool) {
        let file = match self.0.get(url) {
            Some((_, State::Ready(.., file))) => file.clone(),
            _ => None,
        };
        // Keep the file until a worker accepts it. A full queue or a failed spawn can retry.
        if submit(file) {
            let shown = match self.0.remove(url) {
                Some((_, State::Ready(shown, ..))) => Some(shown),
                _ => None,
            };
            self.0
                .insert(url.to_owned(), (Instant::now(), State::Loading(shown)));
        }
    }

    /// Keep this result, and make room for it: drop the oldest files, first of pictures that
    /// are decoded, and then the oldest pictures. A request in flight keeps its place, and so
    /// does a picture that waits with its file.
    fn finish(&mut self, key: String, result: State) {
        self.0.insert(key.clone(), (Instant::now(), result));
        let file = |url: &str, state: &State| match state {
            State::Ready(.., Some(file)) => 256 + url.len() + file.len(),
            _ => 0,
        };
        let mut files = self
            .0
            .iter()
            .map(|(url, (_, state))| file(url, state))
            .sum::<usize>();
        while files > FILES {
            let held = self.0.iter_mut().filter_map(|(url, (at, state))| {
                let cost = file(url, state);
                match state {
                    State::Ready(shown, _, file @ Some(_)) => {
                        Some(((shown.picture.pixels.is_empty(), *at), cost, file))
                    }
                    _ => None,
                }
            });
            let Some((_, cost, file)) = held.min_by_key(|(age, ..)| *age) else {
                break;
            };
            *file = None;
            files -= cost;
        }
        let cost = |url: &str, state: &State| match state {
            State::Ready(shown, _, file) => {
                let pixels = shown.picture.pixels.len() * 4;
                #[cfg(all(windows, feature = "uniform"))]
                let pixels = pixels + shown.file.as_ref().map_or(0, crate::uniform::File::len);
                pixels + file.as_ref().map_or(256 + url.len(), |_| 0)
            }
            _ => 256 + url.len(),
        };
        let mut total = self
            .0
            .iter()
            .map(|(url, (_, state))| cost(url, state))
            .sum::<usize>();
        while total > KEPT {
            let others = self.0.iter().filter(|(url, (_, state))| match state {
                State::Loading(_) => false,
                State::Ready(shown, _, Some(_)) if shown.picture.pixels.is_empty() => false,
                _ => **url != key,
            });
            let Some(url) = others
                .min_by_key(|(_, (at, _))| *at)
                .map(|(url, _)| url.clone())
            else {
                break;
            };
            let (at, mut state) = self.0.remove(&url).unwrap();
            total -= cost(&url, &state);
            // It can be made again from its file.
            if let State::Ready(shown, new, Some(_)) = &mut state {
                shown.picture = crate::picture::NONE;
                *new = false;
                self.0.insert(url, (at, state));
            }
        }
    }
}

/// What became of each request.
#[derive(Clone, Default)]
pub(crate) struct Web(Arc<Mutex<Kept>>);

impl Web {
    /// How many decoded pictures it keeps.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        let held = self.0.lock().unwrap();
        let ready = |(_, state): &&(Instant, State)| matches!(state, State::Ready(..));
        held.0.values().filter(ready).count()
    }

    /// A picture's natural size, or its failure. `None` while it loads.
    #[cfg(feature = "artwork")]
    pub(crate) fn outcome(&self, url: &str) -> Option<Result<(f32, f32), Arc<str>>> {
        match &self.0.lock().unwrap().0.get(url)?.1 {
            State::Loading(shown) => Some(Ok(shown.as_ref()?.natural)),
            State::Ready(shown, ..) => Some(Ok(shown.natural)),
            State::Failed(error) => Some(Err(error.clone())),
        }
    }
}

pub(crate) fn open(
    codec: Codec,
    #[cfg(feature = "provider-images")] artwork: Option<Arc<crate::Artwork>>,
    detail: Detail,
    sources: Option<Arc<SourcePictures>>,
    wake: Weak<impl Fn() + Send + Sync + 'static>,
) -> Result<(Pictures, Web), String> {
    let reads = Reads::open()?;
    let web = Web::default();
    let kept = web.0.clone();
    if let Some(sources) = &sources {
        #[cfg(not(all(windows, feature = "uniform")))]
        {
            let kept = kept.clone();
            sources.preview_with(
                crate::picture::EDGE.into(),
                Arc::new(move |source, raster| {
                    let natural = (raster.width as f32, raster.height as f32);
                    if let Ok(picture) = crate::picture::fit(raster, crate::picture::EDGE) {
                        let shown = Shown {
                            picture,
                            natural,
                            limit: None,
                        };
                        kept.lock()
                            .unwrap()
                            .finish(source.into(), State::Ready(shown, true, None));
                    }
                }),
            );
        }
        let (kept, detail) = (kept.clone(), detail.clone());
        sources.forget_with(Box::new(move |source| {
            kept.lock().unwrap().0.remove(source);
            detail.forget(source);
        }));
        let codec = codec.clone();
        #[cfg(feature = "provider-images")]
        let art = artwork.clone().filter(|art| art.decoders.is_some());
        #[cfg(feature = "provider-images")]
        if let Some(art) = art.clone() {
            // The codec below has asked for a HEIC or AVIF already.
            sources.ask_modules(Some(Arc::new(move |bytes, _| {
                (!exact_linux_api::heif(bytes))
                    .then(|| crate::own_pictures::answered(&art, bytes))?
            })));
        }
        sources.decode_with(Box::new(move |bytes| {
            #[cfg(feature = "provider-images")]
            if let Some(answer) = art
                .as_ref()
                .and_then(|art| crate::own_pictures::answered(art, bytes))
            {
                return answer.map(|(_, size)| size);
            }
            let decode = codec.0.lock().unwrap();
            decode(bytes, 1).map(|(_, width, height)| (width, height))
        }));
    }
    let decoding = Arc::new(());
    let ask = Box::new(move |url: &str| {
        let mut held = kept.lock().unwrap();
        match held.0.get_mut(url) {
            Some((_, State::Loading(_))) => return None,
            Some((at, State::Failed(_))) if at.elapsed() < RETRY => return None,
            // Without the pixels that the page once took, start below. The page is back.
            Some((at, State::Ready(shown, new, _)))
                if *new || !(shown.picture.pixels.is_empty() || detail.wants(url)) =>
            {
                (*at, *new) = (Instant::now(), false);
                detail.gives(url, shown);
                return Some(shown.picture.clone());
            }
            _ => (),
        }
        let answered = url.starts_with(SOURCE_PICTURE);
        let source_file = sources.as_ref().filter(|_| answered);
        let source_file = source_file.and_then(|sources| sources.get(url));
        let here = answered || matches!(held.0.get(url), Some((_, State::Ready(.., Some(_)))));
        // Above the limit nothing changes, so the next finished picture asks again.
        if answered && source_file.is_none() || here && Arc::strong_count(&decoding) > decodes() {
            return None;
        }
        if !answered && !exact_linux_api::read_url(url) {
            held.0.insert(
                url.to_owned(),
                (Instant::now(), State::Failed(UNREAD.into())),
            );
            return None;
        }
        let again = matches!(held.0.get(url), Some((_, State::Failed(_))));
        let (kept, wake, key) = (kept.clone(), wake.clone(), url.to_owned());
        let (codec, detail) = (codec.clone(), detail.clone());
        let holder = sources.clone().filter(|_| answered);
        let turn = here.then(|| decoding.clone());
        let kind = if answered {
            File::Answered
        } else {
            File::Named
        };
        #[cfg(feature = "provider-images")]
        let art = artwork.clone();
        let done = move |bytes: Option<Arc<Vec<u8>>>| {
            let decoded = bytes.map(|file| {
                let decode = || {
                    #[cfg(feature = "provider-images")]
                    if let Some(answer) = art.as_ref().and_then(|art| {
                        crate::own_pictures::module(art, &key, &file, detail.target(&key))
                    }) {
                        return answer;
                    }
                    shown(file.clone(), kind, &codec, &detail.cover(&key, false))
                };
                let shown = decode()?;
                // The resource already holds the file that a source answered.
                let file = (shown.limit.is_some() && !answered).then_some(file);
                Ok::<_, String>(State::Ready(shown, true, file))
            });
            let state = match decoded {
                None => State::Failed(UNREAD.into()),
                Some(Ok(ready)) => ready,
                Some(Err(error)) => {
                    if !again {
                        // What follows the address can be a secret.
                        let address = key.split(['?', '#']).next().unwrap_or_default();
                        eprintln!("Windows cannot show {address}: {error}");
                    }
                    State::Failed(error.into())
                }
            };
            {
                let mut kept = kept.lock().unwrap();
                let before = kept.0.remove(&key);
                // The resource can have let go of it meanwhile.
                if holder.is_none_or(|sources| sources.get(&key).is_some()) {
                    if matches!(state, State::Failed(_)) {
                        // The page can hold a picture that is forgotten here.
                        detail.holds(&key, None);
                    }
                    let state = match (before, state) {
                        // The page keeps the picture that it has.
                        (Some((_, State::Loading(Some(mut shown)))), State::Failed(_))
                            if !shown.picture.pixels.is_empty() =>
                        {
                            shown.limit = None;
                            State::Ready(shown, false, None)
                        }
                        (_, state) => state,
                    };
                    kept.finish(key, state);
                }
            }
            // The page then asks for the next picture, which takes this turn.
            drop(turn);
            if let Some(wake) = wake.upgrade() {
                wake();
            }
        };
        held.start(url, |file| match source_file.or(file) {
            Some(file) => std::thread::Builder::new()
                .name("exact-picture".into())
                .spawn(move || done(Some(file)))
                .is_ok(),
            None => reads.picture(
                url.to_owned(),
                Box::new(move |bytes| {
                    done(bytes.map(|mut file| {
                        file.shrink_to_fit();
                        Arc::new(file)
                    }))
                }),
            ),
        });
        None
    });
    Ok((ask, web))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of this many MiB, with its file if that has any.
    fn ready(pixels: usize, file: usize) -> State {
        let height = 256 * pixels as u32;
        let shown = Shown {
            picture: display::Picture {
                width: 1024,
                height,
                pixels: vec![0; 1024 * height as usize],
            },
            natural: (4096., 4. * height as f32),
            limit: (file != 0).then_some(crate::detail::Limit::Pixels((4096, 4 * height))),
            #[cfg(all(windows, feature = "uniform"))]
            file: None,
        };
        State::Ready(shown, true, (file != 0).then(|| vec![0; file << 20].into()))
    }

    #[test]
    fn the_oldest_pictures_and_the_oldest_files_make_room() {
        let mut cache = Kept::default();
        let has = |cache: &Kept, name: &str| match &cache.0.get(name)?.1 {
            State::Ready(shown, _, file) => {
                Some((!shown.picture.pixels.is_empty(), file.is_some()))
            }
            _ => None,
        };
        cache.finish("plain".into(), ready(10, 0));
        cache.finish("photo".into(), ready(10, 30));
        cache.finish("waits".into(), ready(0, 28));
        assert_eq!(has(&cache, "plain"), Some((true, false)));
        // The one without a file goes, and the one with a file can be made again.
        cache.finish("next".into(), ready(15, 1));
        assert_eq!(has(&cache, "plain"), None);
        assert_eq!(has(&cache, "photo"), Some((true, true)));
        cache.finish("last".into(), ready(15, 1));
        assert_eq!(has(&cache, "photo"), Some((false, true)));
        // A file whose picture is there goes before one that a picture waits with.
        cache.finish("files".into(), ready(0, 4));
        assert_eq!(has(&cache, "next"), Some((true, false)));
        assert_eq!(has(&cache, "waits"), Some((false, true)));
        // The newest stays, however large it is.
        cache.finish("whole".into(), ready(40, 0));
        assert_eq!(has(&cache, "whole"), Some((true, false)));
        assert_eq!(has(&cache, "last"), Some((false, true)));
    }

    #[test]
    fn a_worker_that_cannot_start_leaves_the_file_for_another_try() {
        let mut cache = Kept::default();
        cache.finish("photo".into(), ready(3, 1));
        for started in [false, true] {
            cache.start("photo", |file| {
                assert_eq!(file.unwrap().len(), 1 << 20);
                started
            });
        }
        assert!(matches!(cache.0["photo"].1, State::Loading(Some(_))));
    }
}
