use std::sync::Arc;

use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceDecodeError,
    SourceDescriptor, SourceDriverKind, SourceKindId,
};
use fret_runtime::subscription::SubscriptionUnregisterError;

const EXAMPLE_SOURCE: SourceKindId =
    SourceKindId::from_u128(0xf27d_c24a_0925_4b85_bf34_f102_07f2_5e28);

pub(crate) struct ExampleSource;

// SAFETY: this compile fixture submits the unregister driver before obtaining a receiver and
// accepts only its canonical four-byte payload.
unsafe impl Source for ExampleSource {
    type Event = u32;

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor::new(EXAMPLE_SOURCE, 1, SourceDriverKind::Send, Arc::from([]))
    }

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        let activated = activation
            .into_send()?
            .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
        let _receiver = activated.receiver();
        Ok(activated.finish())
    }

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        let bytes: [u8; 4] = payload
            .as_ref()
            .try_into()
            .map_err(|_| SourceDecodeError::new("expected one canonical u32 payload"))?;
        Ok(u32::from_be_bytes(bytes))
    }
}
