use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

/// CSS Align 3 §5.1.1. The flow and its exclusions settle before a
/// translation of the whole alignment subject. A block container's content
/// alignment is safe whatever its overflow: content that overflows stays at
/// the start edge, in a scroll container as in a visible box (the WPT
/// reference `css-align/blocks/align-content-block-overflow-000`), and the
/// distributed values fall back to `safe center` (CSS Align 3 §4.3).
#[derive(Clone, Default)]
pub(super) struct Alignment {
    divisor: Option<i32>,
    shift: U,
    child: usize,
    positioned: usize,
    line: usize,
    coordinate: usize,
}

impl Alignment {
    pub(super) fn new(style: &BoxStyle) -> Self {
        let divisor = match style.align_content {
            AlignContent::End | AlignContent::FlexEnd => Some(1),
            AlignContent::Center | AlignContent::SpaceAround | AlignContent::SpaceEvenly => Some(2),
            _ => None,
        };
        Self {
            divisor,
            ..Default::default()
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.divisor.is_some()
    }

    pub(super) fn begin(&mut self, free: U) -> bool {
        self.shift = self
            .divisor
            .map_or(Z, |d| U::from_raw(free.max(Z).raw() / d));
        self.shift != Z
    }

    pub(super) fn step(&mut self, f: &mut MeasuredBlockFrame) -> bool {
        let dy = self.shift;
        if self.child < f.children.len() {
            let offset = &mut f.children[self.child];
            offset.y = offset.y + dy;
            self.child += 1;
        } else if let Some(entry) = f
            .extras
            .as_deref_mut()
            .and_then(|ex| ex.pending_oof.get_mut(self.positioned))
        {
            self.positioned += 1;
            entry.static_position.y = entry.static_position.y + dy;
            if let Some(cb) = &mut entry.containing_block {
                cb.padding_box.y = cb.padding_box.y + dy;
            }
        } else if f
            .lines
            .as_mut()
            .is_some_and(|lines| lines.shift_one(&mut self.line, &mut self.coordinate, dy))
        {
            // One line, glyph or atomic coordinate.
        } else {
            f.baselines.first = f.baselines.first.map(|y| y + dy);
            f.baselines.last = f.baselines.last.map(|y| y + dy);
            let bottom = f.overflow.y + f.overflow.height + dy;
            f.overflow.y = (f.overflow.y + dy).min(Z);
            f.overflow.height = bottom - f.overflow.y;
            if let Some(scroll) = f.scroll_content_mut() {
                scroll.shift_block(dy);
            }
            return true;
        }
        // One translated record: a child, a pending position or a line coordinate.
        #[cfg(debug_assertions)]
        {
            f.aligned_records += 1;
        }
        false
    }
}

#[cfg(all(test, debug_assertions))]
#[path = "content_alignment_tests.rs"]
mod work_seed;
