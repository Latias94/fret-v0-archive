use std::cell::Cell;
use std::sync::Arc;

use super::source::{Source, SourceDecodeError, SourceFailurePhase};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtensionSubscriptionPanicPhase {
    Decode,
    Callback,
}

type ExtensionEventDispatch = Box<
    dyn FnMut(
            Arc<[u8]>,
            &Cell<Option<ExtensionSubscriptionPanicPhase>>,
        ) -> Result<(), SourceDecodeError>
        + 'static,
>;

/// Main-thread-only typed route from one code-free source payload into Extension-owned code.
pub(crate) struct ExtensionSubscriptionRoute {
    dispatch: ExtensionEventDispatch,
    panic_phase: Cell<Option<ExtensionSubscriptionPanicPhase>>,
}

impl ExtensionSubscriptionRoute {
    pub(crate) fn new<S, C>(mut callback: C) -> Self
    where
        S: Source,
        C: FnMut(S::Event) + 'static,
    {
        Self {
            dispatch: Box::new(move |payload, panic_phase| {
                panic_phase.set(Some(ExtensionSubscriptionPanicPhase::Decode));
                let event = match S::decode(payload) {
                    Ok(event) => event,
                    Err(error) => {
                        panic_phase.set(None);
                        return Err(error);
                    }
                };
                panic_phase.set(Some(ExtensionSubscriptionPanicPhase::Callback));
                callback(event);
                panic_phase.set(None);
                Ok(())
            }),
            panic_phase: Cell::new(None),
        }
    }

    pub(crate) fn dispatch(&mut self, payload: Arc<[u8]>) -> Result<(), SourceDecodeError> {
        self.panic_phase.set(None);
        (self.dispatch)(payload, &self.panic_phase)
    }

    pub(crate) fn panic_failure(&self) -> Option<(SourceFailurePhase, &'static str)> {
        match self.panic_phase.get()? {
            ExtensionSubscriptionPanicPhase::Decode => Some((
                SourceFailurePhase::Decode,
                "the Extension source decoder panicked",
            )),
            ExtensionSubscriptionPanicPhase::Callback => Some((
                SourceFailurePhase::Callback,
                "the Extension source callback panicked",
            )),
        }
    }
}
