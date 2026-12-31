//! Keep the pictures on the page and ask the player for each new frame.
use super::*;

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// Use `pictures` as the app's pictures: each image the scene holds shows the picture
    /// given for its source. An app that draws (a graph, a camera's frame) wakes the loop
    /// when it has a new picture, and the session asks for it as it settles.
    pub fn pictures_with(&mut self, pictures: Pictures) {
        self.sampling = crate::frame::Sampling::Nearest;
        self.pictures = Some(pictures);
        self.refresh();
    }

    /// Keep the still decoder and its sampling mode when a window also plays video.
    #[cfg(feature = "desktop-video")]
    pub fn video_pictures_with(
        &mut self,
        is_video: impl Fn(&str) -> bool + 'static,
        mut frames: Pictures,
    ) {
        if let Some(mut stills) = self.pictures.take() {
            self.pictures = Some(Box::new(move |key| {
                if is_video(key) {
                    frames(key)
                } else {
                    stills(key)
                }
            }));
            self.refresh();
        } else {
            self.pictures_with(frames);
        }
    }

    /// The video moved to a native surface, or the decoder was replaced.
    #[cfg(feature = "desktop-video")]
    pub fn forget_picture(&mut self, source: &str) {
        self.stale |= self.given.remove(source).is_some();
    }

    /// Ask the app for the picture of each image source the scene holds, and forget the
    /// pictures of sources it no longer holds.
    pub(super) fn refresh(&mut self) {
        #[cfg(feature = "artwork")]
        self.expect_pictures();
        let Some(pictures) = self.pictures.as_mut() else {
            return;
        };
        let nodes = self.companion.nodes.iter();
        let mut held: Vec<&str> = nodes
            .filter_map(|(id, meta)| crate::paint::still(&self.companion, id, meta))
            .collect();
        #[cfg(feature = "video-feed")]
        let frames = crate::paint::video_keys(&self.companion);
        #[cfg(feature = "video-feed")]
        held.extend(frames.iter().map(String::as_str));
        #[cfg(feature = "app-surfaces")]
        let canvas = |source: &str| source.starts_with("\0canvas/");
        #[cfg(not(feature = "app-surfaces"))]
        let canvas = |_: &str| false;
        held.sort_unstable();
        held.dedup();
        let before = self.given.len();
        self.given
            .retain(|source, _| canvas(source) || held.binary_search(&source.as_str()).is_ok());
        self.stale |= self.given.len() != before;
        #[cfg(feature = "artwork")]
        let artwork = self.artwork.as_deref();
        #[cfg(feature = "artwork")]
        if let Some(all) = artwork {
            let left = self.given.len() != before;
            all.artist.borrow_mut().keeps(&held, left);
        }
        #[cfg(feature = "web-reads")]
        held.retain(|&source| {
            #[cfg(feature = "artwork")]
            if artwork.is_some_and(|all| {
                all.near.contains_key(source) || all.artist.borrow().wants(source)
            }) {
                return true;
            }
            #[cfg(feature = "video-feed")]
            if source.starts_with("\0video/") {
                return true;
            }
            #[cfg(all(feature = "desktop-video", not(feature = "video-feed")))]
            if self
                .companion
                .audio
                .values()
                .any(|track| track.source == source)
            {
                return true;
            }
            !self.stills || !self.given.contains_key(source)
        });
        // Those in the view first.
        #[cfg(feature = "artwork")]
        if let Some(all) = artwork.filter(|all| !all.near.is_empty()) {
            held.sort_by_key(|&source| all.near.get(source) != Some(&true));
        }
        for source in held {
            if let Some(picture) = pictures(source) {
                // One without pixels is far from the view.
                self.stale |= !picture.pixels.is_empty();
                self.given.insert(source.to_string(), picture);
            }
        }
    }
}
