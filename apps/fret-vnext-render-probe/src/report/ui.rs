use fret_ui::publication::{
    WindowUiFrameCosts, WindowUiInventoryCosts, WindowUiInventoryVisits, WindowUiNodeWork,
    WindowUiOperationCosts,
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
    frame_legacy_binding_records: u64,
    frame_static_pointer_records: u64,
    frame_code_free_records: u64,
}

impl From<WindowUiInventoryVisits> for InventoryVisits {
    fn from(visits: WindowUiInventoryVisits) -> Self {
        Self {
            tree_nodes: visits.tree_nodes,
            frame_legacy_binding_records: visits.frame_legacy_binding_records,
            frame_static_pointer_records: visits.frame_static_pointer_records,
            frame_code_free_records: visits.frame_code_free_records,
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
pub(crate) struct UiWork {
    frame_sequence: u64,
    node_work: NodeWork,
    dispatch: UiOperationWork,
    layout: UiOperationWork,
    paint: UiOperationWork,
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
            dispatch: costs.dispatch.into(),
            layout: costs.layout.into(),
            paint: costs.paint.into(),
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
