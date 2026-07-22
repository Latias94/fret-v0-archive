use std::sync::Arc;

use fret_ui::window_subscription::{
    SourceActivationError, SourceActivationReceipt, SourceDecodeError, SourceDescriptor,
    SourceDriverKind, SourceKindId, WindowSubscriptionActivation, WindowSubscriptionSource,
};

mod wasm;

const DOCUMENT_VISIBILITY_SOURCE_KIND: SourceKindId =
    SourceKindId::from_u128(0x7d36_8c21_4b84_4f87_a4ef_9d32_82be_4d91);
const DOCUMENT_VISIBILITY_SCHEMA: u32 = 1;
const VISIBLE_PAYLOAD: u8 = 0;
const HIDDEN_PAYLOAD: u8 = 1;

/// Monotonic identity of the browser `Document` or host event hub used by a source.
///
/// A host must allocate a new generation before replacing the event target within one runtime.
/// Full page reload naturally starts a new runtime and may restart the counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentGeneration(u64);

impl DocumentGeneration {
    pub const INITIAL: Self = Self(1);

    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Browser document visibility delivered by [`DocumentVisibilitySource`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentVisibility {
    Visible,
    Hidden,
}

impl DocumentVisibility {
    const fn from_hidden(hidden: bool) -> Self {
        if hidden { Self::Hidden } else { Self::Visible }
    }

    fn canonical_payload(self) -> Arc<[u8]> {
        let byte = match self {
            Self::Visible => VISIBLE_PAYLOAD,
            Self::Hidden => HIDDEN_PAYLOAD,
        };
        Arc::from([byte])
    }

    fn decode(payload: &[u8]) -> Result<Self, SourceDecodeError> {
        match payload {
            [VISIBLE_PAYLOAD] => Ok(Self::Visible),
            [HIDDEN_PAYLOAD] => Ok(Self::Hidden),
            _ => Err(SourceDecodeError::new(
                "expected one canonical document visibility byte",
            )),
        }
    }
}

/// Browser-owned factory for document visibility sources.
///
/// The hub keeps executor infrastructure out of ordinary View values. Its allocation identity and
/// the caller-provided generation jointly define exact source reuse.
#[derive(Clone)]
pub struct DocumentVisibilityHub {
    inner: Arc<DocumentVisibilityHubInner>,
}

impl Default for DocumentVisibilityHub {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentVisibilityHub {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(DocumentVisibilityHubInner),
        }
    }

    /// Create a safe source value for `ViewCx::subscribe`.
    pub fn source(&self, generation: DocumentGeneration) -> DocumentVisibilitySource {
        DocumentVisibilitySource {
            hub: self.clone(),
            generation,
            descriptor: source_descriptor(self.inner.identity(), generation),
        }
    }
}

impl std::fmt::Debug for DocumentVisibilityHub {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DocumentVisibilityHub")
            .field("identity", &self.inner.identity())
            .finish_non_exhaustive()
    }
}

struct DocumentVisibilityHubInner;

impl DocumentVisibilityHubInner {
    fn identity(&self) -> u128 {
        self as *const Self as usize as u128
    }
}

/// Safe placement-local source for the browser document's `visibilitychange` event.
#[derive(Clone)]
pub struct DocumentVisibilitySource {
    hub: DocumentVisibilityHub,
    generation: DocumentGeneration,
    descriptor: SourceDescriptor,
}

impl DocumentVisibilitySource {
    pub const fn generation(&self) -> DocumentGeneration {
        self.generation
    }
}

impl std::fmt::Debug for DocumentVisibilitySource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DocumentVisibilitySource")
            .field("hub_identity", &self.hub.inner.identity())
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

fn source_descriptor(hub_identity: u128, generation: DocumentGeneration) -> SourceDescriptor {
    let mut config = [0_u8; 24];
    config[..16].copy_from_slice(&hub_identity.to_be_bytes());
    config[16..].copy_from_slice(&generation.get().to_be_bytes());
    SourceDescriptor::new(
        DOCUMENT_VISIBILITY_SOURCE_KIND,
        DOCUMENT_VISIBILITY_SCHEMA,
        SourceDriverKind::Local,
        Arc::from(config),
    )
}

// SAFETY: the descriptor includes the complete hub identity, event-target generation, and local
// driver lane. The wasm adapter submits an unregister driver before installing its DOM listener,
// removes the exact callback on cancellation, and emits only payloads accepted by `decode`.
unsafe impl WindowSubscriptionSource for DocumentVisibilitySource {
    type Event = DocumentVisibility;

    fn descriptor(&self) -> SourceDescriptor {
        self.descriptor.clone()
    }

    fn activate(
        self,
        activation: WindowSubscriptionActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        wasm::activate(self.hub.inner.clone(), activation)
    }

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        DocumentVisibility::decode(&payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_identity_and_document_generation_participate_in_exact_source_reuse() {
        let first = source_descriptor(11, DocumentGeneration::new(7));
        let same = source_descriptor(11, DocumentGeneration::new(7));
        let replacement_generation = source_descriptor(11, DocumentGeneration::new(8));
        let replacement_hub = source_descriptor(12, DocumentGeneration::new(7));

        assert_eq!(first, same);
        assert_ne!(first, replacement_generation);
        assert_ne!(first, replacement_hub);
        assert_eq!(&first.canonical_config()[..16], 11_u128.to_be_bytes());
        assert_eq!(&first.canonical_config()[16..], 7_u64.to_be_bytes());
    }

    #[test]
    fn canonical_visibility_payloads_decode_without_panicking() {
        assert_eq!(
            DocumentVisibility::from_hidden(false).canonical_payload(),
            Arc::<[u8]>::from([VISIBLE_PAYLOAD])
        );
        assert_eq!(
            DocumentVisibility::from_hidden(true).canonical_payload(),
            Arc::<[u8]>::from([HIDDEN_PAYLOAD])
        );
        assert_eq!(
            DocumentVisibility::decode(&[VISIBLE_PAYLOAD]),
            Ok(DocumentVisibility::Visible)
        );
        assert_eq!(
            DocumentVisibility::decode(&[HIDDEN_PAYLOAD]),
            Ok(DocumentVisibility::Hidden)
        );
        assert_eq!(
            DocumentVisibility::decode(&[]),
            Err(SourceDecodeError::new(
                "expected one canonical document visibility byte"
            ))
        );
    }
}
