use fret_core::{Axis, NodeId, Px, Rect};

use crate::element::VirtualListKeyCacheMode;

use super::{
    VirtualExtentSnapshot, VirtualListMetrics, VirtualPlacementSeed, VirtualRange,
    VirtualScrollAnchor,
};
use crate::scroll::{VirtualListScrollCommand, VirtualListScrollHandle};

/// Sealed cross-frame kernel state for a virtual list.
#[derive(Debug, Default, Clone)]
pub(crate) struct VirtualListState {
    pub(crate) offset_x: Px,
    pub(crate) offset_y: Px,
    pub(crate) viewport_w: Px,
    pub(crate) viewport_h: Px,
    /// Placement-local geometry hint, revalidated against current metrics before use.
    pub(crate) window_range: Option<VirtualRange>,
    /// Placement-local render hint, never used as cross-publication revision authority.
    pub(crate) render_window_range: Option<VirtualRange>,
    pub(crate) last_scroll_direction_forward: Option<bool>,
    pub(crate) has_final_viewport: bool,
    pub(crate) initial_viewport_overscan_catchup: usize,
    pub(crate) deferred_scroll_offset_hint: Option<Px>,
    pub(crate) scroll_command_initialized: bool,
    pub(crate) last_scroll_command_revision: u64,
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

    pub(crate) fn adopt_placement_seed(&mut self, axis: Axis, seed: VirtualPlacementSeed) {
        match axis {
            Axis::Vertical => {
                self.viewport_h = seed.viewport;
                self.offset_y = seed.offset;
            }
            Axis::Horizontal => {
                self.viewport_w = seed.viewport;
                self.offset_x = seed.offset;
            }
        }
        self.has_final_viewport = seed.viewport.0 > 0.0;
        self.scroll_command_initialized = true;
        self.last_scroll_command_revision = seed.last_consumed_command_revision;
    }

    pub(crate) fn placement_seed(
        &self,
        axis: Axis,
        keys: &[crate::ItemKey],
    ) -> VirtualPlacementSeed {
        let (viewport, offset) = match axis {
            Axis::Vertical => (self.viewport_h, self.offset_y),
            Axis::Horizontal => (self.viewport_w, self.offset_x),
        };
        let anchor = (viewport.0 > 0.0 && !keys.is_empty())
            .then(|| self.metrics.visible_range(offset, viewport, 0))
            .flatten()
            .and_then(|range| {
                let index = range.start_index;
                let key = *keys.get(index)?;
                let start = self.metrics.offset_for_index(index);
                Some(VirtualScrollAnchor {
                    key,
                    local_offset: Px((offset.0 - start.0).max(0.0)),
                })
            });
        VirtualPlacementSeed {
            viewport,
            offset,
            anchor,
            last_consumed_command_revision: self.last_scroll_command_revision,
        }
    }

    pub(crate) fn pending_scroll_command(
        &mut self,
        handle: &VirtualListScrollHandle,
        frame_id: fret_core::FrameId,
    ) -> Option<(u64, VirtualListScrollCommand)> {
        let command = handle.pending_command(frame_id);
        if !self.scroll_command_initialized {
            self.scroll_command_initialized = true;
            if command.is_none() {
                return None;
            }
        }
        let (revision, command) = command?;
        if self.last_scroll_command_revision == revision {
            return None;
        }
        Some((revision, command))
    }

    pub(crate) fn commit_scroll_command(&mut self, revision: u64) {
        self.scroll_command_initialized = true;
        self.last_scroll_command_revision = revision;
    }

    pub(crate) fn axis_viewport_and_offset(&self, axis: Axis) -> (Px, Px) {
        match axis {
            Axis::Vertical => (self.viewport_h, self.offset_y),
            Axis::Horizontal => (self.viewport_w, self.offset_x),
        }
    }

    pub(crate) fn set_axis_offset(&mut self, axis: Axis, offset: Px) {
        match axis {
            Axis::Vertical => self.offset_y = offset,
            Axis::Horizontal => self.offset_x = offset,
        }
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
            scroll_command_initialized: _,
            last_scroll_command_revision: _,
            metrics,
            items_revision: _,
            key_cache: _,
            layout_scratch,
        } = self;
        metrics.retained_product_is_code_free() && layout_scratch.retained_product_is_code_free()
    }
}
