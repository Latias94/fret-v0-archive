use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use crate::application::Application;
use crate::extension::{ExtensionFailure, ExtensionId, ExtensionSessionCx, LocalContributionKey};
use crate::owner::CodeOrigin;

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
            &mut Application,
            ExtensionId,
            LocalContributionKey,
            CodeOrigin,
        ) -> Result<(), ExtensionSubscriptionDispatchError>
        + 'static,
>;

pub(crate) enum ExtensionSubscriptionDispatchError {
    Decode(SourceDecodeError),
    Callback(ExtensionFailure),
}

struct DropIsolatedExtensionCallback<C> {
    callback: Option<C>,
}

impl<C> DropIsolatedExtensionCallback<C> {
    fn new(callback: C) -> Self {
        Self {
            callback: Some(callback),
        }
    }

    fn callback_mut(&mut self) -> &mut C {
        self.callback
            .as_mut()
            .expect("a live Extension Subscription route retains its callback")
    }
}

impl<C> Drop for DropIsolatedExtensionCallback<C> {
    fn drop(&mut self) {
        let Some(callback) = self.callback.take() else {
            return;
        };
        let was_panicking = std::thread::panicking();
        let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(callback))) else {
            return;
        };
        if was_panicking {
            std::mem::forget(panic);
        } else {
            resume_unwind(panic);
        }
    }
}

impl ExtensionSubscriptionDispatchError {
    pub(crate) const fn phase(&self) -> SourceFailurePhase {
        match self {
            Self::Decode(_) => SourceFailurePhase::Decode,
            Self::Callback(_) => SourceFailurePhase::Callback,
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::Decode(error) => error.message().to_owned(),
            Self::Callback(error) => error.to_string(),
        }
    }
}

/// Main-thread-only typed route from one code-free source payload into Extension-owned code.
pub(crate) struct ExtensionSubscriptionRoute {
    dispatch: ExtensionEventDispatch,
    panic_phase: Cell<Option<ExtensionSubscriptionPanicPhase>>,
}

impl ExtensionSubscriptionRoute {
    pub(crate) fn new<S, C>(callback: C) -> Self
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let mut callback = DropIsolatedExtensionCallback::new(callback);
        Self {
            dispatch: Box::new(
                move |payload, panic_phase, app, extension, local_key, origin| {
                    panic_phase.set(Some(ExtensionSubscriptionPanicPhase::Decode));
                    let event = match S::decode(payload) {
                        Ok(event) => event,
                        Err(error) => {
                            panic_phase.set(None);
                            return Err(ExtensionSubscriptionDispatchError::Decode(error));
                        }
                    };
                    panic_phase.set(Some(ExtensionSubscriptionPanicPhase::Callback));
                    let mut cx = ExtensionSessionCx::new(app, extension, local_key, origin);
                    let result = callback.callback_mut()(event, &mut cx);
                    panic_phase.set(None);
                    result.map_err(ExtensionSubscriptionDispatchError::Callback)
                },
            ),
            panic_phase: Cell::new(None),
        }
    }

    pub(crate) fn dispatch(
        &mut self,
        app: &mut Application,
        extension: ExtensionId,
        local_key: LocalContributionKey,
        origin: CodeOrigin,
        payload: Arc<[u8]>,
    ) -> Result<(), ExtensionSubscriptionDispatchError> {
        self.panic_phase.set(None);
        (self.dispatch)(
            payload,
            &self.panic_phase,
            app,
            extension,
            local_key,
            origin,
        )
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
