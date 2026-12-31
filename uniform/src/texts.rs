//! The lines of a scene's texts, each decoded once.
use crate::{QuickMap, mark_links, quick::Quick};
use exact_painted::{Part, Read, read_part};
use exact_scene::{
    Revision, Snapshot,
    exgl::{ExglDocument, decode_base64},
};
use std::{cell::RefCell, ops::Range, sync::Arc};

/// After how many reads the lines that none of them had are forgotten.
const KEPT: u32 = 256;

/// Reads scene after scene, and keeps the lines of the texts, most of which stay as they are.
#[derive(Default)]
pub struct Texts {
    known: RefCell<QuickMap<u32, Known>>,
    reads: u32,
    /// Whether [`Self::apply`] says which texts change.
    follows: bool,
}

struct Known {
    /// The name of the lines as the scene has them.
    name: u64,
    /// Whether the scene has had them since they were read, as [`Texts::apply`] knows.
    is_same: bool,
    lines: Arc<ExglDocument>,
    /// The lines with the look of their links, and the name of that.
    marked: Option<(u64, Arc<ExglDocument>)>,
    /// The last read that had them.
    read: u32,
}

impl Texts {
    /// Applies a revision to the scene that is read here. Of the texts, only those that it brings are then
    /// looked at again.
    pub fn apply(&mut self, scene: &mut Snapshot, revision: &Revision) -> Result<(), String> {
        let known = self.known.get_mut();
        #[cfg(exact_tier2_text)]
        for row in &revision.glyph_lines {
            if let Some(known) = known.get_mut(&row.node) {
                known.is_same = false;
            }
        }
        let followed = std::mem::replace(&mut self.follows, cfg!(exact_tier2_text));
        let applied = scene.apply(revision);
        if !followed || revision.header.whole != 0 || applied.is_err() {
            known.values_mut().for_each(|known| known.is_same = false);
        }
        applied
    }

    /// Gives the links of a text of the last read their look, as [`mark_links`] does.
    pub fn mark(
        &mut self,
        node: u32,
        text: &mut Arc<ExglDocument>,
        links: &[Range<usize>],
        dark: bool,
        forced: Option<u32>,
    ) {
        let name = Quick::of((links, dark, forced));
        let known = self.known.get_mut().get_mut(&node);
        let mut known = known.filter(|known| Arc::ptr_eq(&known.lines, text));
        let marked = known.as_mut().and_then(|known| known.marked.as_ref());
        if let Some((_, marked)) = marked.filter(|(of, _)| *of == name) {
            *text = marked.clone();
            return;
        }
        mark_links(Arc::make_mut(text), links, dark, forced);
        if let Some(known) = known {
            known.marked = Some((name, text.clone()));
        }
    }

    /// As [`read_part`].
    pub fn read(&mut self, scene: &Snapshot, part: Part) -> Result<Read, String> {
        self.reads = self.reads.wrapping_add(1);
        let lines = |node: u32, wire: &str| self.lines(node, wire);
        let lines = Some(&lines as _);
        let read = read_part(scene, Part { lines, ..part });
        self.forget();
        read
    }

    fn lines(&self, node: u32, wire: &str) -> Result<Arc<ExglDocument>, &'static str> {
        let mut known = self.known.borrow_mut();
        let mut known_name = None;
        if let Some(kept) = known.get_mut(&node) {
            let is_same = kept.is_same && self.follows;
            let mut name = || *known_name.insert(Quick::of(wire));
            if is_same || kept.name == name() {
                (kept.is_same, kept.read) = (true, self.reads);
                return Ok(kept.lines.clone());
            }
        }
        let lines = Arc::new(decode_base64(wire)?);
        let kept = Known {
            name: known_name.unwrap_or_else(|| Quick::of(wire)),
            is_same: true,
            lines: lines.clone(),
            marked: None,
            read: self.reads,
        };
        known.insert(node, kept);
        Ok(lines)
    }

    fn forget(&mut self) {
        if self.reads.is_multiple_of(KEPT) {
            let known = self.known.get_mut();
            known.retain(|_, kept| self.reads.wrapping_sub(kept.read) < KEPT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_scene::exgl::{encode_base64, encode_v3};

    #[test]
    fn a_text_is_decoded_again_only_when_it_has_changed() {
        let wire = |text: &str| {
            let document = ExglDocument {
                source_text: text.into(),
                ..ExglDocument::default()
            };
            encode_base64(&encode_v3(&document))
        };
        let (one, two) = (wire("one"), wire("two"));
        let mut texts = Texts::default();
        let first = texts.lines(1, &one).unwrap();
        assert_eq!(first.source_text, "one");
        assert!(Arc::ptr_eq(&first, &texts.lines(1, &one).unwrap()));
        assert_eq!(texts.lines(1, &two).unwrap().source_text, "two");
        assert_eq!(texts.lines(2, &one).unwrap().source_text, "one");
        assert!(texts.lines(2, "?").is_err());

        // Only the second is read from now on.
        for read in 1..=KEPT {
            texts.reads = read;
            texts.lines(2, &one).unwrap();
            texts.forget();
        }
        assert!(texts.known.get_mut().keys().eq([&2]));
    }
    #[cfg(all(exact_scene_admission, exact_tier2_text))]
    #[test]
    fn only_the_texts_that_a_revision_brings_are_looked_at_again() {
        use exact_scene::{Acknowledgement, GlyphLines, Item, Node, Producer, Side, Tables};
        let wire = |text: &str| {
            let document = ExglDocument {
                source_text: text.into(),
                ..ExglDocument::default()
            };
            encode_base64(&encode_v3(&document))
        };
        let mut scene = Tables::default();
        scene.roots.push(1);
        let item = |node, children| Item {
            node: Node {
                node,
                generation: 1,
                ..Node::default()
            },
            children,
        };
        scene.items = vec![item(1, vec![2, 3]), item(2, vec![]), item(3, vec![])];
        let write = |scene: &mut Tables, node: u32, text: &str| {
            let row = GlyphLines {
                node,
                ..GlyphLines::default()
            };
            GlyphLines::of_mut(&mut scene.sides).insert(node.into(), (row, wire(text)));
        };
        write(&mut scene, 2, "one");
        write(&mut scene, 3, "two");
        let mut producer = Producer::new(1, 1).unwrap();
        let (mut held, mut texts) = (Snapshot::default(), Texts::default());
        let first = scene.clone();
        let whole = producer.next(first.clone()).unwrap().unwrap();
        texts.apply(&mut held, &whole).unwrap();
        let lines = |texts: &Texts, held: &Snapshot| {
            [2, 3].map(|node| {
                let (_, wire) = held.row::<GlyphLines>(node).unwrap();
                texts.lines(node, wire).unwrap()
            })
        };
        let before = lines(&texts, &held);
        // The name of one that is the same is not asked for.
        texts.known.get_mut().get_mut(&2).unwrap().name = 0;
        write(&mut scene, 3, "three");
        let taken = Acknowledgement::new(1, whole.header.revision, 1);
        producer.acknowledge(&taken).unwrap();
        let next = producer.next(scene).unwrap().unwrap();
        texts.apply(&mut held, &next).unwrap();
        let after = lines(&texts, &held);
        assert!(Arc::ptr_eq(&before[0], &after[0]));
        assert_eq!(after[1].source_text, "three");
        // A scene that is given whole can have any other.
        let mut again = Producer::new(1, 2).unwrap();
        let whole = again.next(first).unwrap().unwrap();
        let mut held = Snapshot::default();
        texts.apply(&mut held, &whole).unwrap();
        assert_eq!(lines(&texts, &held)[1].source_text, "two");
    }

    #[test]
    fn a_text_with_links_is_marked_once_for_each_look() {
        let wire = encode_base64(&encode_v3(&ExglDocument {
            source_text: "a link".into(),
            ..ExglDocument::default()
        }));
        let mut texts = Texts::default();
        let mut marked = |dark| {
            let mut text = texts.lines(1, &wire).unwrap();
            texts.mark(1, &mut text, &[2..6], dark, None);
            text
        };
        let light = marked(false);
        assert!(Arc::ptr_eq(&light, &marked(false)));
        assert!(!Arc::ptr_eq(&light, &marked(true)));
    }
}
