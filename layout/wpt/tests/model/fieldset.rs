//! HTML §15.3.12. The rendered legend precedes the content in the box tree
//! even when selectors and the checker visit it last in the document.
use super::*;
use crate::mutations::ScriptAction;

pub(super) fn prepare(
    doc: &Document<'_>,
    styles: &mut [Resolved],
    computed: &mut [parity::Computed],
) -> Result<(), String> {
    let boxes: Vec<_> = doc
        .elements
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            matches!(e.name.as_str(), "fieldset" | "legend") && styles[*i].intrinsic_box.is_none()
        })
        .map(|(id, _)| id)
        .collect();
    if boxes.is_empty() {
        return Ok(());
    }
    if !doc.stable_when_logging()
        || doc
            .actions
            .iter()
            .any(|a| !matches!(a, ScriptAction::Check { .. }))
    {
        return Err("fieldset context".into());
    }
    for id in boxes {
        let element = &doc.elements[id];
        let parent = element.parent.ok_or("fieldset parent")?;
        let style = &mut computed[id].style;
        if element.name == "legend" {
            if doc.elements[parent].name != "fieldset" {
                return Err("legend parent".into());
            }
            style.part = Some(BoxPart::RenderedLegend);
        } else {
            let legendless_flex = !element.children.iter().any(
                |child| matches!(child, Child::Element(i) if doc.elements[*i].name == "legend"),
            ) && style.display == Display::Flex
                && styles[parent].display == Display::Block;
            if !legendless_flex
                && (!atomic(styles[parent].display)
                    || style.flex_item_keywords != FlexItemKeywords::default()
                    || style.min_size[1] != LengthValue::Auto)
            {
                return Err("fieldset context".into());
            }
        }
        let legendless_flex = element.name == "fieldset"
            && !element.children.iter().any(
                |child| matches!(child, Child::Element(i) if doc.elements[*i].name == "legend"),
            )
            && style.display == Display::Flex
            && styles[parent].display == Display::Block;
        if legendless_flex {
            style.justify_content = JustifyContent::FlexStart;
            styles[id].reading.push_str("justify-content:flex-start;");
        }
        if styles[id].hidden
            || (!legendless_flex
                && (style.display != Display::Block
                    || style.position != Position::Static
                    || style.size != [LengthValue::Auto; 2]
                    || style.max_size != [LengthValue::Auto; 2]
                    || style.aspect_ratio.is_some()
                    || style.align_content != AlignContent::Normal))
            || style.float != FloatSide::None
            || style.writing != styles[parent].writing
            || style.overflow != [Overflow::Visible; 2]
            || style.block.is_some()
            || styles[id].margin_trim.is_some()
            || computed[id].text.white_space != WhiteSpace::Normal
        {
            return Err("fieldset box".into());
        }
    }
    Ok(())
}

impl Build<'_, '_, '_> {
    fn fieldset_lines(&self, index: usize, children: &[Child]) -> bool {
        self.atomic_lines(index, children)
            && children.iter().all(|child| match child {
                Child::Element(id) => self.styles[*id].vertical_align == VerticalAlign::Baseline,
                Child::Text(_) => true,
            })
    }

    pub(super) fn fieldset(
        &mut self,
        index: usize,
        children: &mut Vec<Child>,
        key: NodeKey,
    ) -> Result<(), String> {
        let elements = &self.doc.elements;
        let mut legends = elements[index]
            .children
            .iter()
            .filter_map(|child| match child {
                Child::Element(id)
                    if self.computed[*id].style.part == Some(BoxPart::RenderedLegend) =>
                {
                    Some(*id)
                }
                _ => None,
            });
        let Some(legend) = legends.next() else {
            if self.computed[index].style.display == Display::Flex {
                return Ok(());
            }
            return Err("fieldset legend".into());
        };
        if legends.next().is_some() {
            return Err("multiple legends".into());
        }
        let label = &self.computed[legend].style;
        if label.margin != [LengthValue::Px(0.); 4]
            || label.min_size != [LengthValue::Auto; 2]
            || !self.fieldset_lines(legend, &elements[legend].children)
        {
            return Err("rendered legend".into());
        }
        children.retain(|child| !matches!(child, Child::Element(id) if *id == legend));
        if !self.fieldset_lines(index, children) {
            return Err("fieldset content".into());
        }
        self.node(legend, Some(key), false)
    }
}
