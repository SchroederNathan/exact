//! Cross-axis observations of unbreakable lines (CSS Align 3 §9).
use super::{css_whitespace, Build, Child, Family, LineHeight};
use exact_layout::*;
use std::{collections::BTreeMap, rc::Rc};

fn independent_axes(style: &BoxStyle) -> bool {
    style.aspect_ratio.is_none()
        && style.columns.is_none()
        && style.float == FloatSide::None
        && style.overflow == [Overflow::Visible; 2]
        && style.min_size == [LengthValue::Auto; 2]
        && style.max_size == [LengthValue::Auto; 2]
        && style.flex_item_keywords == FlexItemKeywords::default()
        && style.flex_basis == LengthValue::Auto
        && style.flex_grow == 0.
        && style.flex_shrink == 1.
        && style.inset == [LengthValue::Auto; 4]
        && style
            .margin
            .into_iter()
            .all(LengthValue::is_nonneg_finite_px)
        && style
            .padding
            .into_iter()
            .all(LengthValue::is_nonneg_finite_px)
        && style.gap.into_iter().all(LengthValue::is_nonneg_finite_px)
}

fn single_cell(style: &BoxStyle) -> bool {
    let normal = GridAlignment::Standard(AlignSelf::Normal);
    simple_tracks(style)
        && style.grid_container.justify_items == normal
        && style.grid_container.align_items == normal
        && matches!(style.grid.columns.as_slice(), [] | [GridTrackSize::Auto])
        && matches!(style.grid.rows.as_slice(), [] | [GridTrackSize::Auto])
}

fn simple_tracks(style: &BoxStyle) -> bool {
    let grid = &style.grid_container;
    grid.auto_repeat.iter().all(Option::is_none)
        && grid.auto_tracks.iter().all(Vec::is_empty)
        && style.grid.rows.iter().chain(&style.grid.columns).all(|t| {
            matches!(
                t,
                GridTrackSize::Auto | GridTrackSize::Length(LengthValue::Px(_))
            )
        })
}

fn shares_baseline(container: &BoxStyle, item: &BoxStyle) -> bool {
    if container.display == Display::Flex {
        return matches!(
            item.alignment_in(container),
            AlignItems::Baseline | AlignItems::LastBaseline
        );
    }
    let (own, inherited) = if container.writing.mode.is_vertical() {
        (
            item.grid_item.align_self,
            container.grid_container.align_items,
        )
    } else {
        (
            item.grid_item.justify_self,
            container.grid_container.justify_items,
        )
    };
    let align = if own == GridAlignment::default() {
        inherited
    } else {
        own
    };
    matches!(
        align,
        GridAlignment::Standard(AlignSelf::Baseline | AlignSelf::LastBaseline)
    )
}

impl Build<'_, '_, '_> {
    fn blocks(&self, parent: usize) -> Option<Vec<usize>> {
        let mut blocks = Vec::new();
        for child in &self.doc.elements[parent].children {
            match child {
                Child::Text(t) if css_whitespace(t) => (),
                Child::Element(id) if self.styles[*id].hidden => (),
                Child::Element(id) if self.doc.elements[*id].name == "div" => blocks.push(*id),
                _ => return None,
            }
        }
        Some(blocks)
    }

    fn text_block(&self, item: usize) -> Option<usize> {
        let style = &self.computed[item].style;
        if !independent_axes(style)
            || style.position != Position::Static
            || style.size != [LengthValue::Auto; 2]
            || self.computed[item].text.white_space != WhiteSpace::Normal
        {
            return None;
        }
        match style.display {
            Display::Block => return Some(item),
            Display::Flex
                if style.flex_direction == FlexDirection::Row
                    && style.flex_wrap == FlexWrap::Nowrap
                    && style.align_items == AlignItems::Normal =>
            {
                ()
            }
            Display::Grid if single_cell(style) => (),
            _ => return None,
        }
        let [child] = self.blocks(item)?[..] else {
            return None;
        };
        let inner = &self.styles[child];
        (inner.unstyled && inner.writing == style.writing).then_some(child)
    }

    fn fixed_height(&self, block: usize) -> Option<LayoutUnit> {
        let font = self.styles[block].font;
        let text = &self.computed[block].text;
        let height = text.used_line_height()?;
        if !matches!(font.family, Family::Monospace | Family::Serif)
            || font.weight != 400
            || font.size <= 0.
            || text.overflow_wrap != OverflowWrap::Normal
            || !matches!(font.line_height, LineHeight::Px(v) if v.fract() == 0.)
            || height <= LayoutUnit::ZERO
            || height.raw() % (2 * LayoutUnit::SCALE) != 0
        {
            return None;
        }
        // Only break_text may introduce a line separator. An authored
        // U+2028 need not have the same effect as a br in normal white space.
        let mut has_word = false;
        for child in &self.doc.elements[block].children {
            match child {
                Child::Text(t) if t.is_ascii() => has_word |= !css_whitespace(t),
                Child::Element(id) if self.doc.elements[*id].name == "br" => (),
                _ => return None,
            }
        }
        has_word.then_some(height)
    }

    // A single flex line or grid with no axis coupling cannot use the
    // words' inline advances to place an item along its block axis.
    pub(super) fn baseline_lines(&self) -> Option<BTreeMap<usize, LayoutUnit>> {
        let body = self.doc.elements.iter().position(|e| e.name == "body")?;
        if [0, body]
            .iter()
            .any(|&i| !self.styles[i].unstyled || self.styles[i].writing != Writing::default())
            || self.before_boxes.iter().any(Option::is_some)
            || self.styles.iter().any(|s| s.margin_trim.is_some())
        {
            return None;
        }
        let [parent] = self.blocks(body)?[..] else {
            return None;
        };
        let container = &self.computed[parent].style;
        let vertical = container.writing.mode.is_vertical();
        if !crate::compare::only_item_offsets(self.doc, parent, 0)
            || !independent_axes(container)
            || !matches!(container.position, Position::Static | Position::Relative)
            || !container.size[usize::from(vertical)].is_nonneg_finite_px()
            || container.size[usize::from(!vertical)] != LengthValue::Auto
            || self.computed[parent].text.white_space != WhiteSpace::Normal
        {
            return None;
        }
        match container.display {
            Display::Flex if !vertical && container.flex_direction == FlexDirection::Column => (),
            Display::Flex
                if vertical
                    && container.flex_direction == FlexDirection::Row
                    && container.flex_wrap == FlexWrap::Nowrap =>
            {
                ()
            }
            Display::Grid if simple_tracks(container) => (),
            _ => return None,
        }
        let mut lines = BTreeMap::new();
        for item in self.blocks(parent)? {
            let style = &self.computed[item].style;
            if !style.writing.mode.is_vertical() || !shares_baseline(container, style) {
                return None;
            }
            let block = self.text_block(item)?;
            lines.insert(block, self.fixed_height(block)?);
        }
        Some(lines)
    }

    pub(super) fn add_lines(
        &mut self,
        key: NodeKey,
        writing: Writing,
        text: &str,
        height: LayoutUnit,
    ) -> Result<(), String> {
        // Even line heights put the central baseline exactly halfway
        // across the line regardless of the face's ascent and descent.
        let mut line = LeafMetrics::fixed([LayoutUnit::ZERO, height]);
        line.baseline = Some(LayoutUnit::from_raw(height.raw() / 2));
        for word in text.split('\u{2028}') {
            if word.is_empty() || !word.bytes().all(|c| c.is_ascii_alphanumeric()) {
                return Err("font".into());
            }
            let child = self.tree.insert(
                Some(key),
                BoxStyle {
                    display: Display::Block,
                    writing,
                    leaf_sizing: LeafSizing::BlockText,
                    ..Default::default()
                },
            );
            self.tree
                .set_measured_leaf(child, self.tree.epoch(child), Some(Rc::new(line)))
                .expect("new line has no children");
        }
        Ok(())
    }
}
