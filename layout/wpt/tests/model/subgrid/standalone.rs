use super::*;

fn intrinsic_grid(style: &BoxStyle) -> bool {
    let grid = &style.grid_container;
    style.writing == Writing::default()
        && style.size == [LengthValue::Auto; 2]
        && style.min_size == [LengthValue::Auto; 2]
        && style.max_size == [LengthValue::Auto; 2]
        && style.aspect_ratio.is_none()
        && style.overflow == [Overflow::Visible; 2]
        && style.gap == [LengthValue::Px(0.); 2]
        && style.justify_content == JustifyContent::Normal
        && style.align_content == AlignContent::Normal
        && grid.justify_items == GridAlignment::Standard(AlignSelf::Normal)
        && grid.auto_flow == GridAutoFlow::default()
        && grid.auto_repeat.iter().all(Option::is_none)
        && grid.auto_tracks.iter().all(Vec::is_empty)
}

fn anonymous_word(
    tree: &SimpleTree,
    key: NodeKey,
    elements: &BTreeMap<NodeKey, &Resolved>,
) -> bool {
    let [child] = tree.children(key) else {
        return false;
    };
    let text = tree.text(*child);
    !elements.contains_key(child)
        && !text.is_empty()
        && text.bytes().all(|c| c.is_ascii_alphanumeric())
}

impl Projection<'_> {
    // When a single item spans every automatic column, only its children
    // use the interior lines. The parent needs the intrinsic width of
    // the span and the subgrid can size the columns together.
    pub(super) fn standalone(
        &mut self,
        tree: &mut SimpleTree,
        root: NodeKey,
    ) -> Result<(), String> {
        if tree.style(root).float != FloatSide::None {
            return Err("subgrid container".into());
        }
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            let style = tree.style(node);
            let count = style.grid.columns.len();
            if !intrinsic_grid(style)
                || count == 0
                || style.grid.columns.iter().any(|t| *t != GridTrackSize::Auto)
            {
                return Err("subgrid container".into());
            }
            let placement = self.place(tree, node, [count, style.grid.rows.len()])?;
            let items = placement.areas().ok_or("subgrid placement")?;
            let only = tree.children(node).len() == 1;
            if tree.children(node).is_empty() {
                return Err("subgrid contribution".into());
            }
            for (key, [columns, _]) in items {
                let Some(shared) = self.shared.remove(&key) else {
                    return Err("subgrid child".into());
                };
                let mut child = tree.style(key).clone();
                if shared.axes != [true, false]
                    || !item(&child)
                    || !intrinsic_grid(&child)
                    || columns[0] < 0
                    || columns[1] > count as i64
                {
                    return Err("subgrid axes".into());
                }
                let spec = self.elements.get(&key).ok_or("subgrid child")?;
                if node != root
                    && spec.grid_placement_raw[0].iter().any(|line| {
                        line.split_ascii_whitespace()
                            .any(|s| !matches!(s, "auto" | "span") && s.parse::<i32>().is_err())
                    })
                {
                    return Err("subgrid line name".into());
                }
                let tracks = (columns[1] - columns[0]) as usize;
                if tracks != 1 || !anonymous_word(tree, key, &self.elements) {
                    if !only || tracks != count {
                        return Err("subgrid contribution".into());
                    }
                    pending.push(key);
                }
                child.grid.columns = vec![GridTrackSize::Auto; tracks];
                child.grid_item.justify_self = GridAlignment::Standard(AlignSelf::Stretch);
                tree.set_style(key, child);
            }
        }
        Ok(())
    }
}
