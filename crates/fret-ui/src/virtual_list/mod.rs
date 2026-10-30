use std::marker::PhantomData;
use std::panic::Location;
use std::sync::Arc;

use fret_core::Px;
use fret_runtime::window_publication::{ViewPlacementId, WindowPublicationId};

use crate::authoring::{Element, ElementLoweringCx, ElementOutput, IntoElement};
use crate::declarative::frame::DetachedFrameSubtree;
use crate::element::{VirtualListKeyCacheMode, VirtualListMeasureMode};
use crate::environment::EnvironmentCacheKey;
use crate::scroll::{ScrollStrategy, VirtualListScrollCommandId};
use crate::tree::DetachedUiSubtree;

mod metrics;
mod state;

use metrics::IndexedMeasurements;
pub(crate) use state::VirtualListState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VirtualListBinding {
    pub(crate) element: crate::GlobalElementId,
    pub(crate) placement: ViewPlacementId,
    pub(crate) publication: WindowPublicationId,
}

impl VirtualListBinding {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            element: _,
            placement: _,
            publication: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VirtualRowMembership {
    pub(crate) key: crate::ItemKey,
    pub(crate) index: usize,
    pub(crate) element: crate::GlobalElementId,
}

impl VirtualRowMembership {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            key: _,
            index: _,
            element: _,
        } = self;
        true
    }
}

/// One exact inactive row whose mounted sealed state moved out of a retired publication.
pub(crate) struct DetachedVirtualRow {
    membership: VirtualRowMembership,
    tree: Option<DetachedUiSubtree>,
    frame: Option<DetachedFrameSubtree>,
}

#[cfg(test)]
thread_local! {
    static DETACHED_VIRTUAL_ROW_DROPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
impl Drop for DetachedVirtualRow {
    fn drop(&mut self) {
        if self.tree.is_some() || self.frame.is_some() {
            DETACHED_VIRTUAL_ROW_DROPS.with(|drops| drops.set(drops.get().saturating_add(1)));
        }
    }
}

#[cfg(test)]
pub(crate) fn detached_virtual_row_drop_count_for_test() -> usize {
    DETACHED_VIRTUAL_ROW_DROPS.with(std::cell::Cell::get)
}

impl DetachedVirtualRow {
    pub(crate) fn new(
        membership: VirtualRowMembership,
        tree: DetachedUiSubtree,
        frame: DetachedFrameSubtree,
    ) -> Self {
        debug_assert_eq!(tree.original_root(), frame.original_root());
        debug_assert_eq!(tree.element(), Some(membership.element));
        debug_assert_eq!(frame.element(), membership.element);
        debug_assert_eq!(tree.node_count(), frame.node_count());
        Self {
            membership,
            tree: Some(tree),
            frame: Some(frame),
        }
    }

    pub(crate) fn membership(&self) -> VirtualRowMembership {
        self.membership
    }

    pub(crate) fn tree(&self) -> &DetachedUiSubtree {
        self.tree
            .as_ref()
            .expect("a retained detached row owns one tree subtree")
    }

    pub(crate) fn frame(&self) -> &DetachedFrameSubtree {
        self.frame
            .as_ref()
            .expect("a retained detached row owns one frame subtree")
    }

    pub(crate) fn into_parts(
        mut self,
    ) -> (
        VirtualRowMembership,
        DetachedUiSubtree,
        DetachedFrameSubtree,
    ) {
        let tree = self
            .tree
            .take()
            .expect("a detached virtual row retains one tree subtree until transfer");
        let frame = self
            .frame
            .take()
            .expect("a detached virtual row retains one frame subtree until transfer");
        (self.membership, tree, frame)
    }

    fn retained_product_is_code_free(&self) -> bool {
        self.membership.retained_product_is_code_free()
            && self
                .tree
                .as_ref()
                .is_some_and(DetachedUiSubtree::retained_product_is_code_free)
            && self
                .frame
                .as_ref()
                .is_some_and(DetachedFrameSubtree::retained_product_is_code_free)
    }

    #[cfg(test)]
    fn node_count_for_test(&self) -> usize {
        self.tree
            .as_ref()
            .expect("a retained detached row owns its tree subtree")
            .node_count()
    }

    #[cfg(test)]
    fn measured_size_for_test(&self) -> fret_core::Size {
        self.tree
            .as_ref()
            .expect("a retained detached row owns its tree subtree")
            .measured_size_for_element_for_test(self.membership.element)
            .expect("a detached virtual row retains its root element")
    }

    #[cfg(test)]
    fn measured_size_for_element_for_test(
        &self,
        element: crate::GlobalElementId,
    ) -> Option<fret_core::Size> {
        self.tree
            .as_ref()
            .expect("a retained detached row owns its tree subtree")
            .measured_size_for_element_for_test(element)
    }
}

/// Ordered, move-only inactive membership for one exact list placement.
#[derive(Default)]
pub(crate) struct DetachedVirtualRowArchive {
    rows: Vec<DetachedVirtualRow>,
}

impl DetachedVirtualRowArchive {
    pub(crate) fn try_reserve_exact(&mut self, additional: usize) -> Result<(), ()> {
        self.rows.try_reserve_exact(additional).map_err(|_| ())
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &DetachedVirtualRow> {
        self.rows.iter()
    }

    pub(crate) fn take_exact(
        &mut self,
        membership: VirtualRowMembership,
    ) -> Option<DetachedVirtualRow> {
        let index = self
            .rows
            .iter()
            .position(|row| row.membership == membership)?;
        Some(self.rows.remove(index))
    }

    pub(crate) fn push_prepared(&mut self, row: DetachedVirtualRow) {
        debug_assert!(self.rows.len() < self.rows.capacity());
        self.rows.push(row);
    }

    #[cfg(test)]
    pub(crate) fn measured_size_for_exact_for_test(
        &self,
        membership: VirtualRowMembership,
    ) -> Option<fret_core::Size> {
        self.rows
            .iter()
            .find(|row| row.membership == membership)
            .map(DetachedVirtualRow::measured_size_for_test)
    }

    #[cfg(test)]
    pub(crate) fn measured_size_for_element_for_exact_for_test(
        &self,
        membership: VirtualRowMembership,
        element: crate::GlobalElementId,
    ) -> Option<fret_core::Size> {
        self.rows
            .iter()
            .find(|row| row.membership == membership)
            .and_then(|row| row.measured_size_for_element_for_test(element))
    }

    #[cfg(test)]
    pub(crate) fn retained_node_count_for_test(&self) -> usize {
        self.rows
            .iter()
            .map(DetachedVirtualRow::node_count_for_test)
            .sum()
    }

    fn retained_product_is_code_free(&self) -> bool {
        self.rows
            .iter()
            .all(DetachedVirtualRow::retained_product_is_code_free)
    }
}

/// Code-free geometry published for one placement-owned virtual-list render window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VirtualWindowGeometry {
    pub(crate) axis: fret_core::Axis,
    pub(crate) measure_mode: VirtualListMeasureMode,
    pub(crate) key_cache: VirtualListKeyCacheMode,
    pub(crate) extent_revision: u64,
    pub(crate) requested_overscan: usize,
    pub(crate) rendered_range: Option<VirtualRange>,
    pub(crate) estimate_row_height: Px,
    pub(crate) gap: Px,
    pub(crate) scroll_margin: Px,
}

impl VirtualWindowGeometry {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            axis: _,
            measure_mode,
            key_cache,
            extent_revision: _,
            requested_overscan: _,
            rendered_range: _,
            estimate_row_height: _,
            gap: _,
            scroll_margin: _,
        } = self;
        measure_mode.retained_product_is_code_free() && key_cache.retained_product_is_code_free()
    }
}

/// Code-free output of one placement-owned virtual-list render window.
///
/// The row builder and key lookup never enter this product. Geometry, active membership, and the
/// bounded move-only archive of already sealed detached subtrees are published with the exact
/// placement.
pub(crate) struct VirtualWindowProduct {
    pub(crate) binding: VirtualListBinding,
    pub(crate) items_revision: u64,
    pub(crate) item_count: usize,
    pub(crate) keys: Arc<[crate::ItemKey]>,
    pub(crate) keep_alive_budget: usize,
    pub(crate) pinned_indices: Arc<[usize]>,
    pub(crate) geometry: VirtualWindowGeometry,
    pub(crate) active: Arc<[VirtualRowMembership]>,
    pub(crate) detached: DetachedVirtualRowArchive,
}

/// Cloneable read projection used by prepaint.
///
/// Detached row custody is intentionally absent: prepaint may inspect membership and geometry but
/// cannot attach, detach, reuse, or evict rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VirtualWindowSnapshot {
    pub(crate) binding: VirtualListBinding,
    pub(crate) items_revision: u64,
    pub(crate) item_count: usize,
    pub(crate) keys: Arc<[crate::ItemKey]>,
    pub(crate) keep_alive_budget: usize,
    pub(crate) pinned_indices: Arc<[usize]>,
    pub(crate) geometry: VirtualWindowGeometry,
    pub(crate) active: Arc<[VirtualRowMembership]>,
}

/// Code-free extent authority transferred from the exact current publication into its candidate
/// replacement.
///
/// The indexed measurements are shared immutably across the detached build and use copy-on-write
/// only if the candidate mutates them before the old publication retires.
#[derive(Debug, Clone)]
pub(crate) struct VirtualExtentSnapshot {
    metrics: VirtualListMetrics,
    items_revision: u64,
    key_cache: VirtualListKeyCacheMode,
}

impl VirtualExtentSnapshot {
    pub(crate) fn new(
        metrics: VirtualListMetrics,
        items_revision: u64,
        key_cache: VirtualListKeyCacheMode,
    ) -> Self {
        Self {
            metrics,
            items_revision,
            key_cache,
        }
    }

    pub(crate) fn extent_revision(&self) -> u64 {
        self.metrics.extent_revision()
    }

    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            metrics,
            items_revision: _,
            key_cache,
        } = self;
        metrics.retained_product_is_code_free() && key_cache.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VirtualWindowSeedError {
    ItemsRevisionKeyMismatch,
    ReceiverStateMismatch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SealedVirtualRange {
    range: VirtualRange,
    items_revision: u64,
    extent_revision: u64,
}

impl SealedVirtualRange {
    pub(crate) const fn new(
        range: VirtualRange,
        items_revision: u64,
        extent_revision: u64,
    ) -> Self {
        Self {
            range,
            items_revision,
            extent_revision,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VirtualScrollAnchor {
    key: crate::ItemKey,
    local_offset: Px,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VirtualPlacementSeed {
    viewport: Px,
    offset: Px,
    anchor: Option<VirtualScrollAnchor>,
    command_watermark: VirtualListScrollCommandId,
    last_consumed_command_id: Option<VirtualListScrollCommandId>,
}

/// Code-free handoff from one current publication into the next normal View render.
///
/// The seed never retains row construction code or tree nodes. Extent and range reuse require the
/// exact source environment; binding-compatible receiver state survives environment changes.
#[derive(Debug, Clone)]
pub(crate) struct VirtualWindowRenderSeed {
    binding: VirtualListBinding,
    environment: Option<EnvironmentCacheKey>,
    items_revision: u64,
    item_count: usize,
    keys: Arc<[crate::ItemKey]>,
    keep_alive_budget: usize,
    geometry: VirtualWindowGeometry,
    extent: VirtualExtentSnapshot,
    placement: VirtualPlacementSeed,
    requested_range: Option<SealedVirtualRange>,
}

impl VirtualWindowRenderSeed {
    pub(crate) fn with_environment(mut self, environment: Option<EnvironmentCacheKey>) -> Self {
        self.environment = environment;
        self
    }

    pub(crate) fn matches_environment(&self, environment: Option<EnvironmentCacheKey>) -> bool {
        self.environment == environment
    }

    pub(crate) fn matches_binding(
        &self,
        element: crate::GlobalElementId,
        placement: ViewPlacementId,
    ) -> bool {
        self.binding.element == element && self.binding.placement == placement
    }

    pub(crate) fn matches_extent_spec(
        &self,
        element: crate::GlobalElementId,
        placement: ViewPlacementId,
        options: &crate::element::VirtualListOptions,
        key_cache: VirtualListKeyCacheMode,
    ) -> bool {
        self.matches_binding(element, placement)
            && self.geometry.axis == options.axis
            && self.geometry.measure_mode == options.measure_mode
            && self.geometry.key_cache == key_cache
            && self.geometry.estimate_row_height == options.estimate_row_height
            && self.geometry.gap == options.gap
            && self.geometry.scroll_margin == options.scroll_margin
    }

    pub(crate) fn matches_spec(
        &self,
        element: crate::GlobalElementId,
        placement: ViewPlacementId,
        item_count: usize,
        options: &crate::element::VirtualListOptions,
        key_cache: VirtualListKeyCacheMode,
    ) -> bool {
        self.matches_extent_spec(element, placement, options, key_cache)
            && self.items_revision == options.items_revision
            && self.item_count == item_count
            && self.keep_alive_budget == options.keep_alive
            && self.geometry.requested_overscan == options.overscan
    }

    pub(crate) fn has_same_revision_key_mismatch(
        &self,
        element: crate::GlobalElementId,
        placement: ViewPlacementId,
        items_revision: u64,
        keys: &[crate::ItemKey],
    ) -> bool {
        self.binding.element == element
            && self.binding.placement == placement
            && self.items_revision == items_revision
            && self.keys.as_ref() != keys
    }

    pub(crate) fn adopt_receiver_state(&self, state: &mut VirtualListState) -> bool {
        state.adopt_scroll_receiver_seed(self.placement)
    }

    pub(crate) fn adopt_viewport_hint(&self, state: &mut VirtualListState) {
        state.adopt_placement_geometry_seed(self.geometry.axis, self.placement);
    }

    pub(crate) fn adopt_extent_and_placement_state(&self, state: &mut VirtualListState) -> bool {
        if !state.adopt_extent_snapshot(&self.extent) {
            return false;
        }
        self.adopt_viewport_hint(state);
        true
    }

    pub(crate) fn matches_preserved_state(&self, state: &VirtualListState) -> bool {
        state.items_revision == self.items_revision
            && state.key_cache == self.geometry.key_cache
            && state.metrics.mode() == self.geometry.measure_mode
            && state.metrics.count() == self.item_count
            && state.metrics.estimate() == self.geometry.estimate_row_height
            && state.metrics.gap() == self.geometry.gap
            && state.metrics.scroll_margin() == self.geometry.scroll_margin
            && state.metrics.extent_revision() == self.extent.extent_revision()
            && state.placement_seed(self.geometry.axis, self.keys.as_ref()) == Some(self.placement)
    }

    pub(crate) fn compatible_range(
        &self,
        element: crate::GlobalElementId,
        placement: ViewPlacementId,
        item_count: usize,
        options: &crate::element::VirtualListOptions,
        key_cache: VirtualListKeyCacheMode,
        extent_revision: u64,
    ) -> Option<VirtualRange> {
        if !self.matches_spec(element, placement, item_count, options, key_cache)
            || self.extent.extent_revision() != extent_revision
        {
            return None;
        }

        self.requested_range
            .filter(|sealed| {
                sealed.items_revision == options.items_revision
                    && sealed.extent_revision == extent_revision
            })
            .map(|sealed| sealed.range)
            .filter(|range| {
                range.count == item_count
                    && range.count > 0
                    && range.start_index <= range.end_index
                    && range.end_index < range.count
                    && range.overscan <= options.overscan
            })
    }

    pub(crate) fn anchor_offset_after_reconfigure(
        &self,
        element: crate::GlobalElementId,
        placement: ViewPlacementId,
        item_count: usize,
        options: &crate::element::VirtualListOptions,
        key_cache: VirtualListKeyCacheMode,
        current_metrics: &VirtualListMetrics,
    ) -> Option<Option<Px>> {
        if !self.matches_extent_spec(element, placement, options, key_cache)
            || (self.items_revision == options.items_revision && self.item_count == item_count)
            || item_count == 0
            || current_metrics.count() != item_count
        {
            return None;
        }

        if key_cache != VirtualListKeyCacheMode::AllKeys
            || self.extent.key_cache != VirtualListKeyCacheMode::AllKeys
        {
            return Some(None);
        }

        let Some(anchor) = self.placement.anchor else {
            return Some(None);
        };
        let Some(index) = current_metrics.cached_index(anchor.key) else {
            return Some(None);
        };
        let desired = Px(current_metrics.offset_for_index(index).0 + anchor.local_offset.0);
        Some(Some(
            current_metrics.clamp_offset(desired, self.placement.viewport),
        ))
    }
}

fn requested_membership_bounds(
    item_count: usize,
    requested: Option<VirtualRange>,
) -> Option<(usize, usize)> {
    let requested = requested?;
    if requested.count != item_count
        || requested.count == 0
        || requested.start_index > requested.end_index
        || requested.end_index >= requested.count
    {
        return None;
    }
    Some((
        requested.start_index.saturating_sub(requested.overscan),
        requested
            .end_index
            .saturating_add(requested.overscan)
            .min(requested.count.saturating_sub(1)),
    ))
}

fn membership_index_lookups(item_count: usize, requested: Option<VirtualRange>) -> usize {
    requested_membership_bounds(item_count, requested).map_or(0, |(start, end)| {
        end.saturating_sub(start).saturating_add(1)
    })
}

fn membership_covers(
    item_count: usize,
    active: &[VirtualRowMembership],
    requested: Option<VirtualRange>,
) -> bool {
    let Some(requested) = requested else {
        return true;
    };
    let Some((start, end)) = requested_membership_bounds(item_count, Some(requested)) else {
        return false;
    };

    (start..=end).all(|index| {
        active
            .binary_search_by_key(&index, |membership| membership.index)
            .is_ok()
    })
}

fn has_exact_rendered_membership(
    item_count: usize,
    keys: &[crate::ItemKey],
    pinned_indices: &[usize],
    geometry: VirtualWindowGeometry,
    active: &[VirtualRowMembership],
) -> bool {
    if keys.len() != item_count
        || pinned_indices.windows(2).any(|pair| pair[0] >= pair[1])
        || pinned_indices
            .last()
            .is_some_and(|index| *index >= item_count)
        || active.windows(2).any(|pair| pair[0].index >= pair[1].index)
    {
        return false;
    }

    let rendered_bounds = match geometry.rendered_range {
        Some(rendered_range) => {
            let Some(bounds) = requested_membership_bounds(item_count, Some(rendered_range)) else {
                return false;
            };
            Some(bounds)
        }
        None => None,
    };
    let in_rendered_window =
        |index: usize| rendered_bounds.is_some_and(|(start, end)| start <= index && index <= end);
    let expected_len = rendered_bounds.map_or(0, |(start, end)| {
        end.saturating_sub(start).saturating_add(1)
    }) + pinned_indices
        .iter()
        .filter(|index| !in_rendered_window(**index))
        .count();
    if active.len() != expected_len {
        return false;
    }

    active.iter().all(|membership| {
        membership.index < item_count
            && keys.get(membership.index) == Some(&membership.key)
            && (in_rendered_window(membership.index)
                || pinned_indices.binary_search(&membership.index).is_ok())
    }) && rendered_bounds.is_none_or(|(start, end)| {
        (start..=end).all(|index| {
            active
                .binary_search_by_key(&index, |membership| membership.index)
                .is_ok()
        })
    }) && pinned_indices.iter().all(|index| {
        active
            .binary_search_by_key(index, |membership| membership.index)
            .is_ok()
    })
}

impl VirtualWindowSnapshot {
    pub(crate) fn membership_index_lookups(&self, requested: Option<VirtualRange>) -> usize {
        membership_index_lookups(self.item_count, requested)
    }

    pub(crate) fn membership_covers(&self, requested: Option<VirtualRange>) -> bool {
        membership_covers(self.item_count, self.active.as_ref(), requested)
    }

    #[cfg(test)]
    pub(crate) fn render_seed(
        &self,
        requested_range: Option<SealedVirtualRange>,
        extent: VirtualExtentSnapshot,
        placement: VirtualPlacementSeed,
    ) -> VirtualWindowRenderSeed {
        render_seed(
            self.binding,
            self.items_revision,
            self.item_count,
            Arc::clone(&self.keys),
            self.keep_alive_budget,
            self.geometry,
            requested_range,
            extent,
            placement,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn render_seed(
    binding: VirtualListBinding,
    items_revision: u64,
    item_count: usize,
    keys: Arc<[crate::ItemKey]>,
    keep_alive_budget: usize,
    geometry: VirtualWindowGeometry,
    requested_range: Option<SealedVirtualRange>,
    extent: VirtualExtentSnapshot,
    placement: VirtualPlacementSeed,
) -> VirtualWindowRenderSeed {
    debug_assert!(extent.retained_product_is_code_free());
    let requested_range = requested_range
        .filter(|sealed| {
            let range = sealed.range;
            sealed.items_revision == items_revision
                && range.count == item_count
                && range.count > 0
                && range.start_index <= range.end_index
                && range.end_index < range.count
                && range.overscan <= geometry.requested_overscan
        })
        .or_else(|| {
            (geometry.extent_revision == extent.extent_revision()).then(|| {
                geometry.rendered_range.map(|range| {
                    SealedVirtualRange::new(range, items_revision, geometry.extent_revision)
                })
            })?
        });
    VirtualWindowRenderSeed {
        binding,
        environment: None,
        items_revision,
        item_count,
        keys,
        keep_alive_budget,
        geometry,
        extent,
        placement,
        requested_range,
    }
}

impl VirtualWindowProduct {
    pub(crate) fn fork_for_publication(&self, publication: WindowPublicationId) -> Self {
        let mut binding = self.binding;
        binding.publication = publication;
        Self {
            binding,
            items_revision: self.items_revision,
            item_count: self.item_count,
            keys: Arc::clone(&self.keys),
            keep_alive_budget: self.keep_alive_budget,
            pinned_indices: Arc::clone(&self.pinned_indices),
            geometry: self.geometry,
            active: Arc::clone(&self.active),
            detached: Default::default(),
        }
    }

    pub(crate) fn snapshot(&self) -> VirtualWindowSnapshot {
        VirtualWindowSnapshot {
            binding: self.binding,
            items_revision: self.items_revision,
            item_count: self.item_count,
            keys: Arc::clone(&self.keys),
            keep_alive_budget: self.keep_alive_budget,
            pinned_indices: Arc::clone(&self.pinned_indices),
            geometry: self.geometry,
            active: Arc::clone(&self.active),
        }
    }

    pub(crate) fn render_seed(
        &self,
        requested_range: Option<SealedVirtualRange>,
        extent: VirtualExtentSnapshot,
        placement: VirtualPlacementSeed,
    ) -> VirtualWindowRenderSeed {
        render_seed(
            self.binding,
            self.items_revision,
            self.item_count,
            Arc::clone(&self.keys),
            self.keep_alive_budget,
            self.geometry,
            requested_range,
            extent,
            placement,
        )
    }

    #[cfg(test)]
    pub(crate) fn membership_covers(&self, requested: Option<VirtualRange>) -> bool {
        membership_covers(self.item_count, self.active.as_ref(), requested)
    }

    pub(crate) fn has_exact_rendered_membership(&self) -> bool {
        has_exact_rendered_membership(
            self.item_count,
            self.keys.as_ref(),
            self.pinned_indices.as_ref(),
            self.geometry,
            self.active.as_ref(),
        )
    }

    pub(crate) fn can_transfer_detached_rows_to(&self, next: &Self) -> bool {
        self.binding.element == next.binding.element
            && self.binding.placement == next.binding.placement
            && self.items_revision == next.items_revision
            && self.item_count == next.item_count
            && self.keys == next.keys
            && self.geometry.axis == next.geometry.axis
            && self.geometry.measure_mode == next.geometry.measure_mode
            && self.geometry.key_cache == next.geometry.key_cache
            && self.geometry.estimate_row_height == next.geometry.estimate_row_height
            && self.geometry.gap == next.geometry.gap
            && self.geometry.scroll_margin == next.geometry.scroll_margin
    }

    pub(crate) fn active_contains_exact(&self, membership: VirtualRowMembership) -> bool {
        self.active
            .binary_search_by_key(&membership.index, |candidate| candidate.index)
            .ok()
            .is_some_and(|index| self.active[index] == membership)
    }

    pub(crate) fn prepare_detached_capacity(&mut self, additional: usize) -> Result<(), ()> {
        self.detached.try_reserve_exact(additional)
    }

    pub(crate) fn detached_archive(&self) -> &DetachedVirtualRowArchive {
        &self.detached
    }

    pub(crate) fn detached_archive_mut(&mut self) -> &mut DetachedVirtualRowArchive {
        &mut self.detached
    }

    #[cfg(test)]
    pub(crate) fn detached_membership_for_test(
        &self,
    ) -> Vec<(crate::ItemKey, usize, crate::GlobalElementId)> {
        self.detached
            .iter()
            .map(|row| {
                let membership = row.membership();
                (membership.key, membership.index, membership.element)
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn detached_node_count_for_test(&self) -> usize {
        self.detached.retained_node_count_for_test()
    }

    #[cfg(test)]
    pub(crate) fn detached_rows_are_code_free_for_test(&self) -> bool {
        self.detached.retained_product_is_code_free()
    }

    #[cfg(test)]
    pub(crate) fn detached_measured_size_for_test(
        &self,
        membership: VirtualRowMembership,
    ) -> Option<fret_core::Size> {
        self.detached.measured_size_for_exact_for_test(membership)
    }

    #[cfg(test)]
    pub(crate) fn detached_measured_size_for_element_for_test(
        &self,
        membership: VirtualRowMembership,
        element: crate::GlobalElementId,
    ) -> Option<fret_core::Size> {
        self.detached
            .measured_size_for_element_for_exact_for_test(membership, element)
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            binding,
            items_revision: _,
            item_count: _,
            keys,
            keep_alive_budget: _,
            pinned_indices,
            geometry,
            active,
            detached,
        } = self;
        let _: &Arc<[crate::ItemKey]> = keys;
        let _: &Arc<[usize]> = pinned_indices;
        binding.retained_product_is_code_free()
            && geometry.retained_product_is_code_free()
            && active
                .iter()
                .all(VirtualRowMembership::retained_product_is_code_free)
            && detached.retained_product_is_code_free()
    }
}

pub(crate) struct ViewVirtualList<E, F> {
    callsite: &'static Location<'static>,
    keys: Arc<[crate::ItemKey]>,
    options: crate::element::VirtualListOptions,
    scroll_handle: crate::scroll::VirtualListScrollHandle,
    row: F,
    _element: PhantomData<fn() -> E>,
}

pub(crate) fn view_virtual_list<E, F>(
    callsite: &'static Location<'static>,
    keys: Arc<[crate::ItemKey]>,
    options: crate::element::VirtualListOptions,
    scroll_handle: crate::scroll::VirtualListScrollHandle,
    row: F,
) -> ViewVirtualList<E, F> {
    ViewVirtualList {
        callsite,
        keys,
        options,
        scroll_handle,
        row,
        _element: PhantomData,
    }
}

impl<E, F> IntoElement for ViewVirtualList<E, F>
where
    E: IntoElement,
    F: FnMut(usize, crate::ItemKey) -> E,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<E, F> Element for ViewVirtualList<E, F>
where
    E: IntoElement,
    F: FnMut(usize, crate::ItemKey) -> E,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let Self {
            callsite,
            keys,
            options,
            scroll_handle,
            row,
            _element: _,
        } = self;
        cx.lower_virtual_list(callsite, keys, options, scroll_handle, row, output);
    }
}

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    static VIRTUAL_LIST_LAYOUT_IN_CALLS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn debug_reset_virtual_list_layout_in_calls() {
    VIRTUAL_LIST_LAYOUT_IN_CALLS.with(|calls| calls.set(0));
}

#[cfg(test)]
pub(crate) fn debug_record_virtual_list_layout_in_call() {
    VIRTUAL_LIST_LAYOUT_IN_CALLS.with(|calls| calls.set(calls.get().saturating_add(1)));
}

#[cfg(test)]
pub(crate) fn debug_virtual_list_layout_in_calls() -> usize {
    VIRTUAL_LIST_LAYOUT_IN_CALLS.with(Cell::get)
}

const VIRTUALIZER_PX_SCALE: f32 = 64.0;
pub(crate) const INITIAL_VIEWPORT_OVERSCAN_CATCHUP_STEP: usize = 3;

fn px_to_units_u32(px: Px) -> u32 {
    let scaled = (px.0.max(0.0) * VIRTUALIZER_PX_SCALE).round();
    scaled.clamp(0.0, u32::MAX as f32) as u32
}

fn px_to_units_u64(px: Px) -> u64 {
    let scaled = (px.0.max(0.0) * VIRTUALIZER_PX_SCALE).round();
    scaled.clamp(0.0, u64::MAX as f32) as u64
}

fn units_u32_to_px(units: u32) -> Px {
    Px(units as f32 / VIRTUALIZER_PX_SCALE)
}

fn units_u64_to_px(units: u64) -> Px {
    Px(units as f32 / VIRTUALIZER_PX_SCALE)
}

fn normalized_metrics_config(estimate: Px, gap: Px, scroll_margin: Px) -> (Px, Px, Px) {
    (
        Px(estimate.0.max(0.0)),
        Px(gap.0.max(0.0)),
        Px(scroll_margin.0.max(0.0)),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualItem {
    pub key: crate::ItemKey,
    pub index: usize,
    pub start: Px,
    pub end: Px,
    pub size: Px,
}

impl VirtualItem {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            key: _,
            index: _,
            start: _,
            end: _,
            size: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualRange {
    pub start_index: usize,
    pub end_index: usize,
    pub overscan: usize,
    pub count: usize,
}

pub fn default_range_extractor(range: VirtualRange) -> Vec<usize> {
    if range.count == 0 {
        return Vec::new();
    }
    let start = range.start_index.saturating_sub(range.overscan);
    let end = (range.end_index + range.overscan).min(range.count.saturating_sub(1));

    (start..=end).collect()
}

pub(crate) fn shift_virtual_range_minimally(
    rendered: VirtualRange,
    visible: VirtualRange,
) -> VirtualRange {
    let overscan = rendered.overscan;
    let count = rendered.count;
    if count == 0 {
        return rendered;
    }

    let inner_len = rendered.end_index.saturating_sub(rendered.start_index);
    let rendered_outer_start = rendered.start_index.saturating_sub(overscan);
    let rendered_outer_end = (rendered.end_index + overscan).min(count.saturating_sub(1));

    let mut start = rendered.start_index;
    let mut end = rendered.end_index;

    if visible.start_index < rendered_outer_start {
        start = visible.start_index.saturating_add(overscan);
        end = start.saturating_add(inner_len);
    } else if visible.end_index > rendered_outer_end {
        end = visible.end_index.saturating_sub(overscan);
        start = end.saturating_sub(inner_len);
    }

    if end >= count {
        end = count.saturating_sub(1);
        start = end.saturating_sub(inner_len);
    }
    if start >= count {
        start = count.saturating_sub(1);
    }
    if start > end {
        end = start;
    }

    VirtualRange {
        start_index: start,
        end_index: end,
        overscan,
        count,
    }
}

pub(crate) fn prefetch_virtual_range_step(
    rendered: VirtualRange,
    visible: VirtualRange,
    prefetch_margin: usize,
    prefetch_step: usize,
    prefer_forward: Option<bool>,
) -> Option<VirtualRange> {
    let overscan = rendered.overscan;
    let count = rendered.count;
    if count == 0 || overscan == 0 || prefetch_step == 0 {
        return None;
    }

    let inner_len = rendered.end_index.saturating_sub(rendered.start_index);
    let rendered_outer_start = rendered.start_index.saturating_sub(overscan);
    let rendered_outer_end = (rendered.end_index + overscan).min(count.saturating_sub(1));

    // Prefetch is only valid if the visible range is still covered by the currently-rendered
    // prefetch window. Escapes are handled by `shift_virtual_range_minimally`.
    if visible.start_index < rendered_outer_start || visible.end_index > rendered_outer_end {
        return None;
    }

    let near_start = visible.start_index <= rendered_outer_start.saturating_add(prefetch_margin);
    let near_end = visible.end_index >= rendered_outer_end.saturating_sub(prefetch_margin);
    if !near_start && !near_end {
        return None;
    }

    let want_forward = if near_end && !near_start {
        true
    } else if near_start && !near_end {
        false
    } else {
        // Both sides are "near" (small windows, small overscan, or being close to the list start/end).
        // Prefer the caller's scroll direction hint to avoid prefetch oscillation during slow scroll.
        // If we don't have a direction hint, skip prefetch (the caller can fall back to escape logic).
        prefer_forward?
    };

    let mut start = rendered.start_index;

    let delta = if want_forward {
        // Ensure the forward shift does not exclude the visible start from the new expanded window.
        let max_delta = visible
            .start_index
            .saturating_add(overscan)
            .saturating_sub(rendered.start_index);
        prefetch_step.min(max_delta)
    } else {
        // Ensure the backward shift does not exclude the visible end from the new expanded window.
        let max_delta = rendered
            .end_index
            .saturating_add(overscan)
            .saturating_sub(visible.end_index);
        prefetch_step.min(max_delta)
    };

    if delta == 0 {
        return None;
    }

    if want_forward {
        start = start.saturating_add(delta);
    } else {
        start = start.saturating_sub(delta);
    }

    // Keep the inner length stable across prefetch shifts (especially when saturating at 0).
    let mut end = start.saturating_add(inner_len);

    if end >= count {
        end = count.saturating_sub(1);
        start = end.saturating_sub(inner_len);
    }
    if start >= count {
        start = count.saturating_sub(1);
    }
    if start > end {
        end = start;
    }

    let next = VirtualRange {
        start_index: start,
        end_index: end,
        overscan,
        count,
    };
    (next != rendered).then_some(next)
}

pub(crate) fn visible_item_index_span(items: &[VirtualItem]) -> Option<(usize, usize)> {
    let first = items.first()?.index;
    let mut prev = first;
    for item in items.iter().skip(1) {
        if item.index <= prev {
            return None;
        }
        prev = item.index;
    }
    Some((first, prev))
}

pub(crate) fn expanded_range_index_span(range: VirtualRange) -> Option<(usize, usize)> {
    if range.count == 0 {
        return None;
    }
    let start = range.start_index.saturating_sub(range.overscan);
    let end = (range.end_index + range.overscan).min(range.count.saturating_sub(1));
    Some((start, end))
}

pub(crate) fn virtual_list_needs_visible_range_refresh(
    mounted_items: &[VirtualItem],
    desired_range: VirtualRange,
) -> bool {
    let Some((desired_start, desired_end)) = expanded_range_index_span(desired_range) else {
        return false;
    };
    if mounted_items.is_empty() {
        return true;
    }
    let Some((mounted_start, mounted_end)) = visible_item_index_span(mounted_items) else {
        return true;
    };
    desired_start < mounted_start || desired_end > mounted_end
}

pub(crate) fn overscan_for_items_change(
    measure_mode: VirtualListMeasureMode,
    key_cache: VirtualListKeyCacheMode,
    prev_items_revision: u64,
    prev_items_len: usize,
    next_items_revision: u64,
    next_items_len: usize,
    requested_overscan: usize,
) -> usize {
    let inputs_changed =
        prev_items_revision != next_items_revision || prev_items_len != next_items_len;
    let should_defer_overscan = matches!(
        (measure_mode, key_cache),
        (VirtualListMeasureMode::Measured, _)
            | (
                VirtualListMeasureMode::Fixed | VirtualListMeasureMode::Known,
                VirtualListKeyCacheMode::VisibleOnly,
            )
    );

    if requested_overscan > 0 && inputs_changed && should_defer_overscan {
        0
    } else {
        requested_overscan
    }
}

#[derive(Debug, Clone)]
pub struct VirtualListMetrics {
    estimate: Px,
    gap: Px,
    scroll_margin: Px,
    mode: VirtualListMeasureMode,
    inner: Arc<IndexedMeasurements>,
    measured_cross_extent_units: u32,
    fixed: FixedMetrics,
    extent_revision: u64,
}

#[derive(Debug, Clone, Copy)]
struct FixedMetrics {
    count: usize,
    estimate_units: u32,
    gap_units: u32,
    padding_start_units: u32,
}

impl Default for VirtualListMetrics {
    fn default() -> Self {
        Self {
            estimate: Px(0.0),
            gap: Px(0.0),
            scroll_margin: Px(0.0),
            mode: VirtualListMeasureMode::Measured,
            inner: Arc::new(IndexedMeasurements::default()),
            measured_cross_extent_units: 0,
            fixed: FixedMetrics {
                count: 0,
                estimate_units: 0,
                gap_units: 0,
                padding_start_units: 0,
            },
            extent_revision: 0,
        }
    }
}

impl VirtualListMetrics {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            estimate: _,
            gap: _,
            scroll_margin: _,
            mode: _,
            inner,
            measured_cross_extent_units: _,
            fixed,
            extent_revision: _,
        } = self;
        inner.retained_product_is_code_free() && fixed.retained_product_is_code_free()
    }

    fn advance_extent_revision(&mut self) {
        self.extent_revision = self.extent_revision.wrapping_add(1);
    }

    pub(crate) fn extent_revision(&self) -> u64 {
        self.extent_revision
    }

    pub fn ensure_with_mode(
        &mut self,
        mode: VirtualListMeasureMode,
        len: usize,
        estimate: Px,
        gap: Px,
        scroll_margin: Px,
    ) {
        match mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => {
                self.ensure_indexed(mode, len, estimate, gap, scroll_margin)
            }
            VirtualListMeasureMode::Fixed => self.ensure_fixed(len, estimate, gap, scroll_margin),
        }
    }

    pub fn ensure(&mut self, len: usize, estimate: Px, gap: Px, scroll_margin: Px) {
        self.ensure_indexed(
            VirtualListMeasureMode::Measured,
            len,
            estimate,
            gap,
            scroll_margin,
        );
    }

    fn ensure_fixed(&mut self, len: usize, estimate: Px, gap: Px, scroll_margin: Px) {
        let (estimate, gap, scroll_margin) =
            normalized_metrics_config(estimate, gap, scroll_margin);

        if self.mode == VirtualListMeasureMode::Fixed
            && self.fixed.count == len
            && self.estimate == estimate
            && self.gap == gap
            && self.scroll_margin == scroll_margin
        {
            return;
        }

        self.mode = VirtualListMeasureMode::Fixed;
        self.estimate = estimate;
        self.gap = gap;
        self.scroll_margin = scroll_margin;

        self.fixed = FixedMetrics {
            count: len,
            estimate_units: px_to_units_u32(estimate),
            gap_units: px_to_units_u32(gap),
            padding_start_units: px_to_units_u32(scroll_margin),
        };
        self.advance_extent_revision();
    }

    fn ensure_indexed(
        &mut self,
        mode: VirtualListMeasureMode,
        len: usize,
        estimate: Px,
        gap: Px,
        scroll_margin: Px,
    ) {
        debug_assert!(mode != VirtualListMeasureMode::Fixed);
        let retain_keyed_measurements = mode != VirtualListMeasureMode::Measured
            || self.mode == VirtualListMeasureMode::Measured;
        let (estimate, gap, scroll_margin) =
            normalized_metrics_config(estimate, gap, scroll_margin);
        if self.mode == mode
            && self.inner.count() == len
            && self.estimate == estimate
            && self.gap == gap
            && self.scroll_margin == scroll_margin
        {
            return;
        }

        self.mode = mode;
        self.estimate = estimate;
        self.gap = gap;
        self.scroll_margin = scroll_margin;

        Arc::make_mut(&mut self.inner).configure(
            len,
            px_to_units_u32(estimate),
            px_to_units_u32(gap),
            px_to_units_u32(scroll_margin),
            retain_keyed_measurements,
        );
        self.advance_extent_revision();
    }

    pub fn sync_keys(&mut self, keys: &[crate::ItemKey], _items_revision: u64) {
        if self.inner.keys_match(keys) {
            return;
        }
        if self.mode == VirtualListMeasureMode::Fixed {
            Arc::make_mut(&mut self.inner).replace_keys_without_index(keys.iter().copied());
        } else {
            Arc::make_mut(&mut self.inner).sync_keys(keys);
        }
        self.advance_extent_revision();
    }

    pub(crate) fn reconfigure_key_cache(
        &mut self,
        mode: VirtualListMeasureMode,
        len: usize,
        estimate: Px,
        gap: Px,
        scroll_margin: Px,
        key_cache: VirtualListKeyCacheMode,
        key_at: impl FnMut(usize) -> crate::ItemKey,
    ) {
        let retain_keyed_measurements = mode != VirtualListMeasureMode::Measured
            || self.mode == VirtualListMeasureMode::Measured;
        let (estimate, gap, scroll_margin) =
            normalized_metrics_config(estimate, gap, scroll_margin);
        self.mode = mode;
        self.estimate = estimate;
        self.gap = gap;
        self.scroll_margin = scroll_margin;

        let keys = (key_cache == VirtualListKeyCacheMode::AllKeys)
            .then_some(0..len)
            .into_iter()
            .flatten()
            .map(key_at);
        if mode == VirtualListMeasureMode::Fixed {
            self.fixed = FixedMetrics {
                count: len,
                estimate_units: px_to_units_u32(estimate),
                gap_units: px_to_units_u32(gap),
                padding_start_units: px_to_units_u32(scroll_margin),
            };
            Arc::make_mut(&mut self.inner).replace_keys_without_index(keys);
        } else {
            Arc::make_mut(&mut self.inner).configure_with_keys(
                len,
                px_to_units_u32(estimate),
                px_to_units_u32(gap),
                px_to_units_u32(scroll_margin),
                retain_keyed_measurements,
                keys,
            );
        }
        self.advance_extent_revision();
    }

    pub(crate) fn reconfigure_known_key_cache(
        &mut self,
        len: usize,
        estimate: Px,
        gap: Px,
        scroll_margin: Px,
        key_cache: VirtualListKeyCacheMode,
        mut key_at: impl FnMut(usize) -> crate::ItemKey,
        mut height_at: impl FnMut(usize) -> Px,
    ) {
        let (estimate, gap, scroll_margin) =
            normalized_metrics_config(estimate, gap, scroll_margin);
        self.mode = VirtualListMeasureMode::Known;
        self.estimate = estimate;
        self.gap = gap;
        self.scroll_margin = scroll_margin;
        Arc::make_mut(&mut self.inner).configure_with_keyed_measurements(
            len,
            px_to_units_u32(estimate),
            px_to_units_u32(gap),
            px_to_units_u32(scroll_margin),
            |index| (key_cache == VirtualListKeyCacheMode::AllKeys).then(|| key_at(index)),
            |index| px_to_units_u32(height_at(index)),
        );
        self.advance_extent_revision();
    }

    pub(crate) fn cached_key(&self, index: usize) -> Option<crate::ItemKey> {
        self.inner.cached_key(index)
    }

    pub(crate) fn cached_index(&self, key: crate::ItemKey) -> Option<usize> {
        self.inner.cached_index(key)
    }

    pub(crate) fn mode(&self) -> VirtualListMeasureMode {
        self.mode
    }

    pub(crate) fn count(&self) -> usize {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => self.inner.count(),
            VirtualListMeasureMode::Fixed => self.fixed.count,
        }
    }

    pub fn total_height(&self) -> Px {
        match self.mode {
            VirtualListMeasureMode::Measured => units_u64_to_px(self.inner.total_size()),
            VirtualListMeasureMode::Known => units_u64_to_px(self.inner.total_size()),
            VirtualListMeasureMode::Fixed => {
                let count = self.fixed.count as u64;
                if count == 0 {
                    return Px(0.0);
                }

                let estimate = self.fixed.estimate_units as u64;
                let gap = self.fixed.gap_units as u64;
                let padding_start = self.fixed.padding_start_units as u64;

                let gaps = count.saturating_sub(1);
                let total_units = padding_start
                    .saturating_add(count.saturating_mul(estimate))
                    .saturating_add(gaps.saturating_mul(gap));
                units_u64_to_px(total_units)
            }
        }
    }

    pub fn virtual_item(&self, index: usize, key: crate::ItemKey) -> VirtualItem {
        let start = self.offset_for_index(index);
        let size = self.height_at(index);
        let end = Px((start.0 + size.0).max(0.0));
        VirtualItem {
            key,
            index,
            start,
            end,
            size,
        }
    }

    pub fn estimate(&self) -> Px {
        self.estimate
    }

    pub fn gap(&self) -> Px {
        self.gap
    }

    pub fn scroll_margin(&self) -> Px {
        self.scroll_margin
    }

    pub fn is_measured(&self, index: usize) -> bool {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => {
                if index >= self.inner.count() {
                    return false;
                }
                self.inner.is_measured(index)
            }
            VirtualListMeasureMode::Fixed => index < self.fixed.count,
        }
    }

    pub fn reset_measured_cache_if_cross_extent_changed(&mut self, cross_extent: Px) -> bool {
        if self.mode != VirtualListMeasureMode::Measured {
            return false;
        }

        let units = px_to_units_u32(Px(cross_extent.0.max(0.0)));
        if self.measured_cross_extent_units == units {
            return false;
        }

        self.measured_cross_extent_units = units;
        Arc::make_mut(&mut self.inner).reset_measurements();
        self.advance_extent_revision();
        true
    }

    pub fn height_at(&self, index: usize) -> Px {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => self
                .inner
                .item_size(index)
                .map(units_u32_to_px)
                .unwrap_or(Px(0.0)),
            VirtualListMeasureMode::Fixed => {
                if index >= self.fixed.count {
                    return Px(0.0);
                }
                units_u32_to_px(self.fixed.estimate_units)
            }
        }
    }

    pub fn offset_for_index(&self, index: usize) -> Px {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => {
                if index >= self.inner.count() {
                    return self.total_height();
                }
                self.inner
                    .item_start(index)
                    .map(units_u64_to_px)
                    .unwrap_or(Px(0.0))
            }
            VirtualListMeasureMode::Fixed => {
                if index >= self.fixed.count {
                    return self.total_height();
                }

                let stride =
                    (self.fixed.estimate_units as u64).saturating_add(self.fixed.gap_units as u64);
                let start_units = (self.fixed.padding_start_units as u64)
                    .saturating_add((index as u64).saturating_mul(stride));
                units_u64_to_px(start_units)
            }
        }
    }

    pub fn end_for_index(&self, index: usize) -> Px {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => {
                if index >= self.inner.count() {
                    return self.total_height();
                }
                self.inner
                    .item_end(index)
                    .map(units_u64_to_px)
                    .unwrap_or(Px(0.0))
            }
            VirtualListMeasureMode::Fixed => {
                if index >= self.fixed.count {
                    return self.total_height();
                }
                let start = px_to_units_u64(self.offset_for_index(index));
                let end = start.saturating_add(self.fixed.estimate_units as u64);
                units_u64_to_px(end)
            }
        }
    }

    pub fn index_for_offset(&self, offset: Px) -> usize {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => {
                if self.inner.count() == 0 {
                    return 0;
                }
                if offset.0 >= self.total_height().0 {
                    return self.inner.count();
                }
                self.inner
                    .index_at_offset(px_to_units_u64(offset))
                    .unwrap_or(0)
            }
            VirtualListMeasureMode::Fixed => {
                let count = self.fixed.count;
                if count == 0 {
                    return 0;
                }
                if offset.0 >= self.total_height().0 {
                    return count;
                }

                let offset_units = px_to_units_u64(offset);
                let padding_start = self.fixed.padding_start_units as u64;
                if offset_units <= padding_start {
                    return 0;
                }
                let stride =
                    (self.fixed.estimate_units as u64).saturating_add(self.fixed.gap_units as u64);
                if stride == 0 {
                    return 0;
                }

                let adjusted = offset_units.saturating_sub(padding_start);
                let idx = adjusted / stride;
                (idx as usize).min(count)
            }
        }
    }

    pub fn end_index_for_offset(&self, offset: Px) -> usize {
        match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => {
                if self.inner.count() == 0 {
                    return 0;
                }
                let idx = self.index_for_offset(offset);
                if idx >= self.inner.count() {
                    return self.inner.count();
                }
                let start = self.offset_for_index(idx).0;
                if start < offset.0 {
                    idx.saturating_add(1).min(self.inner.count())
                } else {
                    idx
                }
            }
            VirtualListMeasureMode::Fixed => {
                let count = self.fixed.count;
                if count == 0 {
                    return 0;
                }
                let idx = self.index_for_offset(offset);
                if idx >= count {
                    return count;
                }
                let start = self.offset_for_index(idx).0;
                if start < offset.0 {
                    idx.saturating_add(1).min(count)
                } else {
                    idx
                }
            }
        }
    }

    pub fn set_measured_height(&mut self, index: usize, height: Px) -> bool {
        if self.mode == VirtualListMeasureMode::Fixed {
            return false;
        }

        let Some(old_units) = self.inner.item_size(index) else {
            return false;
        };

        let height = Px(height.0.max(0.0));
        let height_units = px_to_units_u32(height);
        let changed = old_units != height_units;
        if !changed && self.inner.is_measured(index) {
            return false;
        }

        Arc::make_mut(&mut self.inner).measure(index, height_units);
        self.advance_extent_revision();
        true
    }

    pub fn clamp_offset(&self, mut offset_y: Px, viewport_h: Px) -> Px {
        let viewport_h = Px(viewport_h.0.max(0.0));
        let total = px_to_units_u64(self.total_height());
        let max_offset_units = total.saturating_sub(px_to_units_u64(viewport_h));
        let max_offset = units_u64_to_px(max_offset_units);
        offset_y = Px(offset_y.0.max(0.0));
        Px(offset_y.0.min(max_offset.0))
    }

    /// Computes the visible item range for a vertical viewport.
    ///
    /// `offset_y` is the current scroll offset, clamped by the caller as needed.
    ///
    /// Returns a [`VirtualRange`] with **inclusive** indices (`start_index..=end_index`).
    pub fn visible_range(
        &self,
        offset_y: Px,
        viewport_h: Px,
        overscan: usize,
    ) -> Option<VirtualRange> {
        let viewport_h = Px(viewport_h.0.max(0.0));
        let count = match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => self.inner.count(),
            VirtualListMeasureMode::Fixed => self.fixed.count,
        };
        if viewport_h.0 <= 0.0 || count == 0 {
            return None;
        }

        let start = self.index_for_offset(offset_y);
        if start >= count {
            return None;
        }
        let end_exclusive = self.end_index_for_offset(Px(offset_y.0 + viewport_h.0));
        let end = end_exclusive.saturating_sub(1).min(count.saturating_sub(1));

        Some(VirtualRange {
            start_index: start,
            end_index: end,
            overscan,
            count,
        })
    }

    pub fn scroll_offset_for_item(
        &self,
        index: usize,
        viewport_h: Px,
        current_offset_y: Px,
        strategy: ScrollStrategy,
    ) -> Px {
        let viewport_h = Px(viewport_h.0.max(0.0));
        if viewport_h.0 <= 0.0 {
            return current_offset_y;
        }

        let count = match self.mode {
            VirtualListMeasureMode::Measured | VirtualListMeasureMode::Known => self.inner.count(),
            VirtualListMeasureMode::Fixed => self.fixed.count,
        };
        if count == 0 {
            return current_offset_y;
        }
        let index = index.min(count.saturating_sub(1));

        let item_top = self.offset_for_index(index);
        let item_bottom = self.end_for_index(index);

        let view_top = current_offset_y;
        let view_bottom = Px(current_offset_y.0 + viewport_h.0);

        match strategy {
            ScrollStrategy::Start => item_top,
            ScrollStrategy::End => Px(item_bottom.0 - viewport_h.0),
            ScrollStrategy::Center => {
                let item_center = 0.5 * (item_top.0 + item_bottom.0);
                Px(item_center - 0.5 * viewport_h.0)
            }
            ScrollStrategy::Nearest => {
                if item_top.0 < view_top.0 {
                    item_top
                } else if item_bottom.0 > view_bottom.0 {
                    Px(item_bottom.0 - viewport_h.0)
                } else {
                    current_offset_y
                }
            }
        }
    }

    pub fn rebuild_from_heights(
        &mut self,
        heights: Vec<Px>,
        measured: Vec<bool>,
        estimate: Px,
        gap: Px,
        scroll_margin: Px,
    ) {
        let len = heights.len();
        let (estimate, gap, scroll_margin) =
            normalized_metrics_config(estimate, gap, scroll_margin);
        self.mode = VirtualListMeasureMode::Measured;
        self.estimate = estimate;
        self.gap = gap;
        self.scroll_margin = scroll_margin;
        Arc::make_mut(&mut self.inner).configure_with_measurements(
            len,
            px_to_units_u32(estimate),
            px_to_units_u32(gap),
            px_to_units_u32(scroll_margin),
            heights.into_iter().enumerate().map(|(index, height)| {
                measured
                    .get(index)
                    .copied()
                    .unwrap_or(false)
                    .then(|| px_to_units_u32(height))
            }),
        );
        self.advance_extent_revision();
    }

    pub fn rebuild_from_known_heights(
        &mut self,
        heights: Vec<Px>,
        estimate: Px,
        gap: Px,
        scroll_margin: Px,
    ) {
        let len = heights.len();
        let (estimate, gap, scroll_margin) =
            normalized_metrics_config(estimate, gap, scroll_margin);
        self.mode = VirtualListMeasureMode::Known;
        self.estimate = estimate;
        self.gap = gap;
        self.scroll_margin = scroll_margin;
        Arc::make_mut(&mut self.inner).configure_with_measurements(
            len,
            px_to_units_u32(estimate),
            px_to_units_u32(gap),
            px_to_units_u32(scroll_margin),
            heights
                .into_iter()
                .map(|height| Some(px_to_units_u32(height))),
        );
        self.advance_extent_revision();
    }
}

impl FixedMetrics {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            count: _,
            estimate_units: _,
            gap_units: _,
            padding_start_units: _,
        } = self;
        true
    }
}

#[cfg(test)]
thread_local! {
    static VIRTUAL_LIST_ITEM_MEASURE_CALLS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn debug_record_virtual_list_item_measure() {
    VIRTUAL_LIST_ITEM_MEASURE_CALLS.with(|calls| {
        calls.set(calls.get().saturating_add(1));
    });
}

#[cfg(test)]
pub(crate) fn debug_take_virtual_list_item_measures() -> usize {
    VIRTUAL_LIST_ITEM_MEASURE_CALLS.with(|calls| {
        let value = calls.get();
        calls.set(0);
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_items(indices: &[usize]) -> Vec<VirtualItem> {
        indices
            .iter()
            .copied()
            .map(|index| VirtualItem {
                key: index as crate::ItemKey,
                index,
                start: Px(0.0),
                end: Px(0.0),
                size: Px(0.0),
            })
            .collect()
    }

    #[test]
    fn virtual_list_needs_visible_range_refresh_when_span_exceeded() {
        let mounted = dummy_items(&[0, 1, 2, 3, 4]);
        let desired = VirtualRange {
            start_index: 1,
            end_index: 3,
            overscan: 0,
            count: 100,
        };
        assert!(!virtual_list_needs_visible_range_refresh(&mounted, desired));

        let desired = VirtualRange {
            start_index: 5,
            end_index: 6,
            overscan: 0,
            count: 100,
        };
        assert!(virtual_list_needs_visible_range_refresh(&mounted, desired));

        let desired = VirtualRange {
            start_index: 4,
            end_index: 4,
            overscan: 2,
            count: 100,
        };
        // Expanded is 2..=6, which exceeds the mounted span 0..=4.
        assert!(virtual_list_needs_visible_range_refresh(&mounted, desired));
    }

    #[test]
    fn overscan_for_items_change_skips_measured_data_change_bursts() {
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Measured,
                VirtualListKeyCacheMode::AllKeys,
                1,
                50_000,
                2,
                4321,
                10,
            ),
            0,
            "measured virtual lists should render the visible window first after input changes"
        );
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Measured,
                VirtualListKeyCacheMode::AllKeys,
                2,
                50_000,
                2,
                4321,
                10,
            ),
            0,
            "measured virtual lists should also treat filtered length changes as bursty"
        );
    }

    #[test]
    fn overscan_for_items_change_preserves_steady_state_and_all_key_fixed_lists() {
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Measured,
                VirtualListKeyCacheMode::AllKeys,
                2,
                4321,
                2,
                4321,
                10,
            ),
            10
        );
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Fixed,
                VirtualListKeyCacheMode::AllKeys,
                1,
                50_000,
                2,
                4321,
                10,
            ),
            10
        );
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Measured,
                VirtualListKeyCacheMode::AllKeys,
                1,
                50_000,
                2,
                4321,
                0,
            ),
            0
        );
    }

    #[test]
    fn overscan_for_items_change_skips_visible_only_fixed_data_change_bursts() {
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Fixed,
                VirtualListKeyCacheMode::VisibleOnly,
                1,
                50_000,
                2,
                4321,
                10,
            ),
            0,
            "large fixed visible-key lists should render the visible window first after input changes"
        );
        assert_eq!(
            overscan_for_items_change(
                VirtualListMeasureMode::Known,
                VirtualListKeyCacheMode::VisibleOnly,
                1,
                50_000,
                2,
                4321,
                10,
            ),
            0,
            "known-height visible-key lists should also defer overscan on data bursts"
        );
    }

    #[test]
    fn visible_item_index_span_requires_strictly_increasing_indices() {
        assert_eq!(
            visible_item_index_span(&dummy_items(&[0, 1, 2])),
            Some((0, 2))
        );
        assert_eq!(visible_item_index_span(&dummy_items(&[2])), Some((2, 2)));
        assert_eq!(visible_item_index_span(&dummy_items(&[1, 1])), None);
        assert_eq!(visible_item_index_span(&dummy_items(&[2, 1])), None);
    }

    #[test]
    fn fenwick_sums_match_uniform_heights() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure(100, Px(10.0), Px(0.0), Px(0.0));

        assert!((metrics.total_height().0 - 1000.0).abs() < 0.01);
        assert!((metrics.offset_for_index(0).0 - 0.0).abs() < 0.01);
        assert!((metrics.offset_for_index(6).0 - 60.0).abs() < 0.01);
        assert!((metrics.offset_for_index(100).0 - 1000.0).abs() < 0.01);

        assert_eq!(metrics.index_for_offset(Px(0.0)), 0);
        assert_eq!(metrics.index_for_offset(Px(0.1)), 0);
        assert_eq!(metrics.index_for_offset(Px(9.9)), 0);
        assert_eq!(metrics.index_for_offset(Px(10.0)), 1);
        assert_eq!(metrics.index_for_offset(Px(59.9)), 5);
        assert_eq!(metrics.index_for_offset(Px(60.0)), 6);
        assert_eq!(metrics.end_index_for_offset(Px(50.0)), 5);
        assert_eq!(metrics.end_index_for_offset(Px(50.1)), 6);
    }

    #[test]
    fn visible_range_is_inclusive_and_clamped() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure(10, Px(10.0), Px(0.0), Px(0.0));

        let r0 = metrics.visible_range(Px(0.0), Px(25.0), 0).expect("range");
        assert_eq!(r0.start_index, 0);
        assert_eq!(r0.end_index, 2);
        assert_eq!(r0.count, 10);

        let r1 = metrics.visible_range(Px(50.0), Px(20.0), 0).expect("range");
        assert_eq!(r1.start_index, 5);
        assert_eq!(r1.end_index, 6);

        assert!(metrics.visible_range(Px(0.0), Px(0.0), 0).is_none());

        let mut empty = VirtualListMetrics::default();
        empty.ensure(0, Px(10.0), Px(0.0), Px(0.0));
        assert!(empty.visible_range(Px(0.0), Px(10.0), 0).is_none());
    }

    #[test]
    fn prefetch_virtual_range_step_skips_when_both_edges_near_without_direction_hint() {
        let rendered = VirtualRange {
            start_index: 10,
            end_index: 20,
            overscan: 2,
            count: 100,
        };
        let visible = VirtualRange {
            start_index: 9,
            end_index: 21,
            overscan: 0,
            count: 100,
        };

        let prefetch = prefetch_virtual_range_step(rendered, visible, 1, 3, None);
        assert_eq!(prefetch, None);
    }

    #[test]
    fn prefetch_virtual_range_step_avoids_oscillation_by_preferring_direction_hint() {
        let rendered = VirtualRange {
            start_index: 10,
            end_index: 20,
            overscan: 2,
            count: 100,
        };
        let visible = VirtualRange {
            start_index: 9,
            end_index: 21,
            overscan: 0,
            count: 100,
        };

        let forward = prefetch_virtual_range_step(rendered, visible, 1, 3, Some(true));
        assert_eq!(
            forward,
            Some(VirtualRange {
                start_index: 11,
                end_index: 21,
                overscan: 2,
                count: 100
            })
        );

        let backward = prefetch_virtual_range_step(rendered, visible, 1, 3, Some(false));
        assert_eq!(
            backward,
            Some(VirtualRange {
                start_index: 9,
                end_index: 19,
                overscan: 2,
                count: 100
            })
        );
    }

    #[test]
    fn scroll_offset_for_item_matches_nearest_semantics() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure(10, Px(10.0), Px(0.0), Px(0.0));

        // Item fully visible -> keep current offset.
        assert_eq!(
            metrics.scroll_offset_for_item(2, Px(50.0), Px(0.0), ScrollStrategy::Nearest),
            Px(0.0)
        );

        // Item above -> align to start.
        assert_eq!(
            metrics.scroll_offset_for_item(0, Px(20.0), Px(50.0), ScrollStrategy::Nearest),
            Px(0.0)
        );

        // Item below -> align to end.
        assert_eq!(
            metrics.scroll_offset_for_item(9, Px(20.0), Px(0.0), ScrollStrategy::Nearest),
            Px(80.0)
        );
    }

    #[test]
    fn fixed_mode_range_math_matches_uniform_metrics() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure_with_mode(
            VirtualListMeasureMode::Fixed,
            100,
            Px(10.0),
            Px(0.0),
            Px(0.0),
        );

        assert!((metrics.total_height().0 - 1000.0).abs() < 0.01);
        assert!((metrics.offset_for_index(0).0 - 0.0).abs() < 0.01);
        assert!((metrics.offset_for_index(6).0 - 60.0).abs() < 0.01);
        assert!((metrics.offset_for_index(100).0 - 1000.0).abs() < 0.01);

        assert_eq!(metrics.index_for_offset(Px(0.0)), 0);
        assert_eq!(metrics.index_for_offset(Px(0.1)), 0);
        assert_eq!(metrics.index_for_offset(Px(9.9)), 0);
        assert_eq!(metrics.index_for_offset(Px(10.0)), 1);
        assert_eq!(metrics.index_for_offset(Px(59.9)), 5);
        assert_eq!(metrics.index_for_offset(Px(60.0)), 6);
        assert_eq!(metrics.end_index_for_offset(Px(50.0)), 5);
        assert_eq!(metrics.end_index_for_offset(Px(50.1)), 6);

        let r0 = metrics.visible_range(Px(0.0), Px(25.0), 0).expect("range");
        assert_eq!(r0.start_index, 0);
        assert_eq!(r0.end_index, 2);
        assert_eq!(r0.count, 100);
    }

    #[test]
    fn fixed_mode_uses_the_metrics_owned_key_cache() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure_with_mode(VirtualListMeasureMode::Fixed, 3, Px(10.0), Px(0.0), Px(0.0));
        metrics.sync_keys(&[10, 20, 30], 1);

        assert_eq!(metrics.cached_key(1), Some(20));
        assert_eq!(metrics.cached_index(30), Some(2));

        metrics.sync_keys(&[30, 10, 20], 2);
        assert_eq!(metrics.cached_index(30), Some(0));
    }

    #[test]
    fn known_reconfiguration_builds_heights_and_optional_keys_together() {
        let mut metrics = VirtualListMetrics::default();
        let keys = [10, 20, 30];
        let heights = [Px(10.0), Px(20.0), Px(30.0)];
        metrics.reconfigure_known_key_cache(
            keys.len(),
            Px(8.0),
            Px(2.0),
            Px(4.0),
            VirtualListKeyCacheMode::AllKeys,
            |index| keys[index],
            |index| heights[index],
        );

        assert_eq!(metrics.count(), 3);
        assert_eq!(metrics.cached_key(1), Some(20));
        assert_eq!(metrics.cached_index(30), Some(2));
        assert_eq!(metrics.height_at(0), Px(10.0));
        assert_eq!(metrics.height_at(1), Px(20.0));
        assert_eq!(metrics.height_at(2), Px(30.0));
        assert_eq!(metrics.total_height(), Px(68.0));
        assert_eq!(metrics.offset_for_index(2), Px(38.0));

        let reordered_keys = [30, 10, 20];
        let reordered_heights = [Px(30.0), Px(10.0), Px(20.0)];
        metrics.reconfigure_known_key_cache(
            reordered_keys.len(),
            Px(8.0),
            Px(2.0),
            Px(4.0),
            VirtualListKeyCacheMode::AllKeys,
            |index| reordered_keys[index],
            |index| reordered_heights[index],
        );
        assert_eq!(metrics.cached_index(30), Some(0));
        assert_eq!(metrics.height_at(0), Px(30.0));
        assert_eq!(metrics.height_at(1), Px(10.0));
        assert_eq!(metrics.height_at(2), Px(20.0));

        let key_calls = Cell::new(0_usize);
        metrics.reconfigure_known_key_cache(
            3,
            Px(8.0),
            Px(0.0),
            Px(0.0),
            VirtualListKeyCacheMode::VisibleOnly,
            |index| {
                key_calls.set(key_calls.get() + 1);
                keys[index]
            },
            |index| heights[index],
        );
        assert_eq!(key_calls.get(), 0);
        assert_eq!(metrics.cached_key(0), None);
        assert_eq!(metrics.cached_index(10), None);
        assert_eq!(metrics.height_at(1), Px(20.0));
    }

    #[test]
    fn entering_measured_mode_resets_non_measured_size_provenance() {
        let mut metrics = VirtualListMetrics::default();
        let keys = [10, 20, 30];
        metrics.reconfigure_known_key_cache(
            keys.len(),
            Px(10.0),
            Px(0.0),
            Px(0.0),
            VirtualListKeyCacheMode::AllKeys,
            |index| keys[index],
            |index| [Px(40.0), Px(50.0), Px(60.0)][index],
        );
        assert_eq!(
            metrics.scroll_offset_for_item(2, Px(10.0), Px(0.0), ScrollStrategy::Start),
            Px(90.0)
        );

        metrics.reconfigure_key_cache(
            VirtualListMeasureMode::Measured,
            keys.len(),
            Px(10.0),
            Px(0.0),
            Px(0.0),
            VirtualListKeyCacheMode::AllKeys,
            |index| keys[index],
        );

        assert_eq!(metrics.count(), 3);
        assert_eq!(metrics.total_height(), Px(30.0));
        assert_eq!(
            metrics.scroll_offset_for_item(2, Px(10.0), Px(0.0), ScrollStrategy::Start),
            Px(20.0)
        );
        assert!(!(0..metrics.count()).any(|index| metrics.is_measured(index)));

        assert!(metrics.set_measured_height(1, Px(25.0)));
        metrics.reconfigure_key_cache(
            VirtualListMeasureMode::Measured,
            keys.len(),
            Px(10.0),
            Px(0.0),
            Px(0.0),
            VirtualListKeyCacheMode::AllKeys,
            |index| [30, 20, 10][index],
        );
        assert_eq!(metrics.cached_index(20), Some(1));
        assert_eq!(metrics.height_at(1), Px(25.0));
        assert!(metrics.is_measured(1));
    }

    #[test]
    fn metrics_count_tracks_the_active_mode_without_state_mirroring() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure_with_mode(VirtualListMeasureMode::Fixed, 4, Px(10.0), Px(0.0), Px(0.0));
        assert_eq!(metrics.count(), 4);

        metrics.ensure_with_mode(
            VirtualListMeasureMode::Measured,
            3,
            Px(10.0),
            Px(0.0),
            Px(0.0),
        );
        assert_eq!(metrics.count(), 3);

        metrics.ensure_with_mode(VirtualListMeasureMode::Known, 2, Px(10.0), Px(0.0), Px(0.0));
        assert_eq!(metrics.count(), 2);

        metrics.ensure_with_mode(VirtualListMeasureMode::Fixed, 1, Px(7.0), Px(0.0), Px(0.0));
        assert_eq!(metrics.count(), 1);
        assert_eq!(metrics.total_height(), Px(7.0));
    }

    #[test]
    fn virtual_list_extent_revision_advances_only_for_geometry_changes() {
        let mut metrics = VirtualListMetrics::default();
        assert_eq!(metrics.extent_revision(), 0);

        metrics.ensure_with_mode(VirtualListMeasureMode::Fixed, 3, Px(10.0), Px(1.0), Px(2.0));
        let fixed_revision = metrics.extent_revision();
        assert_ne!(fixed_revision, 0);
        metrics.ensure_with_mode(VirtualListMeasureMode::Fixed, 3, Px(10.0), Px(1.0), Px(2.0));
        assert_eq!(metrics.extent_revision(), fixed_revision);

        metrics.sync_keys(&[10, 20, 30], 1);
        let keyed_revision = metrics.extent_revision();
        assert_ne!(keyed_revision, fixed_revision);
        metrics.sync_keys(&[10, 20, 30], 2);
        assert_eq!(metrics.extent_revision(), keyed_revision);

        metrics.ensure_with_mode(
            VirtualListMeasureMode::Measured,
            3,
            Px(10.0),
            Px(1.0),
            Px(2.0),
        );
        let measured_revision = metrics.extent_revision();
        assert_ne!(measured_revision, keyed_revision);

        assert!(metrics.set_measured_height(1, Px(25.0)));
        let measurement_revision = metrics.extent_revision();
        assert_ne!(measurement_revision, measured_revision);
        assert!(!metrics.set_measured_height(1, Px(25.0)));
        assert_eq!(metrics.extent_revision(), measurement_revision);

        assert!(metrics.reset_measured_cache_if_cross_extent_changed(Px(300.0)));
        let cross_extent_revision = metrics.extent_revision();
        assert_ne!(cross_extent_revision, measurement_revision);
        assert!(!metrics.reset_measured_cache_if_cross_extent_changed(Px(300.0)));
        assert_eq!(metrics.extent_revision(), cross_extent_revision);
    }

    #[test]
    fn virtual_list_extent_snapshot_shares_until_the_candidate_mutates() {
        let mut current = VirtualListMetrics::default();
        current.ensure(10_000, Px(20.0), Px(1.0), Px(0.0));
        assert!(current.set_measured_height(500, Px(35.0)));

        let mut candidate = current.clone();
        assert!(Arc::ptr_eq(&current.inner, &candidate.inner));
        assert_eq!(candidate.extent_revision(), current.extent_revision());
        assert_eq!(candidate.height_at(500), Px(35.0));

        assert!(candidate.set_measured_height(500, Px(40.0)));
        assert!(!Arc::ptr_eq(&current.inner, &candidate.inner));
        assert_eq!(current.height_at(500), Px(35.0));
        assert_eq!(candidate.height_at(500), Px(40.0));
    }

    #[test]
    fn virtual_list_state_adopts_a_stable_extent_snapshot_before_rendering() {
        let mut current = VirtualListState::default();
        current.metrics.ensure(8, Px(20.0), Px(1.0), Px(0.0));
        assert!(current.metrics.set_measured_height(3, Px(31.0)));
        current.items_revision = 9;
        current.key_cache = VirtualListKeyCacheMode::AllKeys;
        let snapshot = current.extent_snapshot();

        let mut candidate = VirtualListState::default();
        assert!(candidate.adopt_extent_snapshot(&snapshot));
        assert_eq!(candidate.items_revision, 9);
        assert_eq!(candidate.key_cache, VirtualListKeyCacheMode::AllKeys);
        assert_eq!(
            candidate.metrics.extent_revision(),
            snapshot.extent_revision()
        );
        assert_eq!(candidate.metrics.height_at(3), Px(31.0));
    }

    #[test]
    fn known_mode_can_import_fixed_per_index_heights() {
        let mut metrics = VirtualListMetrics::default();
        metrics.ensure_with_mode(VirtualListMeasureMode::Known, 3, Px(10.0), Px(2.0), Px(4.0));
        metrics.rebuild_from_known_heights(
            vec![Px(10.0), Px(20.0), Px(30.0)],
            Px(10.0),
            Px(2.0),
            Px(4.0),
        );

        assert_eq!(metrics.height_at(0), Px(10.0));
        assert_eq!(metrics.height_at(1), Px(20.0));
        assert_eq!(metrics.height_at(2), Px(30.0));

        // total = padding_start (4) + (10 + 20 + 30) + gaps (2*2) = 68
        assert_eq!(metrics.total_height(), Px(68.0));

        assert_eq!(metrics.offset_for_index(0), Px(4.0));
        assert_eq!(metrics.offset_for_index(1), Px(16.0)); // 4 + 10 + 2
        assert_eq!(metrics.offset_for_index(2), Px(38.0)); // 4 + 10 + 2 + 20 + 2
    }
}
