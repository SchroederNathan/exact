//! The rectangles of an element that holds a Markdown text.
use super::*;

/// A Markdown text is as many texts of its paragraph as its reader makes.
#[test]
fn an_element_holds_every_text_that_its_markdown_makes() {
    let mut s = CoreSession::new(1);
    s.layout.markdown_runs = Some(|text, _| {
        let word = |text: &str| OwnedTextRun {
            text: text.into(),
            ..Default::default()
        };
        text.split('*').map(word).collect()
    });
    s.set_layout_driver(Some(Box::<MockDriver>::default()));
    let (root, [_, outer, marked, last]) = s
        .turn(|t| {
            let kind = LayoutKind::Text;
            let mut node = |text: &str, parent| {
                t.layout_node(
                    text,
                    parent,
                    kind,
                    Constraints::default(),
                    StyleSite::default(),
                )
            };
            let root = node("", None)?;
            let first = node("a", Some(root))?;
            let outer = node("", Some(root))?;
            let marked = node("b*c*d", Some(outer))?;
            node("e", Some(outer))?;
            let last = node("f", Some(root))?;
            t.set_markdown(marked, true)?;
            Ok((root, [first, outer, marked, last]))
        })
        .unwrap();
    let picks = |id| [outer, marked, last].contains(&id);
    let texts =
        |(id, parts): &(SlotId, Vec<driver::RunFragment>)| (*id, parts[0].x, parts[0].width);
    let placed: Vec<_> = s
        .run_fragments(root, &picks)
        .unwrap()
        .iter()
        .map(texts)
        .collect();
    assert_eq!(placed, [(outer, 1., 4.), (marked, 1., 3.), (last, 5., 1.)]);
}
