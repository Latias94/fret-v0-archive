use fret_core::{Axis, NodeId, Px, Rect};

use crate::element::VirtualListKeyCacheMode;

use super::{
    VirtualExtentSnapshot, VirtualListMetrics, VirtualPlacementSeed, VirtualRange,
    VirtualScrollAnchor,
};
use crate::scroll::{
    VirtualListScrollCommand, VirtualListScrollCommandId, VirtualListScrollHandle,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum VirtualListScrollReceiver {
    /// Migration-only unbound element state keeps the legacy frame-wide command behavior.
    #[default]
    Unbound,
    /// A new placement exists only in the detached candidate and receives no earlier command.
    PendingPublication,
    /// One committed placement receives commands newer than its publication watermark.
    Registered {
        command_watermark: VirtualListScrollCommandId,
    },
}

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
    scroll_receiver: VirtualListScrollReceiver,
    pub(crate) last_scroll_command_id: Option<VirtualListScrollCommandId>,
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

    pub(crate) fn prepare_bound_scroll_receiver(&mut self) {
        if self.scroll_receiver == VirtualListScrollReceiver::Unbound {
            self.scroll_receiver = VirtualListScrollReceiver::PendingPublication;
        }
    }

    pub(crate) fn adopt_scroll_receiver_seed(&mut self, seed: VirtualPlacementSeed) -> bool {
        match self.scroll_receiver {
            VirtualListScrollReceiver::Unbound | VirtualListScrollReceiver::PendingPublication => {
                self.scroll_receiver = VirtualListScrollReceiver::Registered {
                    command_watermark: seed.command_watermark,
                };
                self.last_scroll_command_id = seed.last_consumed_command_id;
                true
            }
            VirtualListScrollReceiver::Registered { command_watermark } => {
                command_watermark == seed.command_watermark
            }
        }
    }

    pub(crate) fn adopt_placement_geometry_seed(&mut self, axis: Axis, seed: VirtualPlacementSeed) {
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
    }

    pub(crate) fn placement_seed(
        &self,
        axis: Axis,
        keys: &[crate::ItemKey],
    ) -> Option<VirtualPlacementSeed> {
        let VirtualListScrollReceiver::Registered { command_watermark } = self.scroll_receiver
        else {
            return None;
        };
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
        Some(VirtualPlacementSeed {
            viewport,
            offset,
            anchor,
            command_watermark,
            last_consumed_command_id: self.last_scroll_command_id,
        })
    }

    pub(crate) fn finalize_scroll_receiver(
        &mut self,
        command_watermark: VirtualListScrollCommandId,
    ) -> bool {
        match self.scroll_receiver {
            VirtualListScrollReceiver::PendingPublication => {
                self.scroll_receiver = VirtualListScrollReceiver::Registered { command_watermark };
                true
            }
            VirtualListScrollReceiver::Registered {
                command_watermark: previous,
            } if previous.shares_handle(command_watermark) => true,
            VirtualListScrollReceiver::Registered { .. } => {
                self.scroll_receiver = VirtualListScrollReceiver::Registered { command_watermark };
                self.last_scroll_command_id = None;
                true
            }
            VirtualListScrollReceiver::Unbound => false,
        }
    }

    pub(crate) fn can_finalize_scroll_receiver(&self) -> bool {
        !matches!(self.scroll_receiver, VirtualListScrollReceiver::Unbound)
    }

    pub(crate) fn pending_scroll_command(
        &mut self,
        handle: &VirtualListScrollHandle,
        frame_id: fret_core::FrameId,
    ) -> Option<(VirtualListScrollCommandId, VirtualListScrollCommand)> {
        let (id, command) = match self.scroll_receiver {
            VirtualListScrollReceiver::Unbound => handle.pending_command(frame_id)?,
            VirtualListScrollReceiver::PendingPublication => return None,
            VirtualListScrollReceiver::Registered { command_watermark } => {
                let (id, command) = handle.current_command()?;
                if !id.is_after(command_watermark) {
                    return None;
                }
                (id, command)
            }
        };
        (self.last_scroll_command_id != Some(id)).then_some((id, command))
    }

    pub(crate) fn commit_scroll_command(&mut self, id: VirtualListScrollCommandId) {
        self.last_scroll_command_id = Some(id);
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
            scroll_receiver: _,
            last_scroll_command_id: _,
            metrics,
            items_revision: _,
            key_cache: _,
            layout_scratch,
        } = self;
        metrics.retained_product_is_code_free() && layout_scratch.retained_product_is_code_free()
    }
}
