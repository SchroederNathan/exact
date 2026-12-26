//! The modes a session shows its design in. A box inherits its mode as it inherits its
//! direction, from the window's at the root, so a text colour names its token until the box
//! that paints it is styled.
use super::{ComputedStyle, CoreFault, MalformedStyle, StylePropId, StyleValue, INHERITS_MODE};
use alloc::{boxed::Box, vec::Vec};

/// One mode packs a value of each axis into its own bits of a byte. The defaults are zero.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// The mode of a box with no parent.
    pub window: u8,
    /// How many bits the axes take.
    pub bits: u32,
    /// Each colour token's value in each mode.
    pub inks: Box<[StyleValue]>,
}

impl Modes {
    /// `inks` holds `1 << bits` values for each token.
    pub fn new(window: u8, bits: u32, inks: Vec<StyleValue>) -> Self {
        Self {
            window,
            bits,
            inks: inks.into(),
        }
    }

    /// The value of a text colour that names its token, in `mode`.
    pub fn ink(&self, token: u16, mode: u8) -> Option<StyleValue> {
        let row = usize::from(token.checked_sub(1)?) << self.bits;
        self.inks.get(row + usize::from(mode)).copied()
    }

    /// What a box declares to show its subtree in `mode` on the axes of `mask`.
    pub fn pin(mask: u8, mode: u8) -> StyleValue {
        StyleValue::Keyword(u16::from_le_bytes([mode & mask, mask]))
    }

    /// Give a box computed under `parent` its mode, and its text the colour of that mode.
    pub(crate) fn resolve(
        &self,
        style: &mut ComputedStyle,
        parent: Option<&ComputedStyle>,
    ) -> Result<(), CoreFault> {
        style.mode = parent.map_or(self.window, |p| p.mode);
        if let Some(StyleValue::Keyword(pin)) = style.extension(StylePropId::MODE) {
            let [mode, mask] = pin.to_le_bytes();
            style.mode = style.mode & !mask | mode;
        }
        let token = style.ink;
        if token != 0 {
            let value = self.ink(token, style.mode).ok_or(MalformedStyle)?;
            let (inherits, own) = (style.inherits, style.text.presence & 2);
            style.apply(StylePropId::COLOR, value, 0.)?;
            style.ink = token;
            style.inherits = inherits;
            style.text.presence = (style.text.presence & !2) | own;
        }
        Ok(())
    }
}

impl ComputedStyle {
    pub(super) fn mode_changes(&self, other: &Self) -> u16 {
        u16::from(self.mode != other.mode) * INHERITS_MODE
            | u16::from(self.ink != other.ink) * super::INHERITS_COLOR
    }
}
