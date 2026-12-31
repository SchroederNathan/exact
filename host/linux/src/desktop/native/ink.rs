//! Paint the ranges of a field's `decorations` in its own editor (LLP 1114.007). The editor keeps
//! the plain text, so its caret, its history and its clipboard do not change.
use super::*;
use crate::{paint, shaped::spoken};
use exact_core_engine::FieldDecoration;
use exact_schema::{decorations::Edit, Language};
use gtk4::{TextBuffer, TextIter, TextTag};
use std::collections::BTreeSet;

#[cfg(all(test, feature = "context-menus"))]
pub(in crate::desktop) mod pair_tests;

/// What the ranges over a character give it together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ink {
    colour: Option<u32>,
    background: Option<u32>,
    /// The bits of `text_decoration_line`.
    lines: u8,
    italic: Option<bool>,
    weight: Option<u16>,
}

impl Ink {
    /// Later ranges win each property apart, and their lines add up.
    fn over(mut self, span: &FieldDecoration, palette: paint::Palette) -> Self {
        let flags = span.flags;
        if flags & 1 != 0 {
            self.colour = Some(palette.pick(span.colour));
        }
        if flags & 2 != 0 {
            self.background = Some(palette.pick(span.background));
        }
        self.lines |= (flags >> 3 & 3) as u8;
        if flags >> 8 & 3 != 0 {
            self.italic = Some(flags >> 8 & 3 == 2);
        }
        if flags >> 10 != 0 {
            self.weight = Some((flags >> 10) as u16);
        }
        self
    }
}

/// A place in the text, in UTF-16 units, characters and bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    units: u32,
    chars: i32,
    bytes: u32,
}

#[derive(Debug, PartialEq)]
struct Run {
    ends: [Place; 2],
    ink: Ink,
}

/// Split overlapping ranges into runs that follow each other.
fn runs(text: &str, spans: &[FieldDecoration], palette: paint::Palette) -> Vec<Run> {
    let edges = spans.iter().enumerate();
    let mut edges: Vec<_> = edges
        .flat_map(|(i, span)| span.range.map(|at| (at, i)))
        .collect();
    edges.sort_unstable();
    let (mut runs, mut over) = (Vec::<Run>::new(), BTreeSet::new());
    let (mut at, mut rest) = (Place::default(), text.chars());
    for (edge, i) in edges {
        let start = at;
        while at.units < edge {
            let Some(c) = rest.next() else { break };
            at.units += c.len_utf16() as u32;
            at.chars += 1;
            at.bytes += c.len_utf8() as u32;
        }
        if at != start {
            let ink = (over.iter()).fold(Ink::default(), |ink, &i| ink.over(&spans[i], palette));
            match runs.last_mut() {
                Some(last) if last.ends[1] == start && last.ink == ink => last.ends[1] = at,
                _ if ink != Ink::default() => runs.push(Run {
                    ends: [start, at],
                    ink,
                }),
                _ => {}
            }
        }
        if !over.remove(&i) {
            over.insert(i);
        }
    }
    runs
}

/// What a field shows of its `decorations`. Until it has some, nothing follows its edits.
#[derive(Default)]
pub(super) struct Shown(Option<Box<Last>>);

struct Last {
    text: String,
    spans: Box<[FieldDecoration]>,
    palette: paint::Palette,
    /// An entry holds its language in the attributes that hold the ranges.
    language: Language,
}

impl Last {
    /// Until the app answers an edit, move the ranges as a DOM range moves.
    fn follow(&mut self, edit: Edit) {
        for span in &mut self.spans {
            span.range = span.range.map(|at| edit.boundary(at));
        }
    }
}

impl Shown {
    /// Whether this field has or had ranges to paint.
    pub fn any(&self, c: &Control) -> bool {
        self.0.is_some() || spans(c).is_some()
    }

    /// Whether `c` paints anything that the editor does not show yet.
    pub fn differs(&self, c: &Control) -> bool {
        let new = spans(c);
        let Some(old) = &self.0 else {
            return new.is_some();
        };
        *old.spans != *new.unwrap_or_default()
            || old.palette.dark != c.palette.dark
            || old.language != c.language
            || old.text != c.title
    }

    /// Paint an editor that shows the text of `c`.
    pub fn show(&mut self, editor: &Editor, c: &Control, field: &Rc<fields::FieldEdit>) {
        if self.0.is_none() {
            editor.watch(field);
        }
        self.0 = Some(Box::new(Last {
            text: c.title.clone(),
            spans: spans(c).unwrap_or_default().into(),
            palette: c.palette,
            language: c.language,
        }));
        self.paint(editor);
    }

    /// Take an edit of the characters from `start` to `end`, before or after GTK makes it. An
    /// `end` below 0 is the end of the text.
    fn edited(&mut self, start: i32, end: i32, new: &str) {
        let Some(last) = &mut self.0 else { return };
        let byte = |at: i32| last.text.char_indices().nth(at as usize);
        let [start, end] = [start, end].map(|at| byte(at).map_or(last.text.len(), |(i, _)| i));
        let units = |text: &str| text.encode_utf16().count() as u32;
        let at = units(&last.text[..start]);
        let edit = Edit {
            start: at,
            old_end: at + units(&last.text[start..end]),
            new_end: at + units(new),
        };
        last.text.replace_range(start..end, new);
        last.follow(edit);
    }

    fn changed(&mut self, editor: &Editor) {
        let Some(last) = &mut self.0 else { return };
        let text = match editor {
            Editor::Area(b) => b.text(&b.start_iter(), &b.end_iter(), true),
            Editor::Entry(field) => field.text(),
        };
        // GTK can shorten what it inserts, or replace the text without a signal for each edit.
        if last.text != text.as_str() {
            last.follow(Edit::between(&last.text, &text));
            last.text = text.into();
        }
    }

    fn paint(&self, editor: &Editor) {
        let Some(last) = &self.0 else { return };
        let runs = runs(&last.text, &last.spans, last.palette);
        match editor {
            Editor::Area(buffer) => tag_runs(buffer, &runs),
            Editor::Entry(field) => {
                let attrs = pango::AttrList::new();
                if let Some(language) = spoken(last.language) {
                    attrs.insert(language);
                }
                runs.iter().for_each(|run| attribute_run(&attrs, run));
                if field.attributes().as_ref() != Some(&attrs) {
                    field.set_attributes(&attrs);
                }
            }
        }
    }
}

pub(super) enum Editor<'a> {
    Area(&'a TextBuffer),
    Entry(&'a Entry),
}

impl Editor<'_> {
    /// Follow each edit where a person makes it. Two texts alone do not tell which of two equal
    /// letters is new.
    fn watch(&self, field: &Rc<fields::FieldEdit>) {
        let weak = Rc::downgrade(field);
        let edited = move |start, end, new: &str| {
            if let Some(field) = weak.upgrade() {
                field.ink.borrow_mut().edited(start, end, new);
            }
        };
        let weak = Rc::downgrade(field);
        let changed = move |editor: &Editor| {
            let Some(field) = weak.upgrade() else { return };
            let mut ink = field.ink.borrow_mut();
            ink.changed(editor);
            // A step can bring paint after its text, as a paste from this field does.
            if field.action.get().is_none() {
                ink.paint(editor);
            }
        };
        let inserted = edited.clone();
        match self {
            Editor::Area(buffer) => {
                buffer.connect_insert_text(move |_, at, new| {
                    inserted(at.offset(), at.offset(), new);
                });
                buffer.connect_delete_range(move |_, start, end| {
                    edited(start.offset(), end.offset(), "");
                });
                buffer.connect_changed(move |buffer| changed(&Editor::Area(buffer)));
                let weak = Rc::downgrade(field);
                buffer.connect_end_user_action(move |buffer| {
                    if let Some(field) = weak.upgrade() {
                        field.ink.borrow().paint(&Editor::Area(buffer));
                    }
                });
            }
            Editor::Entry(entry) => {
                let text = entry.delegate().expect("GTK entry needs its text delegate");
                text.connect_insert_text(move |_, new, at| inserted(*at, *at, new));
                text.connect_delete_text(move |_, start, end| edited(start, end, ""));
                entry.connect_changed(move |entry| changed(&Editor::Entry(entry)));
            }
        }
    }
}

fn spans(c: &Control) -> Option<&[FieldDecoration]> {
    c.meta.preferences.as_ref()?.decorations.as_deref()
}

fn attribute_run(attrs: &pango::AttrList, run: &Run) {
    let add = |mut attr: pango::Attribute| {
        attr.set_start_index(run.ends[0].bytes);
        attr.set_end_index(run.ends[1].bytes);
        attrs.insert(attr);
    };
    // An `input` has one font, so its runs have no weight and no slant.
    let channels = |colour: u32| {
        let [r, g, b, a] = colour.to_be_bytes().map(|v| u16::from(v) * 257);
        // An alpha of 0 leaves the colour opaque in Pango.
        ([r, g, b], a.max(1))
    };
    if let Some(([r, g, b], alpha)) = run.ink.colour.map(channels) {
        add(pango::AttrColor::new_foreground(r, g, b).into());
        add(pango::AttrInt::new_foreground_alpha(alpha).into());
    }
    if let Some(([r, g, b], alpha)) = run.ink.background.map(channels) {
        add(pango::AttrColor::new_background(r, g, b).into());
        add(pango::AttrInt::new_background_alpha(alpha).into());
    }
    if run.ink.lines & 1 != 0 {
        add(pango::AttrInt::new_underline(pango::Underline::Single).into());
    }
    if run.ink.lines & 2 != 0 {
        add(pango::AttrInt::new_strikethrough(true).into());
    }
}

const TAG: &str = "exact-ink ";

/// The tag that paints `ink`. Runs with the same paint share it.
fn tag(buffer: &TextBuffer, ink: &Ink) -> TextTag {
    let name = format!("{TAG}{ink:?}");
    let table = buffer.tag_table();
    table.lookup(&name).unwrap_or_else(|| {
        let tag = TextTag::new(Some(&name));
        if let Some(colour) = ink.colour.map(raster::rgba) {
            tag.set_foreground_rgba(Some(&colour));
        }
        if let Some(colour) = ink.background.map(raster::rgba) {
            tag.set_background_rgba(Some(&colour));
        }
        if ink.lines & 1 != 0 {
            tag.set_underline(pango::Underline::Single);
        }
        if ink.lines & 2 != 0 {
            tag.set_strikethrough(true);
        }
        if let Some(italic) = ink.italic {
            tag.set_style(match italic {
                true => pango::Style::Italic,
                false => pango::Style::Normal,
            });
        }
        if let Some(weight) = ink.weight {
            tag.set_weight(weight.into());
        }
        table.add(&tag);
        tag
    })
}

/// Change the tags only where they differ, so that GTK shapes only those lines again.
fn tag_runs(buffer: &TextBuffer, runs: &[Run]) {
    let mut at = buffer.start_iter();
    for run in runs {
        let [start, end] = run.ends.map(|place| buffer.iter_at_offset(place.chars));
        tag_until(buffer, &mut at, &start, None);
        tag_until(buffer, &mut at, &end, Some(&tag(buffer, &run.ink)));
    }
    tag_until(buffer, &mut at, &buffer.end_iter(), None);
}

fn tag_until(buffer: &TextBuffer, at: &mut TextIter, end: &TextIter, wanted: Option<&TextTag>) {
    while *at < *end {
        let mut next = *at;
        next.forward_to_tag_toggle(None::<&TextTag>);
        let next = next.min(*end);
        let mut held = false;
        for tag in at.tags() {
            if Some(&tag) == wanted {
                held = true;
            } else if tag.name().is_some_and(|name| name.starts_with(TAG)) {
                buffer.remove_tag(&tag, at, &next);
            }
        }
        if let Some(tag) = wanted.filter(|_| !held) {
            buffer.apply_tag(tag, at, &next);
        }
        *at = next;
    }
}

#[test]
fn seeded_overlapping_ranges_become_runs_in_order() {
    let span = |range, flags, light| FieldDecoration {
        range,
        flags,
        colour: [light, 9],
        background: [7, 9],
    };
    // An italic range, a bold one over its end, and an underline over both.
    let spans = [
        span([2, 6], 1 | 2 << 8, 1),
        span([4, 9], 1 | 2 | 700 << 10, 2),
        span([5, 6], 1 << 3, 3),
    ];
    let palette = paint::Palette::default();
    let shown = runs("\u{1f600}abc\u{e9}f", &spans, palette);
    let shown: Vec<_> = (shown.iter())
        .map(|run| (run.ends.map(|e| (e.chars, e.bytes)), run.ink))
        .collect();
    let italic = Ink {
        colour: Some(1),
        italic: Some(true),
        ..Default::default()
    };
    let bold = Ink {
        colour: Some(2),
        background: Some(7),
        weight: Some(700),
        ..Default::default()
    };
    let both = Ink {
        italic: Some(true),
        ..bold
    };
    let lined = Ink { lines: 1, ..both };
    assert_eq!(
        shown,
        [
            ([(1, 4), (3, 6)], italic),
            ([(3, 6), (4, 7)], both),
            ([(4, 7), (5, 9)], lined),
            ([(5, 9), (6, 10)], bold),
        ]
    );
    let twice = [span([0, 3], 1, 1), span([3, 6], 1, 1)];
    assert_eq!(runs("abcdef", &twice, palette).len(), 1);
}
