use std::sync::Arc;

use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
    SourceDecodeError, SourceDriverKind, SourceKindId,
};
use fret_ui::ViewCx;

const IMPERATIVE_SOURCE: SourceKindId =
    SourceKindId::from_u128(0xaadc_faae_0b1b_426a_b6fd_50cf_e762_9b33);

pub struct ImperativeSource;

impl SourceCodec for ImperativeSource {
    type Event = ();
    const KIND: SourceKindId = IMPERATIVE_SOURCE;
    const SCHEMA: u32 = 1;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

unsafe impl Source for ImperativeSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([])
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        Err(SourceActivationError::new("compile-only source"))
    }
}

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    cx.subscribe("forbidden", ImperativeSource, |_view, (), _cx| {});
}
