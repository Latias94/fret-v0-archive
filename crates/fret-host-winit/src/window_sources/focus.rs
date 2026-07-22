use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg(test)]
use std::cell::Cell;

use fret_core::AppWindowId;
use fret_runtime::subscription::SubscriptionUnregisterError;
use fret_ui::window_subscription::{
    SourceActivationError, SourceActivationReceipt, SourceCodec, SourceDecodeError,
    SourceDescriptor, SourceDriverKind, SourceKindId, SourceReceiver, SourceSubmitErrorKind,
    WindowSubscriptionActivation, WindowSubscriptionSource,
};
use winit::event::WindowEvent;

const FOCUS_SOURCE_KIND: SourceKindId =
    SourceKindId::from_u128(0xf4e7_5d6a_6d7c_4b48_91c4_d30a_86e4_8d31);
const FOCUS_SOURCE_SCHEMA: u32 = 1;

#[cfg(test)]
thread_local! {
    static FOCUS_SOURCE_CONFIG_BUILDS: Cell<usize> = const { Cell::new(0) };
}

/// Host-owned generation of the native focus source binding.
///
/// The host must advance this value whenever the native event source represented by the same hub
/// is rebound. The generation participates in source reconciliation, so an old registration can
/// never be reused for a new native binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FocusSourceGeneration(u64);

impl FocusSourceGeneration {
    pub const INITIAL: Self = Self(0);

    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(next) => Some(Self(next)),
            None => None,
        }
    }
}

/// Outcome of translating one real winit focus event into runtime source ingress.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FocusDispatchReport {
    matched: usize,
    submitted: usize,
    fenced: usize,
    rejected: usize,
}

impl FocusDispatchReport {
    pub const fn matched(self) -> usize {
        self.matched
    }

    pub const fn submitted(self) -> usize {
        self.submitted
    }

    /// Registrations whose runtime inbox was already closed by retirement or shutdown.
    pub const fn fenced(self) -> usize {
        self.fenced
    }

    /// Open registrations that rejected ingress because a bounded queue limit was reached.
    pub const fn rejected(self) -> usize {
        self.rejected
    }
}

/// Process-lifetime native focus source registry.
///
/// The hub contains no `Application` or View callback. It stores only runtime-issued byte receivers,
/// allowing a target event loop to publish outside the portable kernel without bypassing current
/// Window-publication membership.
#[derive(Clone)]
pub struct FocusSourceHub {
    inner: Arc<FocusSourceHubInner>,
}

impl Default for FocusSourceHub {
    fn default() -> Self {
        Self::new()
    }
}

impl FocusSourceHub {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(FocusSourceHubInner {
                state: Mutex::new(FocusSourceHubState {
                    next_registration: 1,
                    registrations: HashMap::new(),
                }),
            }),
        }
    }

    /// Create a safe source value for `ViewCx::subscribe`.
    pub fn source(&self, generation: FocusSourceGeneration) -> FocusSource {
        FocusSource {
            hub: self.clone(),
            generation,
            descriptor: focus_source_descriptor(self.inner.identity(), generation),
        }
    }

    /// Translate a winit event and submit it to every active focus source for `window`.
    ///
    /// `None` means the event is not a focus event. The host should drain the Window's runtime
    /// subscriptions after a report with at least one successful submission.
    pub fn handle_window_event(
        &self,
        window: AppWindowId,
        event: &WindowEvent,
    ) -> Option<FocusDispatchReport> {
        let WindowEvent::Focused(focused) = event else {
            return None;
        };
        Some(self.dispatch_focus(window, *focused))
    }

    fn active_registration_count(&self) -> usize {
        self.inner.lock_state().registrations.len()
    }

    fn dispatch_focus(&self, window: AppWindowId, focused: bool) -> FocusDispatchReport {
        let receivers = self
            .inner
            .lock_state()
            .registrations
            .values()
            .filter(|registration| registration.window == window)
            .map(|registration| registration.receiver.clone())
            .collect::<Vec<_>>();
        let payload = Arc::<[u8]>::from([u8::from(focused)]);
        let mut report = FocusDispatchReport {
            matched: receivers.len(),
            ..FocusDispatchReport::default()
        };
        for receiver in receivers {
            match receiver.submit(payload.clone()) {
                Ok(()) => report.submitted = report.submitted.saturating_add(1),
                Err(error) => match error.kind() {
                    SourceSubmitErrorKind::Closed => {
                        report.fenced = report.fenced.saturating_add(1);
                    }
                    SourceSubmitErrorKind::Full { .. }
                    | SourceSubmitErrorKind::PayloadTooLarge { .. }
                    | SourceSubmitErrorKind::ByteCapacityExceeded { .. } => {
                        report.rejected = report.rejected.saturating_add(1);
                    }
                    _ => report.rejected = report.rejected.saturating_add(1),
                },
            }
        }
        report
    }
}

impl std::fmt::Debug for FocusSourceHub {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FocusSourceHub")
            .field("identity", &self.inner.identity())
            .field("active_registrations", &self.active_registration_count())
            .finish()
    }
}

/// Safe typed source value consumed by `ViewCx::subscribe`.
#[derive(Clone)]
pub struct FocusSource {
    hub: FocusSourceHub,
    generation: FocusSourceGeneration,
    descriptor: SourceDescriptor,
}

impl FocusSource {
    pub const fn generation(&self) -> FocusSourceGeneration {
        self.generation
    }
}

impl std::fmt::Debug for FocusSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FocusSource")
            .field("hub_identity", &self.hub.inner.identity())
            .field("generation", &self.generation)
            .finish()
    }
}

fn focus_source_config(hub_identity: u128, generation: FocusSourceGeneration) -> Arc<[u8]> {
    #[cfg(test)]
    FOCUS_SOURCE_CONFIG_BUILDS.with(|builds| builds.set(builds.get().saturating_add(1)));

    let mut config = [0_u8; 24];
    config[..16].copy_from_slice(&hub_identity.to_be_bytes());
    config[16..].copy_from_slice(&generation.value().to_be_bytes());
    Arc::from(config)
}

#[cfg(test)]
fn focus_source_config_builds() -> usize {
    FOCUS_SOURCE_CONFIG_BUILDS.with(Cell::get)
}

fn focus_source_descriptor(
    hub_identity: u128,
    generation: FocusSourceGeneration,
) -> SourceDescriptor {
    SourceDescriptor::for_codec::<FocusSource>(
        SourceDriverKind::Send,
        focus_source_config(hub_identity, generation),
    )
}

impl SourceCodec for FocusSource {
    type Event = bool;
    const KIND: SourceKindId = FOCUS_SOURCE_KIND;
    const SCHEMA: u32 = FOCUS_SOURCE_SCHEMA;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        match payload.as_ref() {
            [focused] => Ok(*focused != 0),
            _ => Err(SourceDecodeError::new(
                "expected one canonical native focus byte",
            )),
        }
    }
}

// SAFETY: `descriptor` carries this codec's fixed identity, the send lane, the live hub identity,
// and the caller's native binding generation. Activation submits a driver retaining an idempotent
// RAII unregister guard before publishing the receiver into the hub. The guard also unregisters
// if the executor drops the driver during activation. The hub emits exactly one byte and `decode`
// is total.
unsafe impl WindowSubscriptionSource for FocusSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        focus_source_config(self.hub.inner.identity(), self.generation)
    }

    fn descriptor(&self) -> SourceDescriptor {
        self.descriptor.clone()
    }

    fn activate(
        self,
        activation: WindowSubscriptionActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let window = activation.window();
        let control = Arc::new(RegistrationControl::new());
        let cleanup = RegistrationCleanup {
            hub: self.hub.inner.clone(),
            control: control.clone(),
        };
        let activated = activation
            .into_send()?
            .submit_unregister(move || async move {
                cleanup.unregister();
                Ok::<_, SubscriptionUnregisterError>(())
            })?;
        let receiver = activated.receiver();

        // The driver owns the complete unregister path before the receiver enters the shared hub.
        self.hub
            .inner
            .activate_registration(control, window, receiver)?;
        Ok(activated.finish())
    }
}

struct FocusSourceHubInner {
    state: Mutex<FocusSourceHubState>,
}

impl FocusSourceHubInner {
    fn identity(&self) -> u128 {
        self as *const Self as usize as u128
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, FocusSourceHubState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn activate_registration(
        &self,
        control: Arc<RegistrationControl>,
        window: AppWindowId,
        receiver: SourceReceiver,
    ) -> Result<(), SourceActivationError> {
        let mut phase = control.lock_phase();
        if !matches!(*phase, RegistrationPhase::Installing) {
            return Err(SourceActivationError::new(
                "the focus source was unregistered before activation committed",
            ));
        }

        let mut state = self.lock_state();
        let registration = RegistrationId(state.next_registration);
        let Some(next_registration) = state.next_registration.checked_add(1) else {
            return Err(SourceActivationError::new(
                "the focus source registration identity space was exhausted",
            ));
        };
        state.registrations.try_reserve(1).map_err(|_| {
            SourceActivationError::new("unable to reserve native focus source registration state")
        })?;
        state.next_registration = next_registration;
        let replaced = state
            .registrations
            .insert(registration, FocusRegistration { window, receiver });
        debug_assert!(replaced.is_none());
        *phase = RegistrationPhase::Active(registration);
        Ok(())
    }

    fn remove_registration(&self, registration: RegistrationId) {
        self.lock_state().registrations.remove(&registration);
    }
}

struct FocusSourceHubState {
    next_registration: u64,
    registrations: HashMap<RegistrationId, FocusRegistration>,
}

struct FocusRegistration {
    window: AppWindowId,
    receiver: SourceReceiver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RegistrationId(u64);

struct RegistrationControl {
    phase: Mutex<RegistrationPhase>,
}

impl RegistrationControl {
    fn new() -> Self {
        Self {
            phase: Mutex::new(RegistrationPhase::Installing),
        }
    }

    fn lock_phase(&self) -> std::sync::MutexGuard<'_, RegistrationPhase> {
        self.phase
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

enum RegistrationPhase {
    Installing,
    Active(RegistrationId),
    Unregistered,
}

struct RegistrationCleanup {
    hub: Arc<FocusSourceHubInner>,
    control: Arc<RegistrationControl>,
}

impl RegistrationCleanup {
    fn unregister(&self) {
        let registration = {
            let mut phase = self.control.lock_phase();
            match std::mem::replace(&mut *phase, RegistrationPhase::Unregistered) {
                RegistrationPhase::Active(registration) => Some(registration),
                RegistrationPhase::Installing | RegistrationPhase::Unregistered => None,
            }
        };
        if let Some(registration) = registration {
            self.hub.remove_registration(registration);
        }
    }
}

impl Drop for RegistrationCleanup {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_descriptor_covers_hub_identity_and_native_generation() {
        let first = FocusSourceHub::new();
        let second = FocusSourceHub::new();

        let first_initial = first.source(FocusSourceGeneration::INITIAL);
        let first_next = first.source(FocusSourceGeneration::new(1));
        let second_initial = second.source(FocusSourceGeneration::INITIAL);

        assert_eq!(FocusSource::KIND, FOCUS_SOURCE_KIND);
        assert_eq!(FocusSource::SCHEMA, FOCUS_SOURCE_SCHEMA);
        let builds_before_descriptors = focus_source_config_builds();
        assert_eq!(first_initial.descriptor(), first_initial.descriptor());
        assert_eq!(
            focus_source_config_builds(),
            builds_before_descriptors,
            "descriptor clones the source-cached configuration without rebuilding it"
        );
        assert_ne!(first_initial.descriptor(), first_next.descriptor());
        assert_ne!(first_initial.descriptor(), second_initial.descriptor());
        assert_eq!(first_initial.canonical_config().len(), 24);
    }

    #[test]
    fn maps_only_real_winit_focus_events() {
        let hub = FocusSourceHub::new();
        let window = AppWindowId::default();

        let focused = hub
            .handle_window_event(window, &WindowEvent::Focused(true))
            .expect("Focused must map to the native focus source");
        assert_eq!(focused, FocusDispatchReport::default());
        assert!(
            hub.handle_window_event(window, &WindowEvent::CloseRequested)
                .is_none()
        );
    }

    #[test]
    fn unregister_before_activation_prevents_registration_resurrection() {
        let hub = FocusSourceHub::new();
        let control = Arc::new(RegistrationControl::new());
        let cleanup = RegistrationCleanup {
            hub: hub.inner.clone(),
            control: control.clone(),
        };

        cleanup.unregister();
        assert!(matches!(
            *control.lock_phase(),
            RegistrationPhase::Unregistered
        ));
        assert_eq!(hub.active_registration_count(), 0);
    }
}
