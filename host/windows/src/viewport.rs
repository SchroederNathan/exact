use super::*;

impl Viewport {
    pub(super) fn accept(&self, message: &Message) -> Option<Input> {
        if !Arc::ptr_eq(&message.window.version, &self.targets.version) {
            return None;
        }
        #[cfg(all(windows, feature = "player"))]
        if let Some(ticket) = &message.navigation {
            ticket.upgrade()?;
        }
        let current = self.targets.version.load(Ordering::Acquire);
        #[cfg(feature = "button-access")]
        if message.button.is_some() && message.version != current {
            return None;
        }
        Some(match message.input {
            #[cfg(feature = "slider")]
            Input::Drag(_) if message.version != current => Input::Cancel,
            Input::Wheel(..) if message.version >= self.wheel_since => message.input,
            Input::Down(..)
            | Input::Up(..)
            | Input::MouseUp(..)
            | Input::Context(..)
            | Input::Wheel(..)
            | Input::Stroke(..)
                if message.version == 0 || message.version != current =>
            {
                Input::Cancel
            }
            input => input,
        })
    }

    pub(super) fn publish(&mut self, changed: bool, same_port: bool) {
        if changed || self.shown != self.pixels {
            let version = self.targets.version.fetch_add(1, Ordering::Release) + 1;
            if !same_port || self.shown != self.pixels {
                self.wheel_since = version;
            }
        }
        self.shown = self.pixels;
    }
}
