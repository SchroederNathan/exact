//! The fonts of one `font-family` list, for text that the page or a field lays out.
use crate::share::share;
use std::{ops::Range, sync::Arc};
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{Result, HSTRING, PCWSTR};

/// A font, and what a layout asks for to get it.
pub struct Font {
    pub collection: IDWriteFontCollection,
    pub family: HSTRING,
    pub weight: DWRITE_FONT_WEIGHT,
    pub slant: DWRITE_FONT_STYLE,
    pub font: IDWriteFont,
}

impl Font {
    fn has(&self, c: char) -> bool {
        unsafe { self.font.HasCharacter(c.into()).is_ok_and(|b| b.as_bool()) }
    }

    /// What `CreateTextFormat` takes to draw with this font.
    pub fn asked(
        &self,
    ) -> (
        PCWSTR,
        Option<&IDWriteFontCollection>,
        DWRITE_FONT_WEIGHT,
        DWRITE_FONT_STYLE,
    ) {
        let family = PCWSTR(self.family.as_ptr());
        (family, Some(&self.collection), self.weight, self.slant)
    }

    unsafe fn set(&self, layout: &IDWriteTextLayout, range: DWRITE_TEXT_RANGE) -> Result<()> {
        layout.SetFontCollection(&self.collection, range)?;
        layout.SetFontFamilyName(&self.family, range)?;
        layout.SetFontWeight(self.weight, range)?;
        layout.SetFontStyle(self.slant, range)
    }
}

struct List {
    fonts: Box<[Font]>,
    /// The first font covers these ASCII characters. Controls need no glyph.
    ascii: u128,
}

#[derive(Clone)]
pub struct FontList(Arc<List>);

/// Two lists are the same when one lookup made them.
impl PartialEq for FontList {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl FontList {
    /// None for a list without a font.
    pub fn new(fonts: Vec<Font>) -> Option<Self> {
        let first = fonts.first()?;
        let ascii = (b' '..=b'~').filter(|&c| first.has(c.into()));
        let ascii = ascii.fold(u128::from(u32::MAX) | (1 << 127), |all, c| all | 1 << c);
        let fonts = fonts.into();
        Some(Self(Arc::new(List { fonts, ascii })))
    }

    /// The font of the paragraph itself, which gives the line its height.
    pub fn lead(&self) -> &Font {
        &self.0.fonts[0]
    }

    /// The parts of a text in bytes, each with the font that has it. A part that no font has comes
    /// without one, unless nothing in it needs a glyph.
    pub fn parts(&self, text: &str) -> Vec<(Range<usize>, Option<&IDWriteFont>)> {
        let fonts = &self.0.fonts;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let has = |at: usize, c: char| at != 0 && fonts[at - 1].has(c);
        let mut named = share(&wide, fonts.len() + 1, has).into_iter().peekable();
        let mut parts: Vec<(Range<usize>, Option<&IDWriteFont>)> = Vec::new();
        let mut unit = 0;
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            named.next_if(|(part, _)| part.end <= unit);
            let font = named.peek().filter(|(part, _)| part.start <= unit);
            let font = font.map(|(_, at)| &fonts[at - 1].font);
            unit += c.len_utf16();
            match parts.last_mut() {
                Some((part, last)) if *last == font || font.is_none() && c.is_control() => {
                    part.end = end;
                }
                _ if font.is_none() && c.is_control() => {
                    parts.push((at..end, Some(&self.lead().font)));
                }
                _ => parts.push((at..end, font)),
            }
        }
        parts
    }

    /// Set the first font on `range`.
    ///
    /// # Safety
    /// `layout` is a DirectWrite layout that covers `range`.
    pub unsafe fn set(&self, layout: &IDWriteTextLayout, range: DWRITE_TEXT_RANGE) -> Result<()> {
        self.lead().set(layout, range)
    }

    /// Set the later fonts on what the first one lacks. `text` starts at `start` in the layout.
    ///
    /// # Safety
    /// `layout` is a DirectWrite layout of a text that holds `text` there.
    pub unsafe fn share(&self, layout: &IDWriteTextLayout, text: &[u16], start: u32) -> Result<()> {
        let List { fonts, ascii } = &*self.0;
        let plain = |&c: &u16| c < 128 && ascii >> c & 1 == 1;
        if fonts.len() == 1 || text.iter().all(plain) {
            return Ok(());
        }
        let has = |at: usize, c: char| match at {
            0 if c.is_ascii() => ascii >> c as u32 & 1 == 1,
            _ => fonts[at].has(c),
        };
        for (part, at) in share(text, fonts.len(), has) {
            let range = DWRITE_TEXT_RANGE {
                startPosition: start + part.start as u32,
                length: part.len() as u32,
            };
            fonts[at].set(layout, range)?;
        }
        Ok(())
    }
}
