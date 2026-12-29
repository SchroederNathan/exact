use super::*;

fn break_run(run: &str) -> bool {
    let bytes = run.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|ch| ch.is_ascii_alphanumeric() || *ch == b' ')
}

#[derive(Default)]
struct ParagraphWrapping {
    interrupted: bool,
    mixed_anywhere: bool,
    bidi: bool,
    mixed_rules: bool,
}

impl Build<'_, '_, '_> {
    // At an interruption the solver can read the wrong style for a
    // min-content break. Bidi controls also participate in line breaking
    // at definite widths, where break-word and white-space matter too.
    pub(super) fn validate_inline_wrapping(&self) -> Result<(), String> {
        let mut paragraphs = BTreeMap::<_, ParagraphWrapping>::new();
        for (i, node) in self.doc.elements.iter().enumerate() {
            let s = &self.styles[i];
            let placeholder = s.positioned || s.float != FloatSide::None;
            let inline = s.display == Display::Inline && s.replaced.is_none() && node.name != "br";
            if s.hidden || !(placeholder || inline) {
                continue;
            }
            let parent = node.parent.expect("the root is a block");
            let empty = node.children.iter().all(|child| match child {
                Child::Element(id) => self.styles[*id].hidden,
                Child::Text(text) => text.is_empty(),
            });
            let text = &self.computed[i].text;
            let outer = &self.computed[parent].text;
            let space_changes = text.white_space != outer.white_space;
            let interrupted = placeholder || empty || space_changes;
            let mixed_rules = space_changes || text.overflow_wrap != outer.overflow_wrap;
            let bidi = inline && s.bidi != UnicodeBidi::Normal;
            if !interrupted && !mixed_rules && !bidi {
                continue;
            }
            let block = self
                .doc
                .ancestors(i)
                .find(|&p| self.styles[p].display != Display::Inline)
                .expect("the root is a block");
            let paragraph = paragraphs.entry(block).or_default();
            paragraph.interrupted |= interrupted;
            paragraph.mixed_anywhere |= (text.overflow_wrap == OverflowWrap::Anywhere)
                != (outer.overflow_wrap == OverflowWrap::Anywhere);
            paragraph.bidi |= bidi;
            paragraph.mixed_rules |= mixed_rules;
            if paragraph.interrupted && paragraph.mixed_anywhere
                || paragraph.bidi && paragraph.mixed_rules
            {
                return Err("inline wrapping".into());
            }
        }
        Ok(())
    }

    // At zero line height a single tall atom can determine the height
    // of the whole line without measuring any text.
    pub(super) fn atomic_lines(&self, index: usize, children: &[Child]) -> bool {
        let parent = &self.styles[index];
        if !matches!(
            parent.font.line_height,
            LineHeight::Factor(0.) | LineHeight::Px(0.)
        ) || self.before_boxes[index].is_some()
        {
            return false;
        }
        // With zero line height the engine rounds negative half-leading
        // down to a whole pixel. A positive descent would enlarge the line.
        // A rendered legend is checked before it has a layout node.
        let font = &self.computed[index].text.font;
        let metrics = crate::ahem::line_metrics(font.font.at_size(font.size));
        if metrics.ascent < ((metrics.ascent + metrics.descent) * 0.5).ceil() {
            return false;
        }
        let mut need_atom = true;
        for child in children {
            let id = match child {
                Child::Text(t) if css_whitespace(t) => continue,
                Child::Text(_) => return false,
                Child::Element(id) => *id,
            };
            let element = &self.doc.elements[id];
            let style = &self.styles[id];
            let metrics = &self.computed[id].style;
            if self.before_boxes[id].is_some()
                || self.leaves[id].is_some()
                || !element.children.is_empty()
                || style.positioned
                || style.float != FloatSide::None
            {
                return false;
            }
            if need_atom {
                if style.display != Display::InlineBlock
                    || style.writing != parent.writing
                    || !matches!(metrics.size[1], LengthValue::Px(n) if n >= parent.font.size)
                    || metrics.max_size[1] != LengthValue::Auto
                    || !metrics
                        .margin
                        .into_iter()
                        .all(LengthValue::is_nonneg_finite_px)
                {
                    return false;
                }
            } else if element.name != "br" || style.clear != ClearSide::None {
                return false;
            }
            need_atom = !need_atom;
        }
        !need_atom
    }

    pub(super) fn break_text(
        &mut self,
        index: usize,
        children: &mut Vec<Child>,
        key: NodeKey,
    ) -> Result<(), String> {
        let style = &self.styles[index];
        let white_space = self.computed[index].text.white_space;
        let is_break = |id: usize| self.doc.elements[id].name == "br";
        let has_break = children
            .iter()
            .any(|child| matches!(child, Child::Element(id) if is_break(*id)));
        if !has_break
            || (self.independent_text.contains(&index)
                && children.iter().all(|child| {
                    matches!(child, Child::Element(id) if is_break(*id) && self.styles[*id].clear == ClearSide::None)
                }))
        {
            return Ok(());
        }
        let all_clearing_between_blocks = children.iter().all(|child| match child {
            Child::Text(t) => css_whitespace(t) && white_space == WhiteSpace::Normal,
            Child::Element(id) if is_break(*id) => self.styles[*id].clear != ClearSide::None,
            Child::Element(id) => {
                let s = &self.styles[*id];
                s.hidden || s.positioned || s.float != FloatSide::None || !inline(s.display)
            }
        });
        if all_clearing_between_blocks {
            return Ok(());
        }
        let br_between_atomics = self.doc.elements[index].name == "body"
            && children.iter().all(|child| match child {
                Child::Text(t) => css_whitespace(t) && white_space == WhiteSpace::Normal,
                Child::Element(id) if is_break(*id) => true,
                Child::Element(id) => {
                    let s = &self.styles[*id];
                    s.hidden
                        || s.positioned
                        || s.float != FloatSide::None
                        || !inline(s.display)
                        || s.display != Display::Inline
                }
            });
        if br_between_atomics {
            return Ok(());
        }
        let cell_lines = style.display == Display::TableCell && style.table.baseline;
        if !(matches!(style.display, Display::Block | Display::InlineBlock) || cell_lines)
            || white_space != WhiteSpace::Normal
        {
            return Err("br context".into());
        }
        if self.atomic_lines(index, children) {
            // Collapsible whitespace at the start or end of a forced line vanishes.
            children.retain(|c| matches!(c, Child::Element(_)));
            return Ok(());
        }
        // A trailing absolute block leaves all forced lines intact. Keep
        // the box after the text so its containing block can position it.
        let mut end = children.len();
        while let Some(Child::Element(id)) = children[..end].last() {
            let child = &self.computed[*id].style;
            if child.position != Position::Absolute
                || child.display != Display::Block
                || style.writing.mode.is_vertical()
                || [child.inset[0], child.inset[2]] == [LengthValue::Auto; 2]
            {
                break;
            }
            end -= 1;
        }
        let mut text = String::new();
        let mut needs_text = true;
        const OUTER_SPACE: [char; 4] = [' ', '\n', '\r', '\t'];
        for (i, child) in children[..end].iter().enumerate() {
            match child {
                Child::Text(run) if needs_text => {
                    let mut run = run.as_str();
                    if i == 0 {
                        run = run.trim_start_matches(OUTER_SPACE);
                    }
                    if i + 1 == end {
                        run = run.trim_end_matches(OUTER_SPACE);
                    }
                    if !break_run(run) {
                        return Err("br context".into());
                    }
                    text.push_str(run);
                }
                Child::Element(id)
                    if !needs_text
                        && is_break(*id)
                        && self.styles[*id].clear == ClearSide::None =>
                {
                    // The text engine consumes a forced-break item at U+2028.
                    // The DOM element stays selectable and admits no box observations.
                    text.push('\u{2028}');
                    self.nodes[*id] = self.tree.insert(
                        Some(key),
                        BoxStyle {
                            display: Display::None,
                            ..Default::default()
                        },
                    );
                }
                _ => return Err("br context".into()),
            }
            needs_text = !needs_text;
        }
        if needs_text {
            return Err("br context".into());
        }
        children.splice(..end, [Child::Text(text)]);
        Ok(())
    }
}
