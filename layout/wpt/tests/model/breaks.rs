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
    edge: RunEdge,
}

#[derive(Default)]
enum RunEdge {
    #[default]
    Plain,
    Atom,
    MixedAtom,
    Other,
}

impl RunEdge {
    fn text(ch: char) -> Self {
        if ch.is_ascii_alphanumeric() {
            Self::Plain
        } else {
            Self::Other
        }
    }

    // A break after an atom can use the atom's wrapping mode instead of
    // the enclosing box's. A trailing atom needs no such break.
    fn cross_mode(&mut self, a: WhiteSpace, b: WhiteSpace) {
        let wraps = |mode| !matches!(mode, WhiteSpace::Pre | WhiteSpace::Nowrap);
        if matches!(self, Self::Atom) && wraps(a) != wraps(b) {
            *self = Self::MixedAtom;
        }
    }

    fn append_text(&mut self, text: &str, mode: WhiteSpace) -> Result<(), String> {
        let keeps_breaks = !matches!(mode, WhiteSpace::Normal | WhiteSpace::Nowrap);
        let forced = |c| keeps_breaks && matches!(c, '\n' | '\r');
        for (index, line) in text.split(forced).enumerate() {
            if index != 0 {
                *self = Self::Plain;
            }
            let trimmed = line.trim_matches(inline_spacing::collapsible_space);
            if let (Some(first), Some(last)) = (trimmed.chars().next(), trimmed.chars().next_back())
            {
                self.append(Self::text(first), Self::text(last))?;
            } else if matches!(self, Self::MixedAtom)
                && !line.is_empty()
                && keeps_breaks
                && mode != WhiteSpace::PreLine
            {
                return Err("inline wrapping".into());
            }
        }
        Ok(())
    }

    // Punctuation and nonbreaking spaces can change the break next to
    // an atom even when ordinary spaces or span edges intervene.
    fn append(&mut self, first: Self, last: Self) -> Result<(), String> {
        if matches!(
            (&*self, first),
            (Self::MixedAtom, _) | (Self::Atom, Self::Other) | (Self::Other, Self::Atom)
        ) {
            return Err("inline wrapping".into());
        }
        *self = last;
        Ok(())
    }
}

impl Build<'_, '_, '_> {
    // At an interruption the solver can read the wrong style for a
    // min-content break. Bidi controls also participate in line breaking
    // at definite widths, where break-word and white-space matter too.
    pub(super) fn validate_inline_wrapping(&self, block: usize) -> Result<(), String> {
        let mut run = ParagraphWrapping::default();
        self.walk_inline_runs(block, &mut run)?;
        if run.interrupted && run.mixed_anywhere || run.bidi && run.mixed_rules {
            return Err("inline wrapping".into());
        }
        Ok(())
    }

    fn walk_inline_runs(&self, parent: usize, run: &mut ParagraphWrapping) -> Result<(), String> {
        let outer = &self.computed[parent].text;
        for child in &self.doc.elements[parent].children {
            let i = match child {
                Child::Text(text) if self.styles[parent].font.ready(self.doc) => {
                    run.edge.append_text(text, outer.white_space)?;
                    continue;
                }
                Child::Text(_) => continue,
                Child::Element(i) => *i,
            };
            let s = &self.styles[i];
            if s.hidden {
                continue;
            }
            let node = &self.doc.elements[i];
            let text = &self.computed[i].text;
            let placeholder = s.positioned || s.float != FloatSide::None;
            let span = s.display == Display::Inline && s.replaced.is_none() && node.name != "br";
            if span || placeholder {
                let empty = node.children.iter().all(|child| match child {
                    Child::Element(id) => self.styles[*id].hidden,
                    Child::Text(text) => text.is_empty(),
                });
                let space_changes = text.white_space != outer.white_space;
                run.interrupted |= placeholder || empty || space_changes;
                run.mixed_anywhere |= (text.overflow_wrap == OverflowWrap::Anywhere)
                    != (outer.overflow_wrap == OverflowWrap::Anywhere);
                run.bidi |= span && s.bidi != UnicodeBidi::Normal;
                run.mixed_rules |= space_changes || text.overflow_wrap != outer.overflow_wrap;
            }
            if span {
                run.edge.cross_mode(outer.white_space, text.white_space);
                self.walk_inline_runs(i, run)?;
            } else {
                self.validate_inline_wrapping(i)?;
                if placeholder {
                    continue;
                }
                if !inline(s.display) || node.name == "br" {
                    run.edge = RunEdge::Plain;
                    continue;
                }
                run.edge.append(RunEdge::Atom, RunEdge::Atom)?;
            }
            run.edge.cross_mode(text.white_space, outer.white_space);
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
