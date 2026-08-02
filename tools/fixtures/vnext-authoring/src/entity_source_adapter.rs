use std::sync::Arc;

use fret_runtime::subscription::SubscriptionUnregisterError;
use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
    SourceDecodeError, SourceDriverKind, SourceKindId,
};

const EXAMPLE_SOURCE: SourceKindId =
    SourceKindId::from_u128(0xf27d_c24a_0925_4b85_bf34_f102_07f2_5e28);

pub(crate) struct ExampleSource;

impl SourceCodec for ExampleSource {
    type Event = u32;
    const KIND: SourceKindId = EXAMPLE_SOURCE;
    const SCHEMA: u32 = 1;

    fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        let bytes: [u8; 4] = payload
            .as_ref()
            .try_into()
            .map_err(|_| SourceDecodeError::new("expected one canonical u32 payload"))?;
        Ok(u32::from_be_bytes(bytes))
    }
}

// SAFETY: this compile fixture submits the unregister driver before obtaining a receiver and
// accepts only its canonical four-byte payload.
unsafe impl Source for ExampleSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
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
}
