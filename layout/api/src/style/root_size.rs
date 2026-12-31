//! A new size of a root, as a window that is resized gives it at each step.
use super::*;
use alloc::rc::Rc;

/// What a root had before [`SimpleTree::resize_root`].
pub(crate) struct RootSize {
    pub(crate) key: NodeKey,
    size: [f32; 2],
    epoch: Epoch,
    style_epoch: Epoch,
}

impl SimpleTree {
    /// Whether `key` is a root whose style changes with `size` in nothing but the pixels of its
    /// size, and is not shared with another box or with what the turn restores.
    pub(crate) fn resizes_in_place(&mut self, key: NodeKey, size: [LengthValue; 2]) -> bool {
        let pixels = |size: [LengthValue; 2]| size.iter().all(|v| v.is_nonneg_finite_px());
        let style = self.style(key);
        pixels(style.size)
            && pixels(size)
            && self.parent(key).is_none()
            && Rc::get_mut(&mut self.node_mut(key).style).is_some()
    }

    /// Gives `key` the pixels `size` where it [`Self::resizes_in_place`].
    pub(crate) fn resize_root(&mut self, key: NodeKey, size: [LengthValue; 2]) -> RootSize {
        #[cfg(debug_assertions)]
        {
            let mut next = self.style(key).clone();
            next.size = size;
            self.assert_same_summary(key, &next);
            assert!(!self.reads_otherwise(key, &next));
        }
        let turn = self.turn;
        let node = self.node_mut(key);
        let was = core::mem::replace(&mut Rc::make_mut(&mut node.style).size, size);
        let before = RootSize {
            key,
            size: was.map(|v| if let LengthValue::Px(px) = v { px } else { 0. }),
            epoch: node.epoch,
            style_epoch: node.style_epoch,
        };
        node.style_epoch = turn;
        self.touch_local(key);
        before
    }

    pub(crate) fn restore_root_size(&mut self, before: RootSize) {
        let node = self.node_mut(before.key);
        Rc::make_mut(&mut node.style).size = before.size.map(LengthValue::Px);
        (node.epoch, node.style_epoch) = (before.epoch, before.style_epoch);
    }
}
