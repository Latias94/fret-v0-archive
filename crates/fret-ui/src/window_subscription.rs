//! Advanced adapter protocol for placement-local Window Subscriptions.
//!
//! Ordinary View authors consume safe source values supplied by a target host. Implementing a
//! source is an advanced host/adapter responsibility because descriptor completeness, external
//! registration ordering, dispatcher identity, and payload validity cannot be proven by Rust's
//! type system.

use std::sync::Arc;

use fret_core::AppWindowId;
use fret_runtime::entity::UpdateCx;
use fret_runtime::execution::{DispatcherHandle, LocalDriverPermit, SendDriverPermit};
use fret_runtime::subscription::SubscriptionTicket;
use fret_runtime::window_publication::{
    PendingWindowSubscription, ViewRenderAttempt, WindowSubscriptionKey,
};

pub use fret_runtime::window_publication::{
    WindowSubscriptionDriverKind, WindowSubscriptionReceiver, WindowSubscriptionSourceDescriptor,
    WindowSubscriptionSourceError, WindowSubscriptionSourceKindId, WindowSubscriptionSubmitError,
};

use fret_runtime::window_publication::WindowSubscriptionDriverPermit;

/// Post-commit activation capability supplied to one target source adapter.
///
/// The capability carries the exact dispatcher bound to the owning [`fret_runtime::Application`].
/// Adapters consume that dispatcher when constructing their managed driver and scheduling ingress;
/// they do not retain an independently configured dispatcher.
pub struct WindowSubscriptionActivation {
    window: AppWindowId,
    receiver: WindowSubscriptionReceiver,
    ticket: SubscriptionTicket,
    permit: WindowSubscriptionDriverPermit,
    dispatcher: DispatcherHandle,
}

impl WindowSubscriptionActivation {
    pub(crate) fn new(
        window: AppWindowId,
        receiver: WindowSubscriptionReceiver,
        ticket: SubscriptionTicket,
        permit: WindowSubscriptionDriverPermit,
        dispatcher: DispatcherHandle,
    ) -> Self {
        Self {
            window,
            receiver,
            ticket,
            permit,
            dispatcher,
        }
    }

    pub fn into_send(
        self,
    ) -> Result<SendWindowSubscriptionActivation, WindowSubscriptionSourceError> {
        let WindowSubscriptionDriverPermit::Send(permit) = self.permit else {
            return Err(WindowSubscriptionSourceError::new(
                "the source requested local admission but consumed send activation",
            ));
        };
        Ok(SendWindowSubscriptionActivation {
            window: self.window,
            receiver: self.receiver,
            ticket: self.ticket,
            permit,
            dispatcher: self.dispatcher,
        })
    }

    pub fn into_local(
        self,
    ) -> Result<LocalWindowSubscriptionActivation, WindowSubscriptionSourceError> {
        let WindowSubscriptionDriverPermit::Local(permit) = self.permit else {
            return Err(WindowSubscriptionSourceError::new(
                "the source requested send admission but consumed local activation",
            ));
        };
        Ok(LocalWindowSubscriptionActivation {
            window: self.window,
            receiver: self.receiver,
            ticket: self.ticket,
            permit,
            dispatcher: self.dispatcher,
        })
    }
}

/// Send-driver activation parts for a thread-safe target registration.
#[doc(hidden)]
pub struct SendWindowSubscriptionActivation {
    pub window: AppWindowId,
    pub receiver: WindowSubscriptionReceiver,
    pub ticket: SubscriptionTicket,
    pub permit: SendDriverPermit,
    pub dispatcher: DispatcherHandle,
}

/// Local-driver activation parts for a target-thread registration.
#[doc(hidden)]
pub struct LocalWindowSubscriptionActivation {
    pub window: AppWindowId,
    pub receiver: WindowSubscriptionReceiver,
    pub ticket: SubscriptionTicket,
    pub permit: LocalDriverPermit,
    pub dispatcher: DispatcherHandle,
}

/// Target adapter for one typed placement-local external source.
///
/// # Safety
///
/// Implementations must provide a complete canonical descriptor, including the executor lane, for
/// every configuration value that changes registration semantics. [`Self::activate`] must use the
/// dispatcher carried by [`WindowSubscriptionActivation`] for its managed driver and any ingress
/// wake path it schedules; an adapter-owned dispatcher would split Application execution authority.
/// Activation must submit the supplied unregister driver before making the receiver externally
/// reachable.
/// Submission may synchronously drop the accepted driver, and a later drop may race activation;
/// adapters must use an activation fence shared by installation and cleanup so a cancelled
/// activation cannot install external ingress, and a losing race must either prevent installation
/// or unregister it before returning. The adapter must leave no external side effect behind if it
/// returns an error or panics before driver submission, and its cleanup must remain idempotent after
/// the receiver is fenced. Every emitted payload must be accepted by [`Self::decode`] without
/// panic. Violating these rules can defeat source reuse or quiescence.
pub unsafe trait WindowSubscriptionSource: Sized + 'static {
    type Event: 'static;

    fn descriptor(&self) -> WindowSubscriptionSourceDescriptor;

    fn activate(
        self,
        activation: WindowSubscriptionActivation,
    ) -> Result<(), WindowSubscriptionSourceError>;

    fn decode(payload: Arc<[u8]>) -> Self::Event;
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
    // SAFETY: implementing `WindowSubscriptionSource` accepts the exact activation and payload
    // obligations required by the sibling-crate runtime declaration bridge.
    unsafe {
        attempt.window_subscription(
            WindowSubscriptionKey::new(key),
            descriptor,
            move |window, receiver, ticket, permit, dispatcher| {
                source.activate(WindowSubscriptionActivation::new(
                    window, receiver, ticket, permit, dispatcher,
                ))
            },
            move |view, payload, cx| callback(view, S::decode(payload), cx),
        )
    }
}
