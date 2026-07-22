use std::sync::Arc;

use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceDecodeError,
    SourceDescriptor, SourceDriverKind, SourceKindId,
};
use fret_ui::ViewCx;

const IMPERATIVE_SOURCE: SourceKindId =
    SourceKindId::from_u128(0xaadc_faae_0b1b_426a_b6fd_50cf_e762_9b33);

pub struct ImperativeSource;

unsafe impl Source for ImperativeSource {
    type Event = ();

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor::new(IMPERATIVE_SOURCE, 1, SourceDriverKind::Send, Arc::from([]))
    }

    fn activate(
        self,
        _activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        Err(SourceActivationError::new("compile-only source"))
    }

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    cx.subscribe("forbidden", ImperativeSource, |_view, (), _cx| {});
}
