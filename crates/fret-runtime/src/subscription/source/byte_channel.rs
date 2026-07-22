use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::subscription::SubscriptionUnregisterError;

use super::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
    SourceDecodeError, SourceDriverKind, SourceKindId, SourceReceiver, SourceSubmitError,
    SourceSubmitErrorKind,
};

const BYTE_CHANNEL_SOURCE_KIND: SourceKindId =
    SourceKindId::from_u128(0x7c10_03b3_2c2e_4ddb_8dc4_15b0_d92e_356b);
const BYTE_CHANNEL_SOURCE_SCHEMA: u32 = 1;
static NEXT_BYTE_CHANNEL_SERIAL: AtomicU64 = AtomicU64::new(1);

/// Create one safe, bounded byte source and its thread-safe sender.
///
/// The source can be subscribed exactly once. Calls to [`ByteChannelSender::try_send`] before the
/// source activates are rejected rather than buffered outside runtime accounting.
pub fn byte_channel() -> (ByteChannelSender, ByteChannelSource) {
    let serial = NEXT_BYTE_CHANNEL_SERIAL
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current.checked_add(1)
        })
        .expect("byte channel identity overflow requires process restart");
    let hub = Arc::new(ByteChannelHub::new(serial));
    (
        ByteChannelSender { hub: hub.clone() },
        ByteChannelSource { hub: Some(hub) },
    )
}

/// Thread-safe producer for a runtime-bounded byte source.
#[derive(Clone)]
pub struct ByteChannelSender {
    hub: Arc<ByteChannelHub>,
}

impl ByteChannelSender {
    /// Submit one payload without blocking.
    ///
    /// Rejection returns the same payload through [`SourceSubmitError::into_payload`].
    pub fn try_send(&self, payload: impl Into<Arc<[u8]>>) -> Result<(), SourceSubmitError> {
        let payload = payload.into();
        let receiver = match self.hub.receiver() {
            Ok(receiver) => receiver,
            Err(kind) => return Err(SourceSubmitError::new(kind, payload)),
        };
        receiver.submit(payload)
    }
}

impl std::fmt::Debug for ByteChannelSender {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ByteChannelSender")
            .field("state", &self.hub.state_name())
            .finish_non_exhaustive()
    }
}

/// Safe Entity-owned byte source consumed by `UpdateCx::subscribe`.
pub struct ByteChannelSource {
    hub: Option<Arc<ByteChannelHub>>,
}

impl std::fmt::Debug for ByteChannelSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ByteChannelSource")
            .field(
                "state",
                &self.hub.as_ref().map_or("consumed", |hub| hub.state_name()),
            )
            .finish_non_exhaustive()
    }
}

impl Drop for ByteChannelSource {
    fn drop(&mut self) {
        if let Some(hub) = self.hub.take() {
            hub.close();
        }
    }
}

impl SourceCodec for ByteChannelSource {
    type Event = Arc<[u8]>;
    const KIND: SourceKindId = BYTE_CHANNEL_SOURCE_KIND;
    const SCHEMA: u32 = BYTE_CHANNEL_SOURCE_SCHEMA;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(payload)
    }
}

// SAFETY: the runtime owns this implementation. Its codec identity is fixed, its config includes
// the exact hub identity, and activation cannot publish a receiver until the Send unregister
// driver is executor-reachable. The shared installation fence prevents a cleanup-winning race from
// installing late ingress, and SourceReceiver enforces all message and byte bounds.
unsafe impl Source for ByteChannelSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        let hub = self
            .hub
            .as_ref()
            .expect("an unconsumed byte channel source retains its hub");
        Arc::from(hub.serial.to_be_bytes())
    }

    fn activate(
        mut self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let hub = self
            .hub
            .take()
            .expect("a byte channel source activates exactly once");
        let mut installation = ByteChannelInstallation::begin(hub.clone())?;
        let cleanup = ByteChannelCleanup(hub.clone());
        let activated = activation
            .into_send()?
            .submit_unregister(move || async move {
                drop(cleanup);
                Ok::<_, SubscriptionUnregisterError>(())
            })?;
        installation.install(activated.receiver())?;
        let receipt = activated.finish();
        installation.commit();
        Ok(receipt)
    }
}

struct ByteChannelHub {
    serial: u64,
    state: Mutex<ByteChannelState>,
}

impl ByteChannelHub {
    fn new(serial: u64) -> Self {
        Self {
            serial,
            state: Mutex::new(ByteChannelState::Inactive),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, ByteChannelState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn begin_activation(&self) -> Result<(), SourceActivationError> {
        let mut state = self.lock_state();
        match &*state {
            ByteChannelState::Inactive => {
                *state = ByteChannelState::Installing;
                Ok(())
            }
            ByteChannelState::Installing | ByteChannelState::Active(_) => Err(
                SourceActivationError::new("the byte channel source is already active"),
            ),
            ByteChannelState::Closed => Err(SourceActivationError::new(
                "the byte channel source was closed before activation",
            )),
        }
    }

    fn install(&self, receiver: SourceReceiver) -> Result<(), SourceActivationError> {
        let mut state = self.lock_state();
        if matches!(*state, ByteChannelState::Installing) {
            *state = ByteChannelState::Active(receiver);
            return Ok(());
        }
        drop(state);
        drop(receiver);
        Err(SourceActivationError::new(
            "the byte channel source was unregistered before activation committed",
        ))
    }

    fn receiver(&self) -> Result<SourceReceiver, SourceSubmitErrorKind> {
        match &*self.lock_state() {
            ByteChannelState::Inactive | ByteChannelState::Installing => {
                Err(SourceSubmitErrorKind::Inactive)
            }
            ByteChannelState::Active(receiver) => Ok(receiver.clone()),
            ByteChannelState::Closed => Err(SourceSubmitErrorKind::Closed),
        }
    }

    fn close(&self) {
        let previous = {
            let mut state = self.lock_state();
            std::mem::replace(&mut *state, ByteChannelState::Closed)
        };
        drop(previous);
    }

    fn state_name(&self) -> &'static str {
        match &*self.lock_state() {
            ByteChannelState::Inactive => "inactive",
            ByteChannelState::Installing => "installing",
            ByteChannelState::Active(_) => "active",
            ByteChannelState::Closed => "closed",
        }
    }
}

struct ByteChannelCleanup(Arc<ByteChannelHub>);

impl Drop for ByteChannelCleanup {
    fn drop(&mut self) {
        self.0.close();
    }
}

enum ByteChannelState {
    Inactive,
    Installing,
    Active(SourceReceiver),
    Closed,
}

struct ByteChannelInstallation {
    hub: Arc<ByteChannelHub>,
    committed: bool,
}

impl ByteChannelInstallation {
    fn begin(hub: Arc<ByteChannelHub>) -> Result<Self, SourceActivationError> {
        hub.begin_activation()?;
        Ok(Self {
            hub,
            committed: false,
        })
    }

    fn install(&self, receiver: SourceReceiver) -> Result<(), SourceActivationError> {
        self.hub.install(receiver)
    }

    fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for ByteChannelInstallation {
    fn drop(&mut self) {
        if !self.committed {
            self.hub.close();
        }
    }
}
