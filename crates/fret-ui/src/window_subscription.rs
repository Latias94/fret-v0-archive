//! Advanced adapter protocol for placement-local Window Subscriptions.
//!
//! Ordinary View authors consume safe source values supplied by a target host. Implementing a
//! source is an advanced host/adapter responsibility because descriptor completeness, external
//! registration ordering, dispatcher identity, and payload validity cannot be proven by Rust's
//! type system.

use std::sync::Arc;

use fret_runtime::entity::UpdateCx;
use fret_runtime::window_publication::{
    PendingWindowSubscription, ViewRenderAttempt, WindowSubscriptionKey,
};

pub use fret_runtime::subscription::source::{
    ActivatedSource, LocalSourceActivation, SendSourceActivation, SourceActivationError,
    SourceActivationReceipt, SourceDecodeError, SourceDescriptor, SourceDriverKind,
    SourceFingerprint, SourceKindId, SourceReceiver, SourceSubmitError, SourceSubmitErrorKind,
    WindowSubscriptionActivation,
};

/// Target adapter for one typed placement-local external source.
///
/// # Safety
///
/// Implementations must provide a complete canonical descriptor, including the executor lane, for
/// every configuration value that changes registration semantics. [`Self::activate`] must use the
/// runtime-issued [`WindowSubscriptionActivation`] to submit its unregister driver before making
/// the receiver externally reachable.
/// Submission may synchronously drop the accepted driver, and a later drop may race activation;
/// adapters must use an activation fence shared by installation and cleanup so a cancelled
/// activation cannot install external ingress, and a losing race must either prevent installation
/// or unregister it before returning. The adapter must leave no external side effect behind if it
/// returns an error or panics before driver submission, and its cleanup must remain idempotent after
/// the receiver is fenced. Decode failures are ordinary exact-source cancellation; panicking or
/// accepting a payload with undefined behavior violates the adapter contract.
pub unsafe trait WindowSubscriptionSource: Sized + 'static {
    type Event: 'static;

    fn descriptor(&self) -> SourceDescriptor;

    fn activate(
        self,
        activation: WindowSubscriptionActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError>;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError>;
}

pub(crate) fn declare<V, S>(
    attempt: &ViewRenderAttempt,
    key: impl Into<Arc<str>>,
    source: S,
    mut callback: impl for<'a> FnMut(&mut V, S::Event, &mut UpdateCx<'a, V>) + 'static,
) -> PendingWindowSubscription
where
    V: 'static,
    S: WindowSubscriptionSource,
{
    let descriptor = source.descriptor();
    attempt.window_subscription(
        WindowSubscriptionKey::new(key),
        descriptor,
        move |activation| source.activate(activation),
        move |view, payload, cx| {
            let event = S::decode(payload)?;
            callback(view, event, cx);
            Ok(())
        },
    )
}
