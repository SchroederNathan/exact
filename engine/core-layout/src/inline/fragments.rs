//! Where the runs of a paragraph stand on its lines.
use super::*;
use exact_core::{layout_seam::driver::RunFragment, style_ir::Direction};

impl CoreLayoutDriver {
    pub(super) fn fragments_of_runs(
        &self,
        paragraph: SlotId,
        runs: &[(SlotId, Range<usize>)],
    ) -> Option<PlacedRuns> {
        let inline = self.inline.as_ref()?;
        let lines = *inline.lines.get(&paragraph)?;
        let meta = self.nodes.find(&slot_key(paragraph))?;
        // Where each text ends in all of them, as the lines have them.
        let children = inline.run_children.get(&paragraph)?;
        let ends = children.iter().scan(0, |end, &child| {
            *end += self.job.tree().text(child).len();
            Some(*end)
        });
        let ends: Vec<_> = ends.collect();
        let width = line_box(meta).1;
        // `moved` has the letters that are drawn elsewhere: where the paragraph has them, and how far.
        let (shown, cut, moved) = self.job.with_lines(lines, |lines| {
            let (shown, end) = (lines.last()?.source.end, *ends.last()?);
            let drawn = moved_lines(&meta.style, lines, end, width);
            let line = &drawn.as_deref().unwrap_or(lines)[0];
            let wide = cuts_one_line(&meta.style) && line.used.raw() > width;
            let moved: Vec<_> = lines
                .iter()
                .zip(drawn.iter().flatten())
                .flat_map(|(from, to)| {
                    let xs = |line: &LineRecord| {
                        let ends = [line.origin.x, line.origin.x + line.used];
                        let glyphs = line.glyphs.iter().map(|glyph| glyph.position.x);
                        glyphs.chain(ends).map(LayoutUnit::raw).collect::<Vec<_>>()
                    };
                    let (from, to) = (xs(from), xs(to));
                    from.into_iter().zip(to).map(|(from, to)| (from, to - from))
                })
                .collect();
            Some((shown, lines.len() == 1 && (wide || shown < end), moved))
        })?;
        let place = |x: LayoutUnit| {
            let nearest = moved.iter().min_by_key(|(from, _)| (from - x.raw()).abs());
            LayoutUnit::from_raw(x.raw() + nearest.map_or(0, |(_, by)| *by))
        };
        // An ellipsis in the middle of a line moves the words after it.
        if meta.style.typography().overflow == 2 && (cut || !inline.shows_every_text) {
            return None;
        }
        let mut shaper = LateShaper(self.late_shaper.clone()?);
        // The top and bottom of a text from its baseline, as its line rounds them.
        let mut extent = |font: &FontStyle| {
            let font = shaper.primary(font);
            let m = shaper.metrics(font);
            let top = LayoutUnit::saturating_from_f64(-f64::from(m.ascent), Rounding::Floor);
            let bottom = LayoutUnit::saturating_from_f64(f64::from(m.descent), Rounding::Ceil);
            Some([top.ok()?, bottom.ok()?])
        };
        let mut texts = BTreeMap::new();
        for (number, &child) in children.iter().enumerate() {
            let [top, _] = extent(&self.job.tree().text_style(child).font)?;
            texts.insert(child, (number, top));
        }
        // The parts of the texts by their baseline, left and right, without hanging white space.
        let mut parts = Vec::new();
        let arena = self.job.arena();
        let fragment = arena.borrow(self.job.accepted_fragment(meta.key?)?);
        for placed in fragment.children.iter() {
            let part = arena.borrow(placed.fragment);
            if let Some(&(number, top)) = texts.get(&part.node) {
                let left = placed.offset.x + part.overflow.x;
                let right = left + part.overflow.width;
                if left < right {
                    parts.push((placed.offset.y - top, place(left), place(right), number));
                }
            }
        }
        parts.sort_unstable();
        let px = |unit: LayoutUnit| unit.raw() as f32 / 64.;
        let mut placed = PlacedRuns::new();
        for (run, range) in runs {
            let meta = self.nodes.find(&slot_key(*run))?;
            let lang = self.language(meta.style.typography().language);
            let [top, bottom] = extent(&text_style(meta.kind, &meta.style, lang).font)?;
            let mut list: Vec<RunFragment> = Vec::new();
            for &(baseline, left, right, _) in parts.iter().filter(|p| range.contains(&p.3)) {
                let (x, y, right) = (px(left), px(baseline + top), px(right));
                match list.last_mut() {
                    Some(last) if last.y == y && last.x + last.width >= x => {
                        last.width = right - last.x;
                    }
                    _ => list.push(RunFragment {
                        x,
                        y,
                        width: right - x,
                        height: px(bottom - top),
                        ..Default::default()
                    }),
                }
            }
            let Some(last) = list.last().map(|p| p.y) else {
                continue;
            };
            let (start, end) = if meta.style.direction == Direction::Rtl {
                let first = list[0].y;
                (
                    list.iter().rposition(|p| p.y == first)?,
                    list.iter().position(|p| p.y == last)?,
                )
            } else {
                (0, list.len() - 1)
            };
            list[start].start = true;
            list[end].end = ends[range.end - 1] <= shown;
            placed.push((*run, list));
        }
        Some(placed)
    }
}
