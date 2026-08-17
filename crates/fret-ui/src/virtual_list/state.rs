use fret_core::{NodeId, Px, Rect};

use crate::element::VirtualListKeyCacheMode;

use super::{VirtualExtentSnapshot, VirtualListMetrics, VirtualRange};

/// Sealed cross-frame kernel state for a virtual list.
#[derive(Debug, Default, Clone)]
pub(crate) struct VirtualListState {
    pub(crate) offset_x: Px,
    pub(crate) offset_y: Px,
    pub(crate) viewport_w: Px,
    pub(crate) viewport_h: Px,
    pub(crate) window_range: Option<VirtualRange>,
    pub(crate) render_window_range: Option<VirtualRange>,
    pub(crate) last_scroll_direction_forward: Option<bool>,
    pub(crate) has_final_viewport: bool,
    pub(crate) initial_viewport_overscan_catchup: usize,
    pub(crate) deferred_scroll_offset_hint: Option<Px>,
    pub(crate) metrics: VirtualListMetrics,
    pub(crate) items_revision: u64,
    pub(crate) key_cache: VirtualListKeyCacheMode,
    pub(crate) layout_scratch: VirtualListLayoutScratch,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct VirtualListLayoutScratch {
    pub(crate) measured_updates: Vec<(NodeId, usize, Px)>,
    pub(crate) barrier_roots: Vec<(NodeId, Rect)>,
    pub(crate) roots_needing_layout: Vec<(NodeId, Rect)>,
}

impl VirtualListLayoutScratch {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            measured_updates: _,
            barrier_roots: _,
            roots_needing_layout: _,
        } = self;
        true
    }
}

impl VirtualListState {
    pub(crate) fn extent_snapshot(&self) -> VirtualExtentSnapshot {
        VirtualExtentSnapshot::new(self.metrics.clone(), self.items_revision, self.key_cache)
    }

    /// Adopts the exact extent authority of the current publication into a fresh detached build.
    ///
    /// A non-fresh state is never overwritten: that would let a duplicate element occurrence or
    /// stale seed replace geometry already established by the candidate itself.
    pub(crate) fn adopt_extent_snapshot(&mut self, snapshot: &VirtualExtentSnapshot) -> bool {
        if self.metrics.extent_revision() != 0
            || self.metrics.count() != 0
            || self.window_range.is_some()
            || self.render_window_range.is_some()
        {
            return false;
        }

        self.metrics = snapshot.metrics.clone();
        self.items_revision = snapshot.items_revision;
        self.key_cache = snapshot.key_cache;
        true
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            offset_x: _,
            offset_y: _,
            viewport_w: _,
            viewport_h: _,
            window_range: _,
            render_window_range: _,
            last_scroll_direction_forward: _,
            has_final_viewport: _,
            initial_viewport_overscan_catchup: _,
            deferred_scroll_offset_hint: _,
            metrics,
            items_revision: _,
            key_cache: _,
            layout_scratch,
        } = self;
        metrics.retained_product_is_code_free() && layout_scratch.retained_product_is_code_free()
    }
}
