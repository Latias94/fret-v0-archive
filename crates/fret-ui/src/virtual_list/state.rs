use fret_core::{NodeId, Px, Rect};

use crate::element::VirtualListKeyCacheMode;

use super::{VirtualListMetrics, VirtualRange};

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
