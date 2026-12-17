//! Use the combined Windows ICU library. A break iterator borrows one hard
//! line and is closed before its UTF-16 buffer can move or be dropped.
use super::{position, Document, Store};
use std::{ffi::c_void, ops::Range, rc::Rc};
use windows::Win32::{Foundation::E_FAIL, UI::TextServices::TS_E_SYNCHRONOUS};
use windows_core::{link, Result};

mod japanese;

const UBRK_WORD: i32 = 1;
const RADIUS: usize = 2048;
link!("icu.dll" "C" fn ubrk_open(kind: i32, locale: *const u8, text: *const u16, len: i32, status: *mut i32) -> *mut c_void);
link!("icu.dll" "C" fn ubrk_preceding(iter: *mut c_void, offset: i32) -> i32);
link!("icu.dll" "C" fn ubrk_next(iter: *mut c_void) -> i32);
link!("icu.dll" "C" fn ubrk_close(iter: *mut c_void));

struct Iter(*mut c_void);

impl Drop for Iter {
    fn drop(&mut self) {
        unsafe { ubrk_close(self.0) }
    }
}

impl Document {
    fn word_line(&self, caret: usize) -> Result<(usize, Vec<u16>)> {
        let ch = self.chars(&(caret..caret)).map_err(position)?.start;
        let line = self.text.char_to_line(ch);
        let first = self.text.line_to_char(line);
        let base = self.text.char_to_utf16_cu(first);
        let line = super::viewport::content(self.text.line(line));
        let mut text = Vec::with_capacity(line.len_utf16_cu());
        // Rich Edit separates identifiers and decimals even where ICU
        // joins letters or digits on either side.
        for chunk in line.chunks() {
            text.extend(chunk.encode_utf16().map(|unit| match u8::try_from(unit) {
                Ok(b'.' | b',' | b'_') => u16::from(b'!'),
                _ => unit,
            }));
        }
        Ok((base, text))
    }

    fn icu(&self, base: usize, text: &[u16], caret: usize, local: bool) -> Result<Vec<usize>> {
        if text.is_empty() {
            return Ok(vec![base]);
        }
        let mut status = 0;
        let raw = unsafe {
            ubrk_open(
                UBRK_WORD,
                c"".as_ptr().cast(),
                text.as_ptr(),
                text.len() as i32,
                &mut status,
            )
        };
        if raw.is_null() {
            return Err(E_FAIL.into());
        }
        let iter = Iter(raw);
        if status > 0 {
            return Err(E_FAIL.into());
        }
        // Keep the entire line available to ICU. Start one boundary early
        // so grouping punctuation never depends on a guessed predecessor.
        let from = (caret - base).saturating_sub(RADIUS);
        let mut i = if local && from > 0 {
            usize::try_from(unsafe { ubrk_preceding(iter.0, from as i32) }).map_err(|_| E_FAIL)?
        } else {
            0
        };
        let first = self.text.utf16_cu_to_char(base);
        let ch = self.text.utf16_cu_to_char(base + i);
        let mut clusters = self.local_breaks(ch, first).peekable();
        let mut stops = Vec::new();
        let mut known = false;
        let mut previous = None;
        while i < text.len() {
            let at = base + i;
            while clusters.peek().is_some_and(|&p| p < at) {
                clusters.next();
            }
            if clusters.peek() == Some(&at) {
                let c = char::decode_utf16(text[i..].iter().copied())
                    .next()
                    .unwrap()
                    .map_err(|_| E_FAIL)?;
                let run = if c.is_alphanumeric() {
                    None
                } else {
                    Some(c.is_ascii_punctuation())
                };
                if i == 0 || (!c.is_whitespace() && (run.is_none() || (known && previous != run))) {
                    stops.push(at);
                    if local && at >= caret + RADIUS {
                        return Ok(stops);
                    }
                }
                known = true;
                previous = if c.is_whitespace() { None } else { run };
            }
            let end = unsafe { ubrk_next(iter.0) };
            if end <= i as i32 || end > text.len() as i32 {
                return Err(E_FAIL.into());
            }
            i = end as usize;
        }
        stops.push(base + text.len());
        Ok(stops)
    }
}

pub(super) struct Words {
    revision: u64,
    valid: Range<usize>,
    stops: Rc<[usize]>,
}

impl Store {
    fn stops(&self, point: usize, count: usize) -> Result<Rc<[usize]>> {
        let doc = self.document.borrow();
        let revision = doc.revision();
        if let Some(words) = self.words.borrow().as_ref() {
            if words.revision == revision && words.valid.contains(&point) {
                return Ok(words.stops.clone());
            }
        }
        self.words.take();
        let (base, text) = doc.word_line(point)?;
        let kana = text.iter().any(japanese::kana);
        let local = !kana && count <= 256 && text.len() > 2 * RADIUS;
        let mut stops = doc.icu(base, &text, point, local)?;
        // A long word or punctuation run can cover the whole lookbehind.
        if local && stops[0] != base && stops[0] >= point {
            stops = doc.icu(base, &text, point, false)?;
        }
        if kana {
            let before = (revision, doc.selection(), self.style.get());
            drop(doc);
            let result = japanese::segmenter("ja-JP")
                .and_then(|segmenter| japanese::spans(&segmenter, &text));
            let doc = self.document.borrow();
            if before != (doc.revision(), doc.selection(), self.style.get()) || self.lock.get() != 0
            {
                return Err(TS_E_SYNCHRONOUS.into());
            }
            let Ok(spans) = result else {
                return Ok(stops.into());
            };
            let mut spans = spans.into_iter().peekable();
            stops.retain(|&at| {
                let i = at - base;
                while spans.peek().is_some_and(|span| span.end <= i) {
                    spans.next();
                }
                spans.peek().is_none_or(|span| span.start >= i)
            });
        }
        let stops: Rc<[usize]> = stops.into();
        if stops.len() <= 65_536 {
            // At an interior limit the next key may need the other side.
            let mut start = stops[0];
            let mut end = stops[stops.len() - 1];
            start += usize::from(start != base);
            end += usize::from(end == base + text.len());
            self.words.replace(Some(Words {
                revision,
                valid: start..end,
                stops: stops.clone(),
            }));
        }
        Ok(stops)
    }

    pub(super) fn word(&self, point: usize, forward: bool) -> Result<usize> {
        self.word_steps(point, forward, 1)
    }

    pub(super) fn word_steps(
        &self,
        mut point: usize,
        forward: bool,
        mut remaining: usize,
    ) -> Result<usize> {
        while remaining > 0 {
            let stops = self.stops(point, remaining)?;
            let (start, available) = if forward {
                let first = stops.partition_point(|&x| x <= point);
                (first, stops.len() - first)
            } else {
                let end = stops.partition_point(|&x| x < point);
                (end, end)
            };
            if available == 0 {
                let next = self
                    .document
                    .borrow()
                    .adjacent(point, forward)
                    .map_err(position)?;
                if next == point {
                    break;
                }
                point = next;
                remaining -= 1;
            } else {
                let steps = remaining.min(available);
                point = stops[if forward {
                    start + steps - 1
                } else {
                    start - steps
                }];
                remaining -= steps;
            }
        }
        Ok(point)
    }

    pub(super) fn word_at(&self, point: usize) -> Result<Range<usize>> {
        let stops = self.stops(point, 1)?;
        let end = stops
            .partition_point(|&at| at <= point)
            .min(stops.len() - 1);
        Ok(stops[end.saturating_sub(1)]..stops[end])
    }

    pub fn delete_word(&self, forward: bool) -> Result<()> {
        self.delete_words(forward, 1)
    }

    pub fn delete_words(&self, forward: bool, count: u16) -> Result<()> {
        self.finish_appends()?;
        if self.lock.get() != 0 {
            return Err(TS_E_SYNCHRONOUS.into());
        }
        let (mut at, steps) = self.document.borrow().deletion_start(forward, count);
        if forward {
            at.end = self.word_steps(at.end, true, steps)?;
        } else {
            at.start = self.word_steps(at.start, false, steps)?;
        }
        self.host_edit(at, "", super::Kind::Atomic)
    }
}
