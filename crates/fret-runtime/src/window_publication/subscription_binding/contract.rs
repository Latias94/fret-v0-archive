use std::sync::Arc;

use crate::handler::HandlerProtocolId;
use crate::owner::RuntimeId;

use super::super::WindowHandlerKindId;

slotmap::new_key_type! {
    pub(super) struct WindowSubscriptionSourceSlot;
}

pub(super) const WINDOW_SUBSCRIPTION_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0x86d8_8ab7_6871_47c6_a237_ef64_46fe_8601);
#[cfg_attr(not(test), allow(dead_code))]
pub(super) const WINDOW_SUBSCRIPTION_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0x507d_035f_314f_48cf_b59b_9885_679d_f8fb);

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

#[cfg(test)]
mod tests {
    use crate::subscription::source::{SourceDescriptor, SourceDriverKind, SourceKindId};

    use super::*;

    #[test]
    fn driver_lane_is_part_of_exact_descriptor_reuse_semantics() {
        let kind = SourceKindId::from_u128(0x3444_1002);
        let default_send =
            SourceDescriptor::new(kind, 1, SourceDriverKind::Send, Arc::<[u8]>::from([7_u8]));
        let explicit_send = default_send.clone();
        let local =
            SourceDescriptor::new(kind, 1, SourceDriverKind::Local, Arc::<[u8]>::from([7_u8]));

        assert_eq!(default_send, explicit_send);
        assert_ne!(default_send, local);
        assert_ne!(default_send.fingerprint(), local.fingerprint());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSubscriptionActivationOutcome {
    Activated,
    RestartRequired,
}
