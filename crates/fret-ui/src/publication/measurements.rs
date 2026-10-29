use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::Duration;

use fret_core::AppWindowId;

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
    pub frame_legacy_binding_records: u64,
    pub frame_static_pointer_records: u64,
    pub frame_code_free_records: u64,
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

/// One explicitly admitted lifecycle frame's scalar UI observations, outside retained products.
/// Publication is inclusive; full-rebuild stages below are subsets, not additional elapsed time.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowUiFrameCosts {
    pub frame_sequence: u64,
    pub node_work: WindowUiNodeWork,
    pub dispatch: WindowUiOperationCosts,
    pub layout: WindowUiOperationCosts,
    pub paint: WindowUiOperationCosts,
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
