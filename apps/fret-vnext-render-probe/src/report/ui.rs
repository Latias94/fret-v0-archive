use fret_ui::publication::{
    WindowUiConstructionWork, WindowUiFrameCosts, WindowUiFrameStorage, WindowUiInventoryCosts,
    WindowUiInventoryVisits, WindowUiNodeWork, WindowUiOperationCosts, WindowUiPublicationStorage,
    WindowUiStorageObservations, WindowUiStoreStorage,
};
use serde::Serialize;

use super::micros;

#[derive(Debug, Serialize)]
pub(crate) struct UiOperationWork {
    calls: u64,
    failures: u64,
    elapsed_us: u64,
}

impl From<WindowUiOperationCosts> for UiOperationWork {
    fn from(costs: WindowUiOperationCosts) -> Self {
        Self {
            calls: costs.calls,
            failures: costs.failures,
            elapsed_us: micros(costs.elapsed),
        }
    }
}

#[derive(Debug, Serialize)]
struct SceneAssemblyWork {
    observation_version: u32,
    operation: UiOperationWork,
    entries: u64,
    ops: u64,
    text_blob_references: u64,
    arc_slice_payload_bytes: u64,
    logical_payload_bytes: u64,
    recording_ops_capacity: u64,
    recording_text_capacity: u64,
    recording_buffer_capacity_bytes: u64,
    retained_recording_ops_capacity: u64,
    retained_recording_text_capacity: u64,
    retained_recording_capacity_bytes: u64,
    retained_recording_spare_bytes: u64,
    recorded_entries: u64,
    slice_entries: u64,
    compact_recording_conversions: u64,
    scene_chunk_size_bytes: u64,
    manifest_entry_size_bytes: u64,
    boundary_fragment_entry_size_bytes: u64,
    manifest_entry_capacity: u64,
    manifest_entry_capacity_bytes: u64,
}

impl From<fret_ui::publication::WindowUiSceneAssemblyCosts> for SceneAssemblyWork {
    fn from(costs: fret_ui::publication::WindowUiSceneAssemblyCosts) -> Self {
        Self {
            observation_version: 2,
            operation: costs.operation.into(),
            entries: costs.entries,
            ops: costs.ops,
            text_blob_references: costs.text_blob_references,
            arc_slice_payload_bytes: costs.arc_slice_payload_bytes,
            logical_payload_bytes: costs.logical_payload_bytes,
            recording_ops_capacity: costs.recording_ops_capacity,
            recording_text_capacity: costs.recording_text_capacity,
            recording_buffer_capacity_bytes: costs.recording_buffer_capacity_bytes,
            retained_recording_ops_capacity: costs.retained_recording_ops_capacity,
            retained_recording_text_capacity: costs.retained_recording_text_capacity,
            retained_recording_capacity_bytes: costs.retained_recording_capacity_bytes,
            retained_recording_spare_bytes: costs.retained_recording_spare_bytes,
            recorded_entries: costs.recorded_entries,
            slice_entries: costs.slice_entries,
            compact_recording_conversions: costs.compact_recording_conversions,
            scene_chunk_size_bytes: costs.scene_chunk_size_bytes,
            manifest_entry_size_bytes: costs.manifest_entry_size_bytes,
            boundary_fragment_entry_size_bytes: costs.boundary_fragment_entry_size_bytes,
            manifest_entry_capacity: costs.manifest_entry_capacity,
            manifest_entry_capacity_bytes: costs.manifest_entry_capacity_bytes,
        }
    }
}

#[derive(Debug, Serialize)]
struct InventoryWork {
    calls: u64,
    incomplete: u64,
    elapsed_us: u64,
    visits: InventoryVisits,
}

impl From<WindowUiInventoryCosts> for InventoryWork {
    fn from(costs: WindowUiInventoryCosts) -> Self {
        Self {
            calls: costs.calls,
            incomplete: costs.incomplete,
            elapsed_us: micros(costs.elapsed),
            visits: costs.visits.into(),
        }
    }
}

#[derive(Debug, Serialize)]
struct InventoryVisits {
    tree_nodes: u64,
    frame_data_proof_uses: u64,
    frame_data_full_audits: u64,
    frame_legacy_binding_records: u64,
    frame_static_pointer_records: u64,
    frame_code_free_records: u64,
    element_state_normal_calls: u64,
    element_state_full_calls: u64,
    element_state_catalog_entries: u64,
}

impl From<WindowUiInventoryVisits> for InventoryVisits {
    fn from(visits: WindowUiInventoryVisits) -> Self {
        Self {
            tree_nodes: visits.tree_nodes,
            frame_data_proof_uses: visits.frame_data_proof_uses,
            frame_data_full_audits: visits.frame_data_full_audits,
            frame_legacy_binding_records: visits.frame_legacy_binding_records,
            frame_static_pointer_records: visits.frame_static_pointer_records,
            frame_code_free_records: visits.frame_code_free_records,
            element_state_normal_calls: visits.element_state_normal_calls,
            element_state_full_calls: visits.element_state_full_calls,
            element_state_catalog_entries: visits.element_state_catalog_entries,
        }
    }
}

#[derive(Debug, Serialize)]
struct NodeWork {
    layout_calls: u64,
    layout_performed: u64,
    measure_calls: u64,
    measure_performed: u64,
    prepaint_calls: u64,
    paint_calls: u64,
    paint_performed: u64,
}

impl From<WindowUiNodeWork> for NodeWork {
    fn from(work: WindowUiNodeWork) -> Self {
        Self {
            layout_calls: work.layout_calls,
            layout_performed: work.layout_performed,
            measure_calls: work.measure_calls,
            measure_performed: work.measure_performed,
            prepaint_calls: work.prepaint_calls,
            paint_calls: work.paint_calls,
            paint_performed: work.paint_performed,
        }
    }
}

#[derive(Debug, Serialize)]
struct ConstructionWork {
    frame_data_seal_attempts: u64,
    frame_data_seals: u64,
    frame_data_seal_stable_records: u64,
    frame_data_seal_legacy_binding_records: u64,
    frame_data_seal_static_pointer_records: u64,
    frame_data_seal_code_free_records: u64,
    frame_record_writes: u64,
    frame_record_replacements: u64,
    node_constructions: u64,
    pending_kernel_constructions: u64,
    physical_owner_handoffs: u64,
    physical_reused_nodes: u64,
    physical_dirty_kernel_replacements: u64,
    preserved_record_clones: u64,
    shell_probe_kind_clones: u64,
    shell_lower_kind_clones: u64,
    child_slice_constructions: u64,
    child_slice_elements: u64,
    child_slice_payload_bytes: u64,
}

impl From<WindowUiConstructionWork> for ConstructionWork {
    fn from(work: WindowUiConstructionWork) -> Self {
        Self {
            frame_data_seal_attempts: work.frame_data_seal_attempts,
            frame_data_seals: work.frame_data_seals,
            frame_data_seal_stable_records: work.frame_data_seal_stable_records,
            frame_data_seal_legacy_binding_records: work.frame_data_seal_legacy_binding_records,
            frame_data_seal_static_pointer_records: work.frame_data_seal_static_pointer_records,
            frame_data_seal_code_free_records: work.frame_data_seal_code_free_records,
            frame_record_writes: work.frame_record_writes,
            frame_record_replacements: work.frame_record_replacements,
            node_constructions: work.node_constructions,
            pending_kernel_constructions: work.pending_kernel_constructions,
            physical_owner_handoffs: work.physical_owner_handoffs,
            physical_reused_nodes: work.physical_reused_nodes,
            physical_dirty_kernel_replacements: work.physical_dirty_kernel_replacements,
            preserved_record_clones: work.preserved_record_clones,
            shell_probe_kind_clones: work.shell_probe_kind_clones,
            shell_lower_kind_clones: work.shell_lower_kind_clones,
            child_slice_constructions: work.child_slice_constructions,
            child_slice_elements: work.child_slice_elements,
            child_slice_payload_bytes: work.child_slice_payload_bytes,
        }
    }
}

#[derive(Debug, Serialize)]
struct FrameStorage {
    records: u64,
    retained_records: u64,
    shared_records: u64,
    shared_blocks: u64,
    record_slots_capacity: u64,
    element_identities: u64,
    element_identity_capacity: u64,
    child_directories: u64,
    child_directory_slots_capacity: u64,
    accessibility_stamps: u64,
    accessibility_stamp_slots_capacity: u64,
}

impl From<WindowUiFrameStorage> for FrameStorage {
    fn from(storage: WindowUiFrameStorage) -> Self {
        Self {
            records: storage.records.records,
            retained_records: storage.records.retained_records,
            shared_records: storage.records.shared_records,
            shared_blocks: storage.records.shared_blocks,
            record_slots_capacity: storage.records.record_slots_capacity,
            element_identities: storage.records.element_identities,
            element_identity_capacity: storage.records.element_identity_capacity,
            child_directories: storage.child_directories,
            child_directory_slots_capacity: storage.child_directory_slots_capacity,
            accessibility_stamps: storage.accessibility_stamps,
            accessibility_stamp_slots_capacity: storage.accessibility_stamp_slots_capacity,
        }
    }
}

#[derive(Debug, Serialize)]
struct PublicationStorage {
    publication: String,
    frame: FrameStorage,
    placements: u64,
    placement_capacity: u64,
    node_inline_size_bytes: u64,
    element_kernel_size_bytes: u64,
}

impl From<WindowUiPublicationStorage> for PublicationStorage {
    fn from(storage: WindowUiPublicationStorage) -> Self {
        Self {
            publication: format!("{:?}", storage.publication),
            frame: storage.frame.into(),
            placements: storage.placements,
            placement_capacity: storage.placement_capacity,
            node_inline_size_bytes: storage.node_inline_size_bytes,
            element_kernel_size_bytes: storage.element_kernel_size_bytes,
        }
    }
}

#[derive(Debug, Serialize)]
struct StorageObservations {
    current_before: Option<PublicationStorage>,
    candidate_before_commit: Option<PublicationStorage>,
    current_at_commit: Option<PublicationStorage>,
    retired_before_destroy: Option<PublicationStorage>,
    retirements_completed: u64,
    pending_or_failed_retirements: u64,
}

impl From<WindowUiStorageObservations> for StorageObservations {
    fn from(storage: WindowUiStorageObservations) -> Self {
        Self {
            current_before: storage.current_before.map(Into::into),
            candidate_before_commit: storage.candidate_before_commit.map(Into::into),
            current_at_commit: storage.current_at_commit.map(Into::into),
            retired_before_destroy: storage.retired_before_destroy.map(Into::into),
            retirements_completed: storage.retirements_completed,
            pending_or_failed_retirements: storage.pending_or_failed_retirements,
        }
    }
}

#[derive(Debug, Serialize)]
struct StoreStorage {
    publications: u64,
    publication_capacity: u64,
    root_routes: u64,
    root_route_capacity: u64,
    placement_routes: u64,
    placement_route_capacity: u64,
    recovery_reporters: u64,
    recovery_reporter_capacity: u64,
}

impl From<WindowUiStoreStorage> for StoreStorage {
    fn from(storage: WindowUiStoreStorage) -> Self {
        Self {
            publications: storage.publications,
            publication_capacity: storage.publication_capacity,
            root_routes: storage.root_routes,
            root_route_capacity: storage.root_route_capacity,
            placement_routes: storage.placement_routes,
            placement_route_capacity: storage.placement_route_capacity,
            recovery_reporters: storage.recovery_reporters,
            recovery_reporter_capacity: storage.recovery_reporter_capacity,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct UiWork {
    frame_sequence: u64,
    node_work: NodeWork,
    construction: ConstructionWork,
    storage: StorageObservations,
    store_before_publication: Option<StoreStorage>,
    store_after_publication: Option<StoreStorage>,
    dispatch: UiOperationWork,
    layout: UiOperationWork,
    paint: UiOperationWork,
    scene_assembly: SceneAssemblyWork,
    publication: UiOperationWork,
    full_rebuild_lower_mount: UiOperationWork,
    full_rebuild_runtime_prepare: UiOperationWork,
    full_rebuild_retirement: UiOperationWork,
    full_rebuild_frame_elements: u64,
    phase_retained_inventory: InventoryWork,
    mounted_frame_elements: u64,
    view_placements: u64,
}

impl From<WindowUiFrameCosts> for UiWork {
    fn from(costs: WindowUiFrameCosts) -> Self {
        Self {
            frame_sequence: costs.frame_sequence,
            node_work: costs.node_work.into(),
            construction: costs.construction.into(),
            storage: costs.storage.into(),
            store_before_publication: costs.store_before_publication.map(Into::into),
            store_after_publication: costs.store_after_publication.map(Into::into),
            dispatch: costs.dispatch.into(),
            layout: costs.layout.into(),
            paint: costs.paint.into(),
            scene_assembly: costs.scene_assembly.into(),
            publication: costs.publication.into(),
            full_rebuild_lower_mount: costs.full_rebuild_lower_mount.into(),
            full_rebuild_runtime_prepare: costs.full_rebuild_runtime_prepare.into(),
            full_rebuild_retirement: costs.full_rebuild_retirement.into(),
            full_rebuild_frame_elements: costs.full_rebuild_frame_elements,
            phase_retained_inventory: costs.phase_retained_inventory.into(),
            mounted_frame_elements: costs.mounted_frame_elements,
            view_placements: costs.view_placements,
        }
    }
}
