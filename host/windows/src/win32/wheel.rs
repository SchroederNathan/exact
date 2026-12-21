//! Sample queued input against a single displayed frame (LLP 1197 D1).
use crate::{position, Display, Input, Message};

impl<C: crate::Sources> Display<C> {
    /// Consume at most 64 wheel turns, eight plain edits or two moves. Keep the first
    /// different message with the identity it had at receipt.
    pub fn sample(
        &mut self,
        mut event: Message,
        pending: &mut Option<Message>,
        mut poll: impl FnMut() -> Option<Message>,
    ) -> Result<Message, String> {
        #[cfg(feature = "fields")]
        if event.field.is_some() && !self.host.stale() {
            return self.sample_edits(event, pending, poll);
        }
        let input = self.view.accept(&event);
        #[cfg(feature = "paired-arrows")]
        if let Some(Input::Stroke(key, held, false)) = input {
            if (C::ROOT_ARROWS || C::ROOT_GRID.is_some()) && held == Default::default() {
                let next = || {
                    let next = poll()?;
                    let candidate = match self.view.accept(&next) {
                        Some(Input::Stroke(name, modifiers, false)) if modifiers == held => {
                            Some(name)
                        }
                        _ => None,
                    };
                    *pending = Some(next);
                    candidate
                };
                if let Some((after, consumed)) =
                    self.host.sample_navigation(key, C::ROOT_GRID, next)?
                {
                    if consumed {
                        *pending = None;
                    }
                    event.input = match after {
                        display::After::Stay => Input::Tick,
                        _ => Input::Close,
                    };
                }
            }
            return Ok(event);
        }
        let Some(Input::Wheel(x, y, dy)) = input else {
            return Ok(event);
        };
        if self.host.stale() || self.host.deadline().is_some() {
            return Ok(event);
        }
        let more = std::iter::from_fn(|| {
            let next = poll()?;
            match self.view.accept(&next) {
                Some(Input::Wheel(u, v, d))
                    if (x, y) == (u, v) && d.signum() == dy.signum() && d != 0. =>
                {
                    Some(d)
                }
                _ => {
                    *pending = Some(next);
                    None
                }
            }
        });
        let (x, y) = position(&self.host, Some(&self.view), x, y);
        self.host.wheel_series(x, y, dy, more.take(63))?;
        self.view.sampled = self.host.stale();
        event.input = Input::Tick;
        Ok(event)
    }
}
