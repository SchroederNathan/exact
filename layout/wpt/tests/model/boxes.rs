//! CSS 2 §9.2.1.1. The box tree can have more siblings than the DOM.
use super::*;

pub(super) fn split_sizes_only(
    doc: &Document<'_>,
    styles: &[Resolved],
    computed: &[parity::Computed],
) -> bool {
    !doc.quirks
        && doc.single_static_check()
        && !doc.rules.iter().any(crate::css::Rule::reads_later_siblings)
        && styles.iter().zip(computed).all(|(s, c)| {
            s.hidden
                || (s.writing == Writing::default()
                    && s.float == FloatSide::None
                    && s.clear == ClearSide::None
                    && s.margin_trim.is_none()
                    && s.replaced.is_none()
                    && matches!(
                        s.display,
                        Display::Block | Display::Inline | Display::FlowRoot | Display::InlineBlock
                    )
                    && c.style.position == Position::Static
                    && c.style.block.is_none()
                    && c.style.aspect_ratio.is_none()
                    && c.style.overflow == [Overflow::Visible; 2])
        })
        && crate::compare::only_subtree_geometry(
            doc,
            |i, _| {
                styles[i].display == Display::Block
                    && doc.elements[i]
                        .children
                        .iter()
                        .all(|c| matches!(c, Child::Text(_)))
            },
            |_| false,
        )
}

impl Build<'_, '_, '_> {
    pub(super) fn insert_before_box(&mut self, index: usize, parent: NodeKey) {
        if let Some((before, _)) = &self.before_boxes[index] {
            let key = self.tree.insert(Some(parent), before.style.clone());
            self.tree.set_text_style(key, before.text.clone());
        }
    }

    pub(super) fn split_inline(
        &mut self,
        index: usize,
        key: NodeKey,
        parent: Option<NodeKey>,
    ) -> Result<(), String> {
        let node = &self.doc.elements[index];
        let (Some(container), Some(parent), Some(block)) =
            (node.parent, parent, flow::only_child(self.doc, index))
        else {
            return Err("block in inline".into());
        };
        let normal = |i: usize| {
            self.computed[i].text.white_space == WhiteSpace::Normal
                && (self.styles[i].font.ready(self.doc) || self.serif_line(i))
        };
        if !self.split_sizes_only
            || !matches!(
                self.styles[container].display,
                Display::Block | Display::FlowRoot | Display::InlineBlock
            )
            || !normal(container)
            || !normal(index)
            || self.computed[block].text.white_space != WhiteSpace::Normal
            || self.styles[index].vertical_align != VerticalAlign::Baseline
            || self.styles[block].display != Display::Block
            || !self.doc.elements[block]
                .children
                .iter()
                .all(|c| matches!(c, Child::Text(t) if css_whitespace(t)))
        {
            return Err("block in inline".into());
        }

        self.lines.split_runs.push(container);
        // Slice the decoration at the break. Each empty inline still
        // contributes its outside edge to the adjoining anonymous line.
        let computed = &self.computed[index];
        let mut opening = computed.style.clone();
        opening.margin[1] = LengthValue::Px(0.);
        opening.padding[1] = LengthValue::Px(0.);
        opening.border.right = LayoutUnit::ZERO;
        self.tree.set_style(key, opening);
        self.node(block, Some(parent), false)?;
        let mut closing = computed.style.clone();
        closing.margin[3] = LengthValue::Px(0.);
        closing.padding[3] = LengthValue::Px(0.);
        closing.border.left = LayoutUnit::ZERO;
        let end = self.tree.insert(Some(parent), closing);
        self.tree.set_text_style(end, computed.text.clone());
        Ok(())
    }
}
