use super::*;
use crate::cache_key::CacheKeyBuilder;
use crate::elements::GlobalElementId;
use crate::environment::EnvironmentCacheKey;

const RETAINED_HOST_PREFETCH_STEP_MAX: usize = 12;

pub(crate) struct PrepaintAfterLayoutInputs<'a> {
    services: &'a mut dyn UiServices,
    scale_factor: f32,
}

impl<'a> PrepaintAfterLayoutInputs<'a> {
    pub(in crate::tree) fn new(services: &'a mut dyn UiServices, scale_factor: f32) -> Self {
        Self {
            services,
            scale_factor,
        }
    }

    fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    fn into_interaction_inputs(
        self,
        environment: EnvironmentCacheKey,
    ) -> PrepaintInteractionInputs<'a> {
        PrepaintInteractionInputs {
            services: self.services,
            scale_factor: self.scale_factor,
            environment,
        }
    }
}

pub(super) struct PrepaintInteractionInputs<'a> {
    services: &'a mut dyn UiServices,
    scale_factor: f32,
    environment: EnvironmentCacheKey,
}

#[derive(Clone)]
struct VirtualListPrepaintInputs {
    element: GlobalElementId,
    binding: Option<crate::virtual_list::VirtualListBinding>,
    product: Option<crate::virtual_list::VirtualWindowSnapshot>,
    axis: fret_core::Axis,
    len: usize,
    items_revision: u64,
    measure_mode: crate::element::VirtualListMeasureMode,
    render_extent_revision: u64,
    overscan: usize,
    estimate_row_height: fret_core::Px,
    gap: fret_core::Px,
    scroll_margin: fret_core::Px,
    scroll_handle: crate::scroll::VirtualListScrollHandle,
}

#[derive(Debug, Clone, Copy)]
struct VirtualListPrepaintWindowUpdate {
    prev_items_revision: u64,
    prev_viewport: fret_core::Px,
    prev_offset: fret_core::Px,
    visible_range: Option<crate::virtual_list::VirtualRange>,
    prev_window_range: Option<crate::virtual_list::VirtualRange>,
    render_window_range: Option<crate::virtual_list::VirtualRange>,
    window_range: Option<crate::virtual_list::VirtualRange>,
    extent_revision: u64,
    membership_covers_requested_range: bool,
    membership_index_lookups: usize,
    viewport: fret_core::Px,
    offset: fret_core::Px,
    applied_scroll_command_id: Option<crate::scroll::VirtualListScrollCommandId>,
    deferred_scroll_to_item: bool,
    window_mismatch: bool,
    window_shift_kind: crate::tree::UiDebugVirtualListWindowShiftKind,
    content_extent: fret_core::Px,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct VirtualListPrepaintWindowOutput {
    pub(crate) element: GlobalElementId,
    pub(crate) binding: Option<crate::virtual_list::VirtualListBinding>,
    pub(crate) axis: fret_core::Axis,
    pub(crate) len: usize,
    pub(crate) items_revision: u64,
    pub(crate) measure_mode: crate::element::VirtualListMeasureMode,
    pub(crate) render_extent_revision: u64,
    pub(crate) extent_revision: u64,
    pub(crate) overscan: usize,
    pub(crate) estimate_row_height: fret_core::Px,
    pub(crate) gap: fret_core::Px,
    pub(crate) scroll_margin: fret_core::Px,
    pub(crate) visible_range: Option<crate::virtual_list::VirtualRange>,
    pub(crate) rendered_range: Option<crate::virtual_list::VirtualRange>,
    pub(crate) window_range: Option<crate::virtual_list::VirtualRange>,
    pub(crate) membership_covers_requested_range: bool,
    pub(crate) viewport: fret_core::Px,
    pub(crate) offset: fret_core::Px,
    #[cfg(test)]
    pub(crate) window_shift_kind: crate::tree::UiDebugVirtualListWindowShiftKind,
}

impl VirtualListPrepaintWindowOutput {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            element: _,
            binding,
            axis: _,
            len,
            items_revision: _,
            measure_mode,
            render_extent_revision: _,
            extent_revision: _,
            overscan: _,
            estimate_row_height: _,
            gap: _,
            scroll_margin: _,
            visible_range: _,
            rendered_range,
            window_range,
            membership_covers_requested_range,
            viewport: _,
            offset: _,
            #[cfg(test)]
                window_shift_kind: _,
        } = self;
        let rendered_range_is_valid = rendered_range.is_none_or(|range| {
            range.count == *len
                && range.start_index <= range.end_index
                && range.end_index < range.count
        });
        let covered_request_is_attributed =
            !membership_covers_requested_range || (binding.is_some() && window_range.is_some());
        binding.is_none_or(|binding| binding.retained_product_is_code_free())
            && measure_mode.retained_product_is_code_free()
            && rendered_range_is_valid
            && covered_request_is_attributed
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct InteractionCacheEntry {
    pub(super) generation: u64,
    pub(super) key: PaintCacheKey,
    pub(super) origin: Point,
    pub(super) start: u32,
    pub(super) end: u32,
}

impl InteractionCacheEntry {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            generation: _,
            key,
            origin: _,
            start: _,
            end: _,
        } = self;
        key.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(super) struct InteractionRecord {
    pub(super) node: NodeId,
    pub(super) parent: Option<NodeId>,
    pub(super) bounds: Rect,
    pub(super) render_transform_inv: Option<Transform2D>,
    pub(super) children_render_transform_inv: Option<Transform2D>,
    pub(super) clips_hit_test: bool,
    pub(super) clip_hit_test_corner_radii: Option<Corners>,
    pub(super) is_focusable: bool,
    pub(super) focus_traversal_children: bool,
    pub(super) can_scroll_descendant_into_view: bool,
}

impl InteractionRecord {
    pub(super) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            node: _,
            parent: _,
            bounds: _,
            render_transform_inv: _,
            children_render_transform_inv: _,
            clips_hit_test: _,
            clip_hit_test_corner_radii: _,
            is_focusable: _,
            focus_traversal_children: _,
            can_scroll_descendant_into_view: _,
        } = self;
        true
    }
}

#[derive(Debug, Default)]
pub(super) struct InteractionCacheState {
    generation: u64,
    pub(super) prev_records: Vec<InteractionRecord>,
    pub(super) records: Vec<InteractionRecord>,
    replay_scratch: Vec<InteractionRecord>,
    pub(super) source_generation: u64,
    pub(super) target_generation: u64,
    pub(super) hits: u32,
    pub(super) misses: u32,
    pub(super) replayed_records: u32,
}

impl InteractionCacheState {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            generation: _,
            prev_records,
            records,
            replay_scratch,
            source_generation: _,
            target_generation: _,
            hits: _,
            misses: _,
            replayed_records: _,
        } = self;
        prev_records
            .iter()
            .all(InteractionRecord::retained_product_is_code_free)
            && records
                .iter()
                .all(InteractionRecord::retained_product_is_code_free)
            && replay_scratch
                .iter()
                .all(InteractionRecord::retained_product_is_code_free)
    }
}

impl InteractionCacheState {
    pub(super) fn begin_frame(&mut self) {
        self.source_generation = self.generation;
        self.target_generation = self.generation.saturating_add(1);
        self.hits = 0;
        self.misses = 0;
        self.replayed_records = 0;

        std::mem::swap(&mut self.prev_records, &mut self.records);
        self.records.clear();
    }

    pub(super) fn finish_frame(&mut self) {
        self.generation = self.target_generation;
    }

    pub(super) fn invalidate_recording(&mut self) {
        self.prev_records.clear();
        self.records.clear();
        self.replay_scratch.clear();
        self.generation = self.generation.saturating_add(1);
    }
}

mod entry;
mod interaction;
mod virtual_list;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod retained_product_tests {
    use super::*;

    #[test]
    fn populated_interaction_cache_is_code_free() {
        let record = InteractionRecord {
            node: NodeId::default(),
            parent: None,
            bounds: Rect::default(),
            render_transform_inv: None,
            children_render_transform_inv: None,
            clips_hit_test: true,
            clip_hit_test_corner_radii: None,
            is_focusable: true,
            focus_traversal_children: true,
            can_scroll_descendant_into_view: false,
        };
        let mut state = InteractionCacheState::default();
        state.prev_records.push(record);
        state.records.push(record);
        state.replay_scratch.push(record);
        state.hits = 1;
        state.replayed_records = 1;

        assert!(state.retained_product_is_code_free());
    }
}
