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
    /// The parent for a box in flow, or the absolute containing block.
    container: Option<NodeKey>,
    absolute: bool,
    contains_fixed: bool,
    size: Option<LayoutSize>,
}

/// The scope of one layout. Resolve independent queries together, then lay out
/// the changed absolute boxes. Rebuild the scope after a change to an anchor.
pub struct AnchorSizes<'a> {
    tree: &'a dyn LayoutTree,
    blocks: BTreeMap<NodeKey, Block>,
}

impl<'a> AnchorSizes<'a> {
    pub fn from_layout<T: LayoutTree>(job: &'a LayoutJob<T>) -> Result<Self, &'static str> {
        let root = job.accepted_root().ok_or("anchor layout root")?;
        let tree = job.tree();
        let mut blocks = BTreeMap::new();
        // Hoisted absolute children can be placed in a different order from
        // the source. Only the source tree determines which name wins.
        let root_node = job.arena().borrow(root).node;
        if !tree.contains(root_node) || tree.parent(root_node).is_some() {
            return Err("anchor layout root");
        }
        let mut pending = vec![(root_node, None)];
        while let Some((node, absolute_container)) = pending.pop() {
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
                absolute_container
            } else {
                tree.parent(node)
            };
            blocks.insert(
                node,
                Block {
                    order: blocks.len(),
                    container,
                    absolute,
                    contains_fixed: style.contains_fixed,
                    size: None,
                },
            );
            let next = if style.contains_positioned(Position::Absolute) {
                Some(node)
            } else {
                absolute_container
            };
            pending.extend(tree.children(node).iter().rev().map(|&child| (child, next)));
        }

        let mut fragments = vec![root];
        while let Some(id) = fragments.pop() {
            let fragment = job.arena().borrow(id);
            let block = blocks
                .get_mut(&fragment.node)
                .ok_or("anchor block fragment")?;
            if fragment.key.1 != tree.epoch(fragment.node) {
                return Err("stale anchor fragment");
            }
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
        if blocks.values().any(|block| block.size.is_none()) {
            return Err("missing anchor fragment");
        }
        Ok(Self { tree, blocks })
    }

    /// Supply all boxes with the queried name. Chromium 156 takes the last
    /// eligible box in tree order even when the draft prefers an ancestor
    /// (LLP 1186.000 S8.2). A missing anchor leaves the declaration to its
    /// fallback or the invalid-at-computed-value rule.
    ///
    /// A fixed containing block between the winning anchor (inclusive)
    /// and the query's containing block (exclusive) can transform the
    /// border box. Without a coordinate mapping this returns an error.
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
        let available = |node: &NodeKey| {
            let candidate = self.blocks.get(node)?;
            let mut block = candidate;
            let mut crosses_space = false;
            loop {
                crosses_space |= block.contains_fixed;
                let parent = block.container?;
                if parent == container {
                    return (!block.absolute || block.order < query.order)
                        .then_some((candidate, crosses_space));
                }
                block = self.blocks.get(&parent)?;
            }
        };
        let Some((anchor, crosses_space)) = candidates
            .iter()
            .filter_map(available)
            .max_by_key(|(block, _)| block.order)
        else {
            return Ok(None);
        };
        // A fixed containing block can transform the anchor's border box.
        // Only the winner needs a mapping into the query's containing block.
        if crosses_space {
            return Err("anchor coordinate space");
        }
        let size = anchor.size.ok_or("missing anchor fragment")?;
        let vertical = |node| self.tree.style(node).writing.mode.is_vertical();
        let height = match axis {
            AnchorAxis::Width => false,
            AnchorAxis::Height => true,
            AnchorAxis::Inline => vertical(container),
            AnchorAxis::Block => !vertical(container),
            AnchorAxis::SelfInline => vertical(target),
            AnchorAxis::SelfBlock => !vertical(target),
        };
        Ok(Some(if height { size.height } else { size.width }))
    }
}
