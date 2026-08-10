use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use fret_core::AppWindowId;

use crate::execution::{
    DispatcherHandle, FutureSpawnRejectReason, FutureSpawner, LocalDriverPermit, SendDriverPermit,
};
use crate::stable_id::define_stable_id;
use crate::task::dispose_panic_payload;

use super::{SubscriptionId, SubscriptionIngress, SubscriptionTicket, SubscriptionUnregisterError};

mod byte_channel;
mod diagnostics;
mod event_queue;
mod window_inbox;

pub use byte_channel::{ByteChannelSender, ByteChannelSource, byte_channel};
pub use diagnostics::{
    SourceDescriptorSummary, SourceFailure, SourceFailureDiagnostic,
    SourceFailureDiagnosticsSnapshot, SourceFailurePhase, SourceFailureTarget,
};

pub(crate) use diagnostics::SourceFailureDiagnosticsStore;
pub(crate) use event_queue::{EntitySourceEventQueue, EntitySourceInbox, SourceRegistrationPermit};
pub(crate) use window_inbox::{WindowSourceInbox, WindowSourceReadyIndex};

pub(crate) const ENTITY_SOURCE_CAPACITY: usize = 4096;
pub(crate) const ENTITY_SOURCE_EVENT_CAPACITY: usize = 4096;
pub(crate) const ENTITY_SOURCE_EVENT_BYTE_CAPACITY: usize = 8 * 1024 * 1024;
pub(crate) const ENTITY_SOURCE_MAX_PAYLOAD_BYTES: usize = 1024 * 1024;
pub(crate) const ENTITY_SOURCE_EVENT_BATCH_LIMIT: usize = 1024;
const ENTITY_SOURCE_PER_SOURCE_CAPACITY: usize = 1024;

define_stable_id!(
    /// Stable identity for one external Subscription adapter kind.
    pub struct SourceKindId,
    "Subscription source kind ID"
);

/// Executor lane required by one external Subscription adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceDriverKind {
    Send,
    Local,
}

/// Derived diagnostic index for a complete source descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceFingerprint([u8; 32]);

impl SourceFingerprint {
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Code-free description of one external Subscription source.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SourceDescriptor {
    kind: SourceKindId,
    schema: u32,
    canonical_config: Arc<[u8]>,
    driver_kind: SourceDriverKind,
    fingerprint: SourceFingerprint,
}

impl SourceDescriptor {
    pub(crate) fn new(
        kind: SourceKindId,
        schema: u32,
        driver_kind: SourceDriverKind,
        canonical_config: Arc<[u8]>,
    ) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(kind.as_bytes());
        hasher.update(&schema.to_be_bytes());
        hasher.update(&[match driver_kind {
            SourceDriverKind::Send => 0,
            SourceDriverKind::Local => 1,
        }]);
        hasher.update(&(canonical_config.len() as u64).to_be_bytes());
        hasher.update(&canonical_config);
        Self {
            kind,
            schema,
            canonical_config,
            driver_kind,
            fingerprint: SourceFingerprint(*hasher.finalize().as_bytes()),
        }
    }

    #[doc(hidden)]
    pub fn for_codec<C: SourceCodec>(
        driver_kind: SourceDriverKind,
        canonical_config: Arc<[u8]>,
    ) -> Self {
        Self::new(C::KIND, C::SCHEMA, driver_kind, canonical_config)
    }

    pub const fn kind(&self) -> SourceKindId {
        self.kind
    }

    pub const fn schema(&self) -> u32 {
        self.schema
    }

    pub(crate) const fn driver_kind(&self) -> SourceDriverKind {
        self.driver_kind
    }

    pub const fn fingerprint(&self) -> SourceFingerprint {
        self.fingerprint
    }
}

impl std::fmt::Debug for SourceDescriptor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceDescriptor")
            .field("kind", &self.kind)
            .field("schema", &self.schema)
            .field("driver_kind", &self.driver_kind)
            .field("canonical_config_len", &self.canonical_config.len())
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Subscription source activation failed: {message}")]
pub struct SourceActivationError {
    message: Arc<str>,
}

impl SourceActivationError {
    pub fn new(message: impl Into<Arc<str>>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Subscription source payload decode failed: {message}")]
pub struct SourceDecodeError {
    message: Arc<str>,
}

impl SourceDecodeError {
    pub fn new(message: impl Into<Arc<str>>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Type-level payload contract shared by Entity-owned and Window-owned sources.
///
/// `KIND` and `SCHEMA` together identify one globally canonical byte decoder, independently of a
/// source instance's executor lane and registration config. Two source values with the same pair
/// must accept and interpret payload bytes identically; reconciliation may retain an existing
/// external registration and replace only its callback. Changing the accepted payload
/// representation or event semantics requires a new kind or schema.
pub trait SourceCodec: 'static {
    type Event: 'static;
    const KIND: SourceKindId;
    const SCHEMA: u32;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError>;
}

/// Advanced adapter protocol for an Entity-owned external source.
///
/// Ordinary application code consumes safe source values supplied by an adapter crate. Source
/// implementations are an unsafe boundary because Rust cannot prove descriptor completeness,
/// installation ordering, payload validity, or exact unregister behavior.
///
/// # Safety
///
/// [`Self::canonical_config`] must include every instance value that changes external registration
/// semantics, and [`Self::driver_kind`] must select the actual executor lane used by
/// [`Self::activate`]. Activation must submit the supplied unregister driver before making its
/// receiver externally reachable. Returning `Err` before submission must leave no external side
/// effect. Once the driver is submitted, activation must either return the exact receipt produced
/// by [`ActivatedSource::finish`] or synchronously undo installation and return `Err`. A failed
/// [`SendSourceActivation::submit_unregister`] or [`LocalSourceActivation::submit_unregister`]
/// means the executor synchronously discarded the driver; its receiver must not be installed.
/// Every accepted payload must satisfy [`SourceCodec::decode`], and its `KIND`/`SCHEMA` pair must
/// identify that exact canonical decoder; decode errors are ordinary exact source cancellation,
/// not permission to retain an old callback or registration.
pub unsafe trait Source: SourceCodec + Sized {
    fn driver_kind(&self) -> SourceDriverKind;

    fn canonical_config(&self) -> Arc<[u8]>;

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError>;
}

pub(crate) fn descriptor_for<S: Source>(source: &S) -> SourceDescriptor {
    SourceDescriptor::for_codec::<S>(source.driver_kind(), source.canonical_config())
}

pub(crate) enum SourceDriverPermit {
    Send(SendDriverPermit),
    Local(LocalDriverPermit),
}

impl SourceDriverPermit {
    pub(crate) fn reserve(
        kind: SourceDriverKind,
        spawner: &dyn FutureSpawner,
    ) -> Result<Self, FutureSpawnRejectReason> {
        match kind {
            SourceDriverKind::Send => spawner.reserve_send().map(Self::Send),
            SourceDriverKind::Local => spawner.reserve_local().map(Self::Local),
        }
    }
}

#[derive(Clone, Copy)]
enum SourceTarget {
    Entity,
    Window(AppWindowId),
}

impl SourceTarget {
    const fn wake_window(self) -> Option<AppWindowId> {
        match self {
            Self::Entity => None,
            Self::Window(window) => Some(window),
        }
    }
}

struct ActivationCore {
    receiver: Option<SourceReceiver>,
    ticket: Option<SubscriptionTicket>,
    permit: Option<SourceDriverPermit>,
}

impl ActivationCore {
    fn new(
        receiver: SourceReceiver,
        ticket: SubscriptionTicket,
        permit: SourceDriverPermit,
    ) -> Self {
        Self {
            receiver: Some(receiver),
            ticket: Some(ticket),
            permit: Some(permit),
        }
    }

    fn into_send(mut self) -> Result<SendSourceActivation, SourceActivationError> {
        let Some(SourceDriverPermit::Send(permit)) = self.permit.take() else {
            return Err(SourceActivationError::new(
                "the source requested local admission but consumed send activation",
            ));
        };
        Ok(SendSourceActivation {
            receiver: self.receiver.take(),
            ticket: self.ticket.take(),
            permit: Some(permit),
        })
    }

    fn into_local(mut self) -> Result<LocalSourceActivation, SourceActivationError> {
        let Some(SourceDriverPermit::Local(permit)) = self.permit.take() else {
            return Err(SourceActivationError::new(
                "the source requested send admission but consumed local activation",
            ));
        };
        Ok(LocalSourceActivation {
            receiver: self.receiver.take(),
            ticket: self.ticket.take(),
            permit: Some(permit),
        })
    }
}

impl Drop for ActivationCore {
    fn drop(&mut self) {
        abort_uninstalled_ticket(&mut self.ticket);
    }
}

/// Runtime-issued activation capability for one Entity-owned source.
///
/// The receiver cannot be obtained until the unregister driver has been submitted through the
/// reserved executor lane. This makes the safe API preserve the initial ingress fence.
pub struct SourceActivation {
    core: ActivationCore,
}

impl SourceActivation {
    pub(crate) fn new(
        receiver: SourceReceiver,
        ticket: SubscriptionTicket,
        permit: SourceDriverPermit,
    ) -> Self {
        Self {
            core: ActivationCore::new(receiver, ticket, permit),
        }
    }

    pub fn into_send(self) -> Result<SendSourceActivation, SourceActivationError> {
        self.core.into_send()
    }

    pub fn into_local(self) -> Result<LocalSourceActivation, SourceActivationError> {
        self.core.into_local()
    }
}

/// Runtime-issued activation capability for one placement-owned Window source.
pub struct WindowSubscriptionActivation {
    core: ActivationCore,
}

impl WindowSubscriptionActivation {
    pub(crate) fn new(
        receiver: SourceReceiver,
        ticket: SubscriptionTicket,
        permit: SourceDriverPermit,
    ) -> Self {
        Self {
            core: ActivationCore::new(receiver, ticket, permit),
        }
    }

    pub fn window(&self) -> AppWindowId {
        self.core
            .receiver
            .as_ref()
            .and_then(SourceReceiver::wake_window)
            .expect("a Window activation must retain its Window receiver")
    }

    pub fn into_send(self) -> Result<SendSourceActivation, SourceActivationError> {
        self.core.into_send()
    }

    pub fn into_local(self) -> Result<LocalSourceActivation, SourceActivationError> {
        self.core.into_local()
    }
}

/// Send-lane source activation after exact executor admission.
pub struct SendSourceActivation {
    receiver: Option<SourceReceiver>,
    ticket: Option<SubscriptionTicket>,
    permit: Option<SendDriverPermit>,
}

impl SendSourceActivation {
    pub fn submit_unregister<F, Fut>(
        mut self,
        unregister: F,
    ) -> Result<ActivatedSource, SourceActivationError>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + Send + 'static,
    {
        let ticket = self
            .ticket
            .take()
            .expect("an unused source activation retains its Subscription ticket");
        let ingress = ticket.ingress();
        let receiver = self
            .receiver
            .as_ref()
            .expect("an unused source activation retains its fenced receiver");
        let driver = ticket.into_send_driver(
            unregister,
            receiver.dispatcher.clone(),
            receiver.wake_window(),
        );
        self.permit
            .take()
            .expect("an unused source activation retains its executor permit")
            .submit(driver);
        let receiver = self
            .receiver
            .take()
            .expect("an unused source activation retains its fenced receiver");
        if ingress.is_cancel_requested() {
            return Err(SourceActivationError::new(
                "the executor dropped the unregister driver during source activation",
            ));
        }
        Ok(ActivatedSource::new(receiver, ingress))
    }
}

impl Drop for SendSourceActivation {
    fn drop(&mut self) {
        abort_uninstalled_ticket(&mut self.ticket);
    }
}

/// Main-thread-lane source activation after exact executor admission.
pub struct LocalSourceActivation {
    receiver: Option<SourceReceiver>,
    ticket: Option<SubscriptionTicket>,
    permit: Option<LocalDriverPermit>,
}

impl LocalSourceActivation {
    pub fn submit_unregister<F, Fut>(
        mut self,
        unregister: F,
    ) -> Result<ActivatedSource, SourceActivationError>
    where
        F: FnOnce() -> Fut + 'static,
        Fut: Future<Output = Result<(), SubscriptionUnregisterError>> + 'static,
    {
        let ticket = self
            .ticket
            .take()
            .expect("an unused source activation retains its Subscription ticket");
        let ingress = ticket.ingress();
        let receiver = self
            .receiver
            .as_ref()
            .expect("an unused source activation retains its fenced receiver");
        let driver = ticket.into_local_driver(
            unregister,
            receiver.dispatcher.clone(),
            receiver.wake_window(),
        );
        self.permit
            .take()
            .expect("an unused source activation retains its executor permit")
            .submit(driver);
        let receiver = self
            .receiver
            .take()
            .expect("an unused source activation retains its fenced receiver");
        if ingress.is_cancel_requested() {
            return Err(SourceActivationError::new(
                "the executor dropped the unregister driver during source activation",
            ));
        }
        Ok(ActivatedSource::new(receiver, ingress))
    }
}

impl Drop for LocalSourceActivation {
    fn drop(&mut self) {
        abort_uninstalled_ticket(&mut self.ticket);
    }
}

fn abort_uninstalled_ticket(ticket: &mut Option<SubscriptionTicket>) {
    if let Some(ticket) = ticket.take() {
        ticket.abort_uninstalled();
    }
}

/// Source installation state after the unregister driver is executor-reachable.
///
/// An adapter clones the fenced receiver into its external registration, then consumes this value
/// into the receipt returned from [`Source::activate`].
#[must_use = "install the receiver and return the activation receipt"]
pub struct ActivatedSource {
    receiver: SourceReceiver,
    receipt: Option<SourceActivationReceipt>,
}

impl ActivatedSource {
    fn new(receiver: SourceReceiver, ingress: SubscriptionIngress) -> Self {
        Self {
            receipt: Some(SourceActivationReceipt { ingress }),
            receiver,
        }
    }

    pub fn receiver(&self) -> SourceReceiver {
        self.receiver.clone()
    }

    pub fn finish(mut self) -> SourceActivationReceipt {
        self.receipt
            .take()
            .expect("an unfinished source activation retains its receipt")
    }
}

impl Drop for ActivatedSource {
    fn drop(&mut self) {
        if let Some(receipt) = self.receipt.take() {
            receipt.ingress.request_cancel();
        }
    }
}

/// Unforgeable proof that one source submitted its exact unregister driver before installation.
pub struct SourceActivationReceipt {
    ingress: SubscriptionIngress,
}

impl SourceActivationReceipt {
    pub(crate) fn validates(&self, subscription: SubscriptionId) -> bool {
        self.ingress.id() == subscription && !self.ingress.is_cancel_requested()
    }
}

#[derive(Clone)]
enum SourceInbox {
    Entity(Arc<EntitySourceInbox>),
    Window(Arc<WindowSourceInbox>),
}

impl SourceInbox {
    fn submit(&self, payload: Arc<[u8]>) -> Result<bool, SourceSubmitError> {
        match self {
            Self::Entity(inbox) => inbox.submit(payload),
            Self::Window(inbox) => inbox.submit(payload),
        }
    }

    fn mark_accounting_failed(&self) {
        match self {
            Self::Entity(inbox) => inbox.mark_accounting_failed(),
            Self::Window(inbox) => inbox.mark_accounting_failed(),
        }
    }
}

/// Thread-safe, code-free ingress for one runtime-owned external source.
#[derive(Clone)]
pub struct SourceReceiver {
    ingress: SubscriptionIngress,
    inbox: SourceInbox,
    dispatcher: DispatcherHandle,
    target: SourceTarget,
}

impl SourceReceiver {
    fn wake_window(&self) -> Option<AppWindowId> {
        self.target.wake_window()
    }

    pub(crate) fn entity(
        ingress: SubscriptionIngress,
        inbox: Arc<EntitySourceInbox>,
        dispatcher: DispatcherHandle,
    ) -> Self {
        Self {
            ingress,
            inbox: SourceInbox::Entity(inbox),
            dispatcher,
            target: SourceTarget::Entity,
        }
    }

    pub(crate) fn application(
        ingress: SubscriptionIngress,
        inbox: Arc<EntitySourceInbox>,
        dispatcher: DispatcherHandle,
    ) -> Self {
        Self {
            ingress,
            inbox: SourceInbox::Entity(inbox),
            dispatcher,
            target: SourceTarget::Entity,
        }
    }

    pub(crate) fn window(
        ingress: SubscriptionIngress,
        inbox: Arc<WindowSourceInbox>,
        dispatcher: DispatcherHandle,
        window: AppWindowId,
    ) -> Self {
        Self {
            ingress,
            inbox: SourceInbox::Window(inbox),
            dispatcher,
            target: SourceTarget::Window(window),
        }
    }

    pub fn submit(&self, payload: Arc<[u8]>) -> Result<(), SourceSubmitError> {
        if self.ingress.is_cancel_requested() {
            return Err(SourceSubmitError::new(
                SourceSubmitErrorKind::Closed,
                payload,
            ));
        }
        let should_wake = self.inbox.submit(payload)?;
        if should_wake
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                self.dispatcher.wake(self.target.wake_window())
            }))
        {
            self.inbox.mark_accounting_failed();
            let _ = dispose_panic_payload(panic);
        }
        Ok(())
    }
}

impl std::fmt::Debug for SourceReceiver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceReceiver")
            .field("subscription", &self.ingress.id())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceSubmitErrorKind {
    Inactive,
    Closed,
    Full { capacity: usize },
    PayloadTooLarge { size: usize, max_size: usize },
    ByteCapacityExceeded { capacity: usize },
}

impl std::fmt::Display for SourceSubmitErrorKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Inactive => formatter.write_str("the Subscription source is not active"),
            Self::Closed => formatter.write_str("the Subscription source is closed"),
            Self::Full { capacity } => write!(
                formatter,
                "the Subscription event inbox reached its capacity of {capacity} messages"
            ),
            Self::PayloadTooLarge { size, max_size } => write!(
                formatter,
                "Subscription payload size {size} exceeds the {max_size}-byte limit"
            ),
            Self::ByteCapacityExceeded { capacity } => write!(
                formatter,
                "the Subscription event inbox reached its {capacity}-byte capacity"
            ),
        }
    }
}

#[must_use = "a rejected source submission retains its payload"]
pub struct SourceSubmitError {
    kind: SourceSubmitErrorKind,
    payload: Arc<[u8]>,
}

impl SourceSubmitError {
    pub(crate) fn new(kind: SourceSubmitErrorKind, payload: Arc<[u8]>) -> Self {
        Self { kind, payload }
    }

    pub const fn kind(&self) -> SourceSubmitErrorKind {
        self.kind
    }

    pub fn payload(&self) -> &Arc<[u8]> {
        &self.payload
    }

    pub fn into_payload(self) -> Arc<[u8]> {
        self.payload
    }
}

impl std::fmt::Debug for SourceSubmitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceSubmitError")
            .field("kind", &self.kind)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

impl std::fmt::Display for SourceSubmitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.kind.fmt(formatter)
    }
}

impl std::error::Error for SourceSubmitError {}

#[cfg(test)]
mod tests {
    use crate::Application;

    use super::SourceActivationReceipt;

    #[test]
    fn receipt_validates_only_its_exact_open_subscription() {
        let mut app = Application::new();
        let origin = app.origin();
        let (first, first_ticket) = app
            .register_subscription(origin, "first receipt probe")
            .unwrap();
        let (second, second_ticket) = app
            .register_subscription(origin, "second receipt probe")
            .unwrap();
        let ingress = first_ticket.ingress();
        let receipt = SourceActivationReceipt {
            ingress: ingress.clone(),
        };

        assert!(receipt.validates(first.id()));
        assert!(!receipt.validates(second.id()));

        ingress.request_cancel();
        assert!(!receipt.validates(first.id()));

        first_ticket.abort_uninstalled();
        second_ticket.abort_uninstalled();
    }
}
