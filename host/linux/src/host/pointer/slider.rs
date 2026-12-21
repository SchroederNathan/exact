//! Keep a pointer preview local to the displayed range. Only release edits the form.
use super::*;
use crate::{frame::Rect, keys::Held, paint::slider_track};
use exact_core_engine::forms::{ControlEdit, FormState};
use exact_scene::Kind;

#[derive(Clone, Copy)]
pub(in crate::host) struct Slider {
    node: u32,
    revision: u64,
    bounds: Rect,
    fraction: f32,
}

impl Slider {
    fn at(self, x: f32) -> f32 {
        let track = slider_track(self.bounds);
        ((x - track.x as f32) / track.w.max(1) as f32).clamp(0., 1.)
    }
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
where
    CoreEngine<D, E, R, S>: DataPath,
{
    fn range_bounds(&self, node: u32) -> Option<Rect> {
        let item = self.snapshot.item(node)?;
        if Kind::of(item.node.kind) != Some(Kind::Range) || !self.enabled(node) || self.inert(node)
        {
            return None;
        }
        self.presented()?
            .controls
            .iter()
            .find(|c| c.node == node)
            .map(|c| c.rect)
    }

    pub(super) fn begin_slider(&mut self, x: f32) {
        let Some(node) = self.pressed else { return };
        let Some(bounds) = self.range_bounds(node) else {
            return;
        };
        self.slider = Some(Slider {
            node,
            revision: self.snapshot.header.revision,
            bounds,
            fraction: 0.,
        });
        self.drag_slider(x);
    }

    pub(in crate::host) fn slider_position(&self) -> Option<(u32, f32)> {
        let drag = self.slider?;
        (Some(drag.node) == self.pressed
            && self.snapshot.header.revision == drag.revision
            && self.range_bounds(drag.node) == Some(drag.bounds))
        .then_some((drag.node, drag.fraction))
    }

    /// Preview the pointer in layout coordinates, including outside the captured track.
    pub fn drag_slider(&mut self, x: f32) {
        if let Some(drag) = &mut self.slider {
            drag.fraction = drag.at(x);
            self.stale = true;
        }
    }

    pub(super) fn release_slider(&mut self, x: f32) -> Result<(), String> {
        self.drag_slider(x);
        let position = self.slider_position();
        self.pointer_leave();
        if let Some((node, fraction)) = position {
            if let Some(FormState::Range { min, max, .. }) = self.engine.form_state(node) {
                self.adjust(node, min + f64::from(fraction) * (max - min))?;
            }
        }
        Ok(())
    }

    /// A focused range owns unmodified adjustments before window shortcuts.
    pub(in crate::host) fn slider_key(
        &mut self,
        key: &str,
        held: Held,
        repeat: bool,
    ) -> Result<bool, String> {
        if held != Held::default() {
            return Ok(false);
        }
        if key == "Escape" && self.slider.is_some() {
            self.pointer_leave();
            return Ok(true);
        }
        let Some(node) = self
            .live_focus()
            .filter(|&n| self.range_bounds(n).is_some())
        else {
            return Ok(false);
        };
        let Some(FormState::Range {
            value,
            min,
            max,
            step,
        }) = self.engine.form_state(node)
        else {
            return Ok(false);
        };
        let small = step.unwrap_or((max - min) / 100.);
        let large = small.max((max - min) / 10.);
        let target = match key {
            "ArrowLeft" | "ArrowDown" => value - small,
            "ArrowRight" | "ArrowUp" => value + small,
            "Home" => min,
            "End" => max,
            "PageDown" => value - large,
            "PageUp" => value + large,
            _ => return Ok(false),
        };
        if !repeat && self.slider.is_none() {
            self.ring = true;
            self.stale = true;
            self.adjust(node, target)?;
        }
        Ok(true)
    }

    fn adjust(&mut self, node: u32, value: f64) -> Result<(), String> {
        self.engine.edit_control(
            node,
            ControlEdit::Adjust {
                value,
                commit: true,
            },
        )?;
        self.settle()
    }
}
