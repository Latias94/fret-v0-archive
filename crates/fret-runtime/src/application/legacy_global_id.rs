use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_LEGACY_GLOBAL_ID: AtomicU64 = AtomicU64::new(1);

/// Code-free identity for one entry in the temporary legacy global store.
///
/// `TypeId` and the typed value remain inside the runtime-owned compatibility arena. Retained UI
/// products use only this process-unique identity and cannot keep type metadata from a patch domain.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LegacyGlobalId(pub(super) u64);

impl LegacyGlobalId {
    pub(super) fn allocate() -> Self {
        let raw = NEXT_LEGACY_GLOBAL_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .expect("legacy global identity space exhausted");
        Self(raw)
    }
}
