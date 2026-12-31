//! Named anchor sizes in unfragmented block flow (CSS Anchor Positioning 1 §§2.3, 5.1).
use alloc::{collections::BTreeMap, vec};
use exact_layout::*;

/// Physical, containing-block logical or querying-box logical dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorAxis {
    Width,
    Height,
    Inline,
    Block,
    SelfInline,
    SelfBlock,
}

struct Block {
    order: usize,
    container: Option<NodeKey>,
    absolute: bool,
    vertical: bool,
    size: Option<LayoutSize>,
}

/// The scope of one layout. Resolve independent queries together, then lay out
/// the changed absolute boxes. Rebuild the scope after a change to an anchor.
pub struct AnchorSizes {
    blocks: BTreeMap<NodeKey, Block>,
}

impl AnchorSizes {
    pub fn from_layout<T: LayoutTree>(
        job: &LayoutJob<T>,
        root: FragmentId,
    ) -> Result<Self, &'static str> {
        let tree = job.tree();
        let mut blocks = BTreeMap::new();
        // Hoisted absolute children can be placed in a different order from
        // the source. Only the source tree determines which name wins.
        let root_node = job.arena().get(root).node;
        if tree.parent(root_node).is_some() {
            return Err("anchor layout root");
        }
        let mut pending = vec![(root_node, None)];
        while let Some((node, positioned)) = pending.pop() {
            let style = tree.style(node);
            if style.display == Display::None {
                continue;
            }
            if !matches!(style.display, Display::Block | Display::FlowRoot)
                || !matches!(
                    style.position,
                    Position::Static | Position::Relative | Position::Absolute
                )
                || style.establishes_columns()
                || style.size_containment().is_some()
            {
                return Err("anchor block flow");
            }
            let absolute = style.position == Position::Absolute;
            let container = if absolute {
                positioned
            } else {
                tree.parent(node)
            };
            blocks.insert(
                node,
                Block {
                    order: blocks.len(),
                    container,
                    absolute,
                    vertical: style.writing.mode.is_vertical(),
                    size: None,
                },
            );
            let next = if style.position == Position::Static {
                positioned
            } else {
                Some(node)
            };
            pending.extend(tree.children(node).iter().rev().map(|&child| (child, next)));
        }

        let mut fragments = vec![root];
        while let Some(id) = fragments.pop() {
            let fragment = job.arena().get(id);
            let block = blocks
                .get_mut(&fragment.node)
                .ok_or("anchor block fragment")?;
            if fragment.index != 0
                || fragment.break_token.is_some()
                || block.size.replace(fragment.size).is_some()
            {
                return Err("fragmented anchor box");
            }
            fragments.extend(
                fragment
                    .children
                    .iter()
                    .map(|c| job.published_child(c.fragment)),
            );
        }
        Ok(Self { blocks })
    }

    /// Supply all boxes with the queried name. A missing anchor leaves the
    /// declaration to its fallback or the invalid-at-computed-value rule.
    pub fn resolve(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
        axis: AnchorAxis,
    ) -> Result<Option<LayoutUnit>, &'static str> {
        let query = self.blocks.get(&target).ok_or("anchor target")?;
        let container = query
            .container
            .filter(|_| query.absolute)
            .ok_or("anchor containing block")?;
        // At the shared containing block, an in-flow subtree is already
        // laid out. An absolute subtree must precede the query.
        let acceptable = |mut node: NodeKey| {
            while let Some(block) = self.blocks.get(&node) {
                let Some(parent) = block.container else { break };
                if parent == container {
                    return !block.absolute || block.order < query.order;
                }
                node = parent;
            }
            false
        };
        let Some(anchor) = candidates
            .iter()
            .filter(|&&node| acceptable(node))
            .filter_map(|node| self.blocks.get(node))
            .max_by_key(|block| block.order)
        else {
            return Ok(None);
        };
        let size = anchor.size.ok_or("missing anchor fragment")?;
        let height = match axis {
            AnchorAxis::Width => false,
            AnchorAxis::Height => true,
            AnchorAxis::Inline => self.blocks[&container].vertical,
            AnchorAxis::Block => !self.blocks[&container].vertical,
            AnchorAxis::SelfInline => query.vertical,
            AnchorAxis::SelfBlock => !query.vertical,
        };
        Ok(Some(if height { size.height } else { size.width }))
    }
}
