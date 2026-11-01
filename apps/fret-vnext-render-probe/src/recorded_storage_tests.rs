//! Opt-in unique Recorded payload observations at quiescent isolated-fixture boundaries.
//! These scalars own no chunks. They exclude shared slices, closure/Arc control storage,
//! allocator overhead and GPU resources. Multiple atomic loads are not a transaction.

use std::cell::Cell;
use std::mem::size_of;
use std::rc::Rc;

use fret_core::scene::storage_diagnostics::recorded_buffer_storage_snapshot;
use fret_core::{SceneOp, TextBlobId};

pub(crate) type RenderObservationCell = Rc<Cell<Option<(u64, Observation)>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Observation {
    pub(crate) created: usize,
    pub(crate) destroyed: usize,
    pub(crate) live_backings: usize,
    pub(crate) live_ops_capacity: usize,
    pub(crate) live_text_capacity: usize,
    pub(crate) live_capacity_bytes: usize,
    pub(crate) guard_size_bytes: usize,
    pub(crate) recorded_payload_size_bytes: usize,
}

impl Observation {
    /// The caller admits this only after all fixture creators/destructors are quiescent.
    pub(crate) fn capture() -> Self {
        let raw = recorded_buffer_storage_snapshot();
        assert!(
            !raw.arithmetic_invalid,
            "Recorded diagnostic arithmetic failed"
        );
        let live_backings = raw
            .created
            .checked_sub(raw.destroyed)
            .expect("quiescent created/destroyed counts must reconcile");
        let live_capacity_bytes = raw
            .live_ops_capacity
            .checked_mul(size_of::<SceneOp>())
            .and_then(|ops| {
                raw.live_text_capacity
                    .checked_mul(size_of::<TextBlobId>())
                    .and_then(|text| ops.checked_add(text))
            })
            .expect("live capacity bytes must be representable");
        Self {
            created: raw.created,
            destroyed: raw.destroyed,
            live_backings,
            live_ops_capacity: raw.live_ops_capacity,
            live_text_capacity: raw.live_text_capacity,
            live_capacity_bytes,
            guard_size_bytes: raw.guard_size_bytes,
            recorded_payload_size_bytes: raw.recorded_payload_size_bytes,
        }
    }

    pub(crate) fn assert_same_live_storage(&self, baseline: Self) {
        assert_eq!(self.live_backings, baseline.live_backings);
        assert_eq!(self.live_ops_capacity, baseline.live_ops_capacity);
        assert_eq!(self.live_text_capacity, baseline.live_text_capacity);
        assert_eq!(self.live_capacity_bytes, baseline.live_capacity_bytes);
        assert_eq!(self.guard_size_bytes, baseline.guard_size_bytes);
        assert_eq!(
            self.recorded_payload_size_bytes,
            baseline.recorded_payload_size_bytes
        );
    }
}

#[derive(serde::Serialize)]
pub(crate) struct CycleObservation {
    pub(crate) observation_version: u32,
    pub(crate) before_owners: Observation,
    pub(crate) after_initial_publication: Observation,
    pub(crate) after_close: Observation,
    pub(crate) after_final_exit: Observation,
    pub(crate) after_owner_drop: Observation,
}
