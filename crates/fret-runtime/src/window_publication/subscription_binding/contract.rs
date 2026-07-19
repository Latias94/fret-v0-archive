use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::handler::HandlerProtocolId;
use crate::owner::RuntimeId;
use crate::stable_id::define_stable_id;

use super::super::WindowHandlerKindId;

slotmap::new_key_type! {
    pub(super) struct WindowSubscriptionSourceSlot;
}

define_stable_id!(
    /// Stable identity for one external Window Subscription adapter kind.
    pub struct WindowSubscriptionSourceKindId,
    "Window Subscription source kind ID"
);

/// Executor lane required by one external Window Subscription adapter.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowSubscriptionDriverKind {
    Send,
    Local,
}

pub(super) const WINDOW_SUBSCRIPTION_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0x86d8_8ab7_6871_47c6_a237_ef64_46fe_8601);
#[cfg_attr(not(test), allow(dead_code))]
pub(super) const WINDOW_SUBSCRIPTION_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0x507d_035f_314f_48cf_b59b_9885_679d_f8fb);
pub(super) const DEFAULT_WINDOW_SUBSCRIPTION_INBOX_CAPACITY: usize = 1024;
pub(super) const DEFAULT_WINDOW_SUBSCRIPTION_INBOX_BYTE_CAPACITY: usize = 8 * 1024 * 1024;
pub(super) const DEFAULT_WINDOW_SUBSCRIPTION_MAX_PAYLOAD_BYTES: usize = 1024 * 1024;

/// Stable declaration key within one View placement.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowSubscriptionKey(Arc<str>);

impl WindowSubscriptionKey {
    pub fn new(value: impl Into<Arc<str>>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Derived diagnostic index for a complete source descriptor.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowSubscriptionSourceFingerprint([u8; 32]);

impl WindowSubscriptionSourceFingerprint {
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Code-free description of the external source selected by a declaration.
#[doc(hidden)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct WindowSubscriptionSourceDescriptor {
    kind: WindowSubscriptionSourceKindId,
    schema: u32,
    canonical_config: Arc<[u8]>,
    driver_kind: WindowSubscriptionDriverKind,
    fingerprint: WindowSubscriptionSourceFingerprint,
}

impl WindowSubscriptionSourceDescriptor {
    pub fn new(
        kind: WindowSubscriptionSourceKindId,
        schema: u32,
        driver_kind: WindowSubscriptionDriverKind,
        canonical_config: Arc<[u8]>,
    ) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(kind.as_bytes());
        hasher.update(&schema.to_be_bytes());
        hasher.update(&[match driver_kind {
            WindowSubscriptionDriverKind::Send => 0,
            WindowSubscriptionDriverKind::Local => 1,
        }]);
        hasher.update(&(canonical_config.len() as u64).to_be_bytes());
        hasher.update(&canonical_config);
        Self {
            kind,
            schema,
            canonical_config,
            driver_kind,
            fingerprint: WindowSubscriptionSourceFingerprint(*hasher.finalize().as_bytes()),
        }
    }

    pub const fn kind(&self) -> WindowSubscriptionSourceKindId {
        self.kind
    }

    pub const fn schema(&self) -> u32 {
        self.schema
    }

    pub fn canonical_config(&self) -> &[u8] {
        &self.canonical_config
    }

    #[doc(hidden)]
    pub(super) const fn driver_kind(&self) -> WindowSubscriptionDriverKind {
        self.driver_kind
    }

    pub const fn fingerprint(&self) -> WindowSubscriptionSourceFingerprint {
        self.fingerprint
    }
}

impl std::fmt::Debug for WindowSubscriptionSourceDescriptor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowSubscriptionSourceDescriptor")
            .field("kind", &self.kind)
            .field("schema", &self.schema)
            .field("driver_kind", &self.driver_kind)
            .field("canonical_config_len", &self.canonical_config.len())
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

/// Runtime-scoped identity for one reusable external source registration.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowSubscriptionSourceId {
    pub(super) runtime: RuntimeId,
    pub(super) slot: WindowSubscriptionSourceSlot,
}

impl WindowSubscriptionSourceId {
    pub(super) const fn new(runtime: RuntimeId, slot: WindowSubscriptionSourceSlot) -> Self {
        Self { runtime, slot }
    }
}

pub(super) struct WindowSubscriptionInbox {
    state: Mutex<WindowSubscriptionInboxState>,
    message_capacity: usize,
    byte_capacity: usize,
    max_payload_bytes: usize,
}

struct WindowSubscriptionInboxState {
    open: bool,
    queue: VecDeque<Arc<[u8]>>,
    queued_bytes: usize,
}

impl WindowSubscriptionInbox {
    pub(super) fn new(
        message_capacity: usize,
        byte_capacity: usize,
        max_payload_bytes: usize,
    ) -> Self {
        Self {
            state: Mutex::new(WindowSubscriptionInboxState {
                open: true,
                queue: VecDeque::new(),
                queued_bytes: 0,
            }),
            message_capacity,
            byte_capacity,
            max_payload_bytes,
        }
    }

    fn submit(&self, payload: Arc<[u8]>) -> Result<(), WindowSubscriptionSubmitError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.open {
            return Err(WindowSubscriptionSubmitError::Closed);
        }
        let payload_bytes = payload.len();
        if payload_bytes > self.max_payload_bytes {
            return Err(WindowSubscriptionSubmitError::PayloadTooLarge {
                size: payload_bytes,
                max_size: self.max_payload_bytes,
            });
        }
        if state.queue.len() >= self.message_capacity {
            return Err(WindowSubscriptionSubmitError::Full {
                capacity: self.message_capacity,
            });
        }
        let Some(queued_bytes) = state.queued_bytes.checked_add(payload_bytes) else {
            return Err(WindowSubscriptionSubmitError::ByteCapacityExceeded {
                capacity: self.byte_capacity,
            });
        };
        if queued_bytes > self.byte_capacity {
            return Err(WindowSubscriptionSubmitError::ByteCapacityExceeded {
                capacity: self.byte_capacity,
            });
        }
        state.queued_bytes = queued_bytes;
        state.queue.push_back(payload);
        Ok(())
    }

    pub(super) fn take_all(&self) -> Vec<Arc<[u8]>> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.queued_bytes = 0;
        std::mem::take(&mut state.queue).into()
    }

    pub(super) fn close(&self) {
        let queued = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.open = false;
            state.queued_bytes = 0;
            std::mem::take(&mut state.queue)
        };
        drop(queued);
    }
}

/// Thread-safe, code-free ingress for one external source registration.
#[doc(hidden)]
#[derive(Clone)]
pub struct WindowSubscriptionReceiver {
    pub(super) source: WindowSubscriptionSourceId,
    pub(super) inbox: Arc<WindowSubscriptionInbox>,
}

impl WindowSubscriptionReceiver {
    pub fn submit(&self, payload: Arc<[u8]>) -> Result<(), WindowSubscriptionSubmitError> {
        self.inbox.submit(payload)
    }

    pub const fn source_id(&self) -> WindowSubscriptionSourceId {
        self.source
    }
}

impl std::fmt::Debug for WindowSubscriptionReceiver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowSubscriptionReceiver")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WindowSubscriptionSubmitError {
    #[error("the Window Subscription source is closed")]
    Closed,
    #[error("the Window Subscription inbox reached its capacity of {capacity} messages")]
    Full { capacity: usize },
    #[error("Window Subscription payload size {size} exceeds the {max_size}-byte limit")]
    PayloadTooLarge { size: usize, max_size: usize },
    #[error("the Window Subscription inbox reached its {capacity}-byte capacity")]
    ByteCapacityExceeded { capacity: usize },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_lane_is_part_of_exact_descriptor_reuse_semantics() {
        let kind = WindowSubscriptionSourceKindId::from_u128(0x3444_1002);
        let default_send = WindowSubscriptionSourceDescriptor::new(
            kind,
            1,
            WindowSubscriptionDriverKind::Send,
            Arc::<[u8]>::from([7_u8]),
        );
        let explicit_send = default_send.clone();
        let local = WindowSubscriptionSourceDescriptor::new(
            kind,
            1,
            WindowSubscriptionDriverKind::Local,
            Arc::<[u8]>::from([7_u8]),
        );

        assert_eq!(default_send, explicit_send);
        assert_ne!(default_send, local);
        assert_ne!(default_send.fingerprint(), local.fingerprint());
    }

    #[test]
    fn inbox_enforces_message_payload_and_total_byte_budgets() {
        let inbox = WindowSubscriptionInbox::new(2, 4, 3);

        assert_eq!(
            inbox.submit(Arc::<[u8]>::from([0; 4])),
            Err(WindowSubscriptionSubmitError::PayloadTooLarge {
                size: 4,
                max_size: 3,
            })
        );
        inbox.submit(Arc::<[u8]>::from([1; 3])).unwrap();
        assert_eq!(
            inbox.submit(Arc::<[u8]>::from([2; 2])),
            Err(WindowSubscriptionSubmitError::ByteCapacityExceeded { capacity: 4 })
        );
        inbox.submit(Arc::<[u8]>::from([3; 1])).unwrap();
        assert_eq!(
            inbox.submit(Arc::<[u8]>::from([])),
            Err(WindowSubscriptionSubmitError::Full { capacity: 2 })
        );

        assert_eq!(inbox.take_all().len(), 2);
        inbox.submit(Arc::<[u8]>::from([4; 2])).unwrap();
        inbox.close();
        assert_eq!(
            inbox.submit(Arc::<[u8]>::from([5; 1])),
            Err(WindowSubscriptionSubmitError::Closed)
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Window Subscription source activation failed: {message}")]
pub struct WindowSubscriptionSourceError {
    message: Arc<str>,
}

impl WindowSubscriptionSourceError {
    pub fn new(message: impl Into<Arc<str>>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSubscriptionActivationOutcome {
    Activated,
    RestartRequired,
}
