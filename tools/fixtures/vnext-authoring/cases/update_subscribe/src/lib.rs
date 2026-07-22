use fret_runtime::subscription::{Subscription, SubscriptionError};
use fret_runtime::UpdateCx;

use crate::entity_source_adapter::ExampleSource;

pub struct ExampleState {
    pub subscription: Option<Subscription>,
    pub value: u32,
}

pub fn start(
    state: &mut ExampleState,
    cx: &mut UpdateCx<'_, ExampleState>,
) -> Result<(), SubscriptionError> {
    state.subscription = Some(cx.subscribe(
        "example source",
        ExampleSource,
        |state, value, _cx| state.value = value,
    )?);
    Ok(())
}
