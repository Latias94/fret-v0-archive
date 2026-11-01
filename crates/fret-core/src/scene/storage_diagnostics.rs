//! Default-off observations of the unique Recorded two-Vec payload family.
//!
//! Registration describes a constructed payload, including custody before `Arc::new` returns;
//! it is not a successful Arc allocation or allocator-request event. Final destruction is
//! recorded after both Vec fields have been destroyed, before the Arc control allocation or
//! sibling closure metadata necessarily disappears. Shared slices, compact fallback, renderer
//! resources and exclusive publication roles are outside this census.
//!
//! Each counter is atomic, but a snapshot is several Relaxed loads, not a transaction. Callers
//! must establish quiescent creator/destructor activity in an isolated diagnostic process.
//! There is no reset, high-water mark or snapshot-consistency assertion.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::chunk::RecordedSceneBuffers;

static CREATED: AtomicUsize = AtomicUsize::new(0);
static DESTROYED: AtomicUsize = AtomicUsize::new(0);
static LIVE_OPS_CAPACITY: AtomicUsize = AtomicUsize::new(0);
static LIVE_TEXT_CAPACITY: AtomicUsize = AtomicUsize::new(0);
static ARITHMETIC_INVALID: AtomicBool = AtomicBool::new(false);

/// Process-wide scalar observations of registered Recorded payload groups.
///
/// Derive the live group count with checked `created - destroyed` only at an admitted
/// quiescent boundary. Reject arithmetic-invalid observations; failed updates leave the affected
/// counter unchanged and permanently latch the invalid flag. Capacity units are native Vec
/// element slots, not allocator-request bytes, Arc control storage or complete live memory.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedBufferStorageSnapshot {
    /// Cumulative registered payload groups, including later constructor unwinds.
    pub created: usize,
    /// Cumulative payload groups whose two Vec fields have finished destruction.
    pub destroyed: usize,
    /// Sum of actual op Vec capacities in the registered live payloads.
    pub live_ops_capacity: usize,
    /// Sum of actual text-index Vec capacities in the registered live payloads.
    pub live_text_capacity: usize,
    /// Sticky failure of a checked counter update; never reset by sampling or destruction.
    pub arithmetic_invalid: bool,
    /// Inline size of the diagnostic guard in this feature-enabled build.
    pub guard_size_bytes: usize,
    /// Inline payload size including both Vec descriptors and the diagnostic guard.
    /// Excludes Vec buffers, Arc headers and allocator overhead.
    pub recorded_payload_size_bytes: usize,
}

/// Load the Recorded payload counters without traversing or retaining any owner.
///
/// These Relaxed loads do not form a coherent concurrent census. The caller must establish
/// quiescence; a plausible arithmetic result does not prove it. This function performs no
/// allocation, reset or ownership transfer and supplies no quiescence flag.
#[doc(hidden)]
pub fn recorded_buffer_storage_snapshot() -> RecordedBufferStorageSnapshot {
    RecordedBufferStorageSnapshot {
        created: CREATED.load(Ordering::Relaxed),
        destroyed: DESTROYED.load(Ordering::Relaxed),
        live_ops_capacity: LIVE_OPS_CAPACITY.load(Ordering::Relaxed),
        live_text_capacity: LIVE_TEXT_CAPACITY.load(Ordering::Relaxed),
        arithmetic_invalid: ARITHMETIC_INVALID.load(Ordering::Relaxed),
        guard_size_bytes: size_of::<RecordedBufferStorageGuard>(),
        recorded_payload_size_bytes: size_of::<RecordedSceneBuffers>(),
    }
}

fn checked_add(counter: &AtomicUsize, amount: usize) {
    if counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(amount)
        })
        .is_err()
    {
        ARITHMETIC_INVALID.store(true, Ordering::Relaxed);
    }
}

fn checked_sub(counter: &AtomicUsize, amount: usize) {
    if counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_sub(amount)
        })
        .is_err()
    {
        ARITHMETIC_INVALID.store(true, Ordering::Relaxed);
    }
}

/// A move-only accounting obligation declared after both Vec fields in their unique payload.
#[derive(Debug)]
pub(super) struct RecordedBufferStorageGuard {
    ops_capacity: usize,
    text_capacity: usize,
}

impl RecordedBufferStorageGuard {
    /// Called as the last field initializer, after both Vec descriptors have moved into place.
    pub(super) fn new(ops_capacity: usize, text_capacity: usize) -> Self {
        let guard = Self {
            ops_capacity,
            text_capacity,
        };
        checked_add(&CREATED, 1);
        checked_add(&LIVE_OPS_CAPACITY, ops_capacity);
        checked_add(&LIVE_TEXT_CAPACITY, text_capacity);
        guard
    }
}

impl Drop for RecordedBufferStorageGuard {
    fn drop(&mut self) {
        checked_sub(&LIVE_OPS_CAPACITY, self.ops_capacity);
        checked_sub(&LIVE_TEXT_CAPACITY, self.text_capacity);
        checked_add(&DESTROYED, 1);
    }
}
