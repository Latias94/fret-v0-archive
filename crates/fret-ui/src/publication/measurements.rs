use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::Duration;

use fret_core::AppWindowId;
use fret_runtime::window_publication::WindowPublicationId;

mod frame_storage;
pub use frame_storage::{WindowUiFrameRecordStorage, WindowUiFrameStorage};

/// Inclusive owner-call costs. Failures include returned errors and propagated panics.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiOperationCosts {
    pub calls: u64,
    pub failures: u64,
    pub elapsed: Duration,
}

impl WindowUiOperationCosts {
    pub(super) fn record(&mut self, elapsed: Duration, failed: bool) {
        self.calls = self.calls.saturating_add(1);
        self.failures = self.failures.saturating_add(u64::from(failed));
        self.elapsed = self.elapsed.saturating_add(elapsed);
    }
}

/// Retained inventories executed after dispatch/layout/paint, included in those operation costs.
/// Calls count inventory invocations; visits count only the named predicate iterations below.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiInventoryCosts {
    pub calls: u64,
    pub incomplete: u64,
    pub elapsed: Duration,
    pub visits: WindowUiInventoryVisits,
}

/// Actual predicate invocations reached in the selected retained-product scans, preserving
/// short-circuit order. This excludes nested fields, reverse indexes, directories and bytes;
/// an early tree-field rejection can prevent every named node/record scan from running.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiInventoryVisits {
    pub tree_nodes: u64,
    /// Exact stable Frame proofs actually used after the tree predicate succeeds.
    pub frame_data_proof_uses: u64,
    /// Real three-predicate Frame audits reached, including conservative phase fallbacks.
    pub frame_data_full_audits: u64,
    pub frame_legacy_binding_records: u64,
    pub frame_static_pointer_records: u64,
    pub frame_code_free_records: u64,
    /// Element-state owner calls, including early dynamic rejection before catalog checks.
    pub element_state_normal_calls: u64,
    pub element_state_full_calls: u64,
    /// Actual entries examined in the six closed-data catalogs by full owner audits.
    pub element_state_catalog_entries: u64,
}

/// Actual tree operation invocations, including repeated/probe calls, not unique node counts.
/// Layout/measure performed counts enter the node kernel; paint performed counts enter the
/// non-replay path, including passthrough. Call/performed differences are not all cache hits.
/// These are not inventory visits, replayed records, heap allocations, or bytes.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiNodeWork {
    pub layout_calls: u64,
    pub layout_performed: u64,
    pub measure_calls: u64,
    pub measure_performed: u64,
    pub prepaint_calls: u64,
    pub paint_calls: u64,
    pub paint_performed: u64,
}

/// Complete Window recording conversion after paint. Arc-slice payload counts newly constructed
/// slices; logical payload and actual recording capacities have separate fields. Recorded output
/// capacities/spare describe referenced Vec storage, not unique current/candidate/in-flight roles.
/// Capacity/output scalar observations remain total frame work outside the timed operation; the
/// completed compact-conversion count is recorded at that transition, including before a later
/// feedback failure. Closure, allocator overhead, nested resources, machine copies and complete
/// live storage are excluded from byte fields.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiSceneAssemblyCosts {
    pub operation: WindowUiOperationCosts,
    pub entries: u64,
    pub ops: u64,
    pub text_blob_references: u64,
    pub arc_slice_payload_bytes: u64,
    pub logical_payload_bytes: u64,
    pub recording_ops_capacity: u64,
    pub recording_text_capacity: u64,
    pub recording_buffer_capacity_bytes: u64,
    pub retained_recording_ops_capacity: u64,
    pub retained_recording_text_capacity: u64,
    pub retained_recording_capacity_bytes: u64,
    pub retained_recording_spare_bytes: u64,
    pub recorded_entries: u64,
    pub slice_entries: u64,
    /// Completed fresh recording conversions to compact slices, including discarded empty output.
    /// One conversion can allocate two slices; this is not an allocation or supplied-Arc count.
    pub compact_recording_conversions: u64,
    pub scene_chunk_size_bytes: u64,
    pub manifest_entry_size_bytes: u64,
    pub boundary_fragment_entry_size_bytes: u64,
    pub manifest_entry_capacity: u64,
    pub manifest_entry_capacity_bytes: u64,
}

/// Completed operations in detached publication mounting and preserved-shell construction.
/// These count explicit source operations, not allocator calls or physical memory copies.
/// Slice payload bytes exclude Arc headers, allocator overhead and all nested record payloads.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiConstructionWork {
    /// Constructor validation is separate from post-phase inventory work.
    pub frame_data_seal_attempts: u64,
    pub frame_data_seals: u64,
    pub frame_data_seal_stable_records: u64,
    pub frame_data_seal_legacy_binding_records: u64,
    pub frame_data_seal_static_pointer_records: u64,
    pub frame_data_seal_code_free_records: u64,
    pub node_constructions: u64,
    pub pending_kernel_constructions: u64,
    pub physical_owner_handoffs: u64,
    pub physical_reused_nodes: u64,
    pub physical_dirty_kernel_replacements: u64,
    pub frame_record_writes: u64,
    pub frame_record_replacements: u64,
    pub preserved_record_clones: u64,
    pub shell_probe_kind_clones: u64,
    pub shell_lower_kind_clones: u64,
    pub child_slice_constructions: u64,
    pub child_slice_elements: u64,
    pub child_slice_payload_bytes: u64,
}

impl WindowUiConstructionWork {
    pub(crate) fn record_frame_record_write(&mut self, replaced: bool) {
        self.frame_record_writes = self.frame_record_writes.saturating_add(1);
        self.frame_record_replacements = self
            .frame_record_replacements
            .saturating_add(u64::from(replaced));
    }
}

/// Index observations and retained-description counts for one publication.
/// Shared-block payload counts require a census; these are not heap bytes or a simultaneous peak.
/// This excludes tree/element state, nested allocations and external data pins.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowUiPublicationStorage {
    pub publication: WindowPublicationId,
    pub frame: WindowUiFrameStorage,
    pub placements: u64,
    pub placement_capacity: u64,
    /// Build-specific type sizes, excluding allocator overhead and nested allocations.
    pub node_inline_size_bytes: u64,
    pub element_kernel_size_bytes: u64,
}

/// Latest snapshots at named ownership boundaries, not a simultaneous live set or memory peak.
/// Current-before includes a source held outside the map by a linear transfer guard.
/// Pending/failed retirement counts are not bytes or a census of leaked allocations.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiStorageObservations {
    pub current_before: Option<WindowUiPublicationStorage>,
    pub candidate_before_commit: Option<WindowUiPublicationStorage>,
    pub current_at_commit: Option<WindowUiPublicationStorage>,
    pub retired_before_destroy: Option<WindowUiPublicationStorage>,
    pub retirements_completed: u64,
    pub pending_or_failed_retirements: u64,
}

impl WindowUiStorageObservations {
    pub(super) fn record_commit(&mut self, replaced_current: bool) {
        self.current_at_commit = self.candidate_before_commit;
        self.pending_or_failed_retirements = self
            .pending_or_failed_retirements
            .saturating_add(u64::from(replaced_current));
    }

    pub(super) fn record_retirement_completed(&mut self) {
        self.retirements_completed = self.retirements_completed.saturating_add(1);
        self.pending_or_failed_retirements = self.pending_or_failed_retirements.saturating_sub(1);
    }
}

/// One lifecycle store's shared top-level directory counts, sampled once per observation.
/// These cover all Windows in that store and must not be summed once per publication.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiStoreStorage {
    pub publications: u64,
    pub publication_capacity: u64,
    pub root_routes: u64,
    pub root_route_capacity: u64,
    pub placement_routes: u64,
    pub placement_route_capacity: u64,
    pub recovery_reporters: u64,
    pub recovery_reporter_capacity: u64,
}

/// One explicitly admitted lifecycle frame's scalar UI observations, outside retained products.
/// Publication is inclusive; full-rebuild stages below are subsets, not additional elapsed time.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiFrameCosts {
    pub frame_sequence: u64,
    pub node_work: WindowUiNodeWork,
    pub construction: WindowUiConstructionWork,
    pub storage: WindowUiStorageObservations,
    pub store_before_publication: Option<WindowUiStoreStorage>,
    pub store_after_publication: Option<WindowUiStoreStorage>,
    pub dispatch: WindowUiOperationCosts,
    pub layout: WindowUiOperationCosts,
    pub paint: WindowUiOperationCosts,
    /// Separate from paint; native render-phase elapsed time includes both operations.
    pub scene_assembly: WindowUiSceneAssemblyCosts,
    pub publication: WindowUiOperationCosts,
    pub full_rebuild_lower_mount: WindowUiOperationCosts,
    pub full_rebuild_runtime_prepare: WindowUiOperationCosts,
    pub full_rebuild_retirement: WindowUiOperationCosts,
    /// Frame records mounted by successful full-root builds, including later rejected candidates.
    /// This does not count clean-shell clones, detached-row mounting, heap bytes, or tree-only nodes.
    pub full_rebuild_frame_elements: u64,
    pub phase_retained_inventory: WindowUiInventoryCosts,
    pub mounted_frame_elements: u64,
    pub view_placements: u64,
}

pub(super) fn measure_result<T, E>(
    costs: Option<&mut WindowUiOperationCosts>,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let Some(costs) = costs else {
        return run();
    };
    let started = fret_core::time::Instant::now();
    let result = catch_unwind(AssertUnwindSafe(run));
    costs.record(started.elapsed(), !matches!(&result, Ok(Ok(_))));
    match result {
        Ok(result) => result,
        Err(panic) => resume_unwind(panic),
    }
}

pub(super) struct FrameMeasurements {
    pub(super) window: AppWindowId,
    pub(super) costs: WindowUiFrameCosts,
}

impl FrameMeasurements {
    pub(super) fn new(window: AppWindowId, frame_sequence: u64) -> Self {
        Self {
            window,
            costs: WindowUiFrameCosts {
                frame_sequence,
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measuring_does_not_replace_errors_or_panic_payloads() {
        let mut costs = WindowUiOperationCosts::default();
        assert_eq!(measure_result(Some(&mut costs), || Ok::<_, u64>(7)), Ok(7));
        assert_eq!(measure_result(Some(&mut costs), || Err::<(), _>(9)), Err(9));
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _: Result<(), ()> =
                measure_result(Some(&mut costs), || std::panic::panic_any(11u64));
        }))
        .expect_err("measurement must propagate the original panic");
        assert_eq!(*panic.downcast::<u64>().unwrap(), 11);
        assert_eq!(costs.calls, 3);
        assert_eq!(costs.failures, 2);
        assert_eq!(measure_result(None, || Err::<(), _>(13)), Err(13));
        assert_eq!(costs.calls, 3);
    }
}
