//! A native video occupies the same box as a picture. Record it even before
//! the first picture arrives, when the decoder only knows its source.
use super::{Clip, Radii, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoBox {
    pub node: u32,
    pub rect: Rect,
    pub clip: Clip,
    pub radii: Radii,
    pub alpha: u32,
    pub fit: u32,
    pub covered: bool,
}

impl VideoBox {
    pub(super) fn cover(&mut self, drawn: Rect) {
        self.covered |= !self.clip.rect.intersect(drawn).is_empty();
    }

    /// The window draws a focus ring just inside `rect`. Leave it free where the box holds
    /// the video.
    pub(super) fn focus(&mut self, rect: Rect) {
        let port = self.clip.rect;
        if port.intersect(rect) == port {
            self.clip.rect = port.intersect(rect.inset([3; 4]));
        } else {
            self.cover(rect);
        }
    }

    pub fn destination(self, (w, h): (u32, u32)) -> Rect {
        super::destination(self.rect, self.fit, w.into(), h.into())
    }
}

/// Two players can show different frames of the same URL. A recycled row or
/// a change of source must start with its own poster.
#[cfg(feature = "video-feed")]
pub fn video_key(track: &crate::AudioTrack) -> String {
    format!(
        "\0video/{}/{}/{}",
        track.node, track.generation, track.source
    )
}

#[cfg(feature = "video-feed")]
pub(crate) fn video_keys(companion: &super::TerminalCompanion) -> Vec<String> {
    companion
        .audio
        .values()
        .filter(|t| {
            companion
                .node(t.node)
                .is_some_and(|m| m.semantic_tag.as_deref() != Some("audio"))
        })
        .map(video_key)
        .collect()
}

#[cfg(feature = "video-feed")]
impl super::Painted {
    const PLAYERS: usize = 4;

    /// A scroller can hide a row whose layout box still lies inside the window.
    /// Use the painter's clip and keep only the anchors that can have a decoder.
    pub(super) fn anchor_video(
        &mut self,
        page: &super::TerminalCompanion,
        node: u32,
        rect: Rect,
        shown: Rect,
    ) {
        if !shown.is_empty()
            && !self.anchors.iter().any(|a| a.0 == node)
            && self.video_anchors(page).count() < Self::PLAYERS
        {
            self.anchors.push((node, rect, shown));
        }
    }

    fn video_anchors<'a>(
        &'a self,
        page: &'a super::TerminalCompanion,
    ) -> impl Iterator<Item = u32> + 'a {
        self.anchors
            .iter()
            .filter_map(|&(id, _, shown)| (!shown.is_empty() && plays(page, id)).then_some(id))
    }

    /// Several videos share the players by what the frame shows. A video alone on the page
    /// keeps its player, so that it plays on while it is out of view or transparent.
    pub fn active_videos(&self, page: &super::TerminalCompanion) -> Vec<u32> {
        if page.audio.len() > 1 {
            return self.video_anchors(page).take(Self::PLAYERS).collect();
        }
        let alone = page.audio.keys().copied();
        alone.filter(|&id| plays(page, id)).collect()
    }
}

/// An empty address names no movie yet.
#[cfg(feature = "video-feed")]
fn plays(page: &super::TerminalCompanion, node: u32) -> bool {
    page.audio
        .get(&node)
        .is_some_and(|track| !track.source.is_empty())
}
