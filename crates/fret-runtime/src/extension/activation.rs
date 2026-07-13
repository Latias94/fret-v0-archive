use crate::application::Application;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::handler::{HandlerCx, HandlerError, HandlerId, HandlerRoute};
use crate::owner::{CodeOrigin, OwnerError};

use super::{ContributionId, ExtensionContributionKind, ExtensionError, ExtensionId};

/// A capability for activating one exact committed Extension generation.
///
/// The runtime creates this value only after the contribution snapshot is visible. Its private
/// origin binds activation to the owner generation opened by that commit, so a ticket retained
/// across replacement cannot install old code into the replacement owner.
#[must_use = "an Extension activation ticket grants access only while its generation is live"]
pub struct ExtensionActivation {
    extension: ExtensionId,
    origin: CodeOrigin,
    revision: u64,
}

impl ExtensionActivation {
    pub(crate) const fn new(extension: ExtensionId, origin: CodeOrigin, revision: u64) -> Self {
        Self {
            extension,
            origin,
            revision,
        }
    }

    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Opaque owner generation used by census and teardown diagnostics.
    pub const fn owner(&self) -> crate::owner::OwnerId {
        self.origin.owner()
    }
}

impl std::fmt::Debug for ExtensionActivation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionActivation")
            .field("extension", &self.extension)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

/// Post-commit capabilities available to one exact Extension generation.
///
/// This context deliberately exposes neither [`Application`] nor [`CodeOrigin`]. Each operation
/// revalidates the generation and consumes only a capability declared by the inert registrar.
pub struct ExtensionActivationCx<'a> {
    app: &'a mut Application,
    extension: ExtensionId,
    origin: CodeOrigin,
    registered_handlers: Vec<HandlerId>,
}

impl ExtensionActivationCx<'_> {
    pub fn register_handler(
        &mut self,
        contribution: ContributionId,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>) + 'static,
    ) -> Result<HandlerId, ExtensionActivationError> {
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                contribution,
                ExtensionContributionKind::Handler,
            )?;

        match self.app.register_handler_from(self.origin, route, handler) {
            Ok(handler) => {
                let binding = {
                    self.app
                        .runtime()
                        .extensions
                        .borrow_mut()
                        .bind_handler_capability(self.extension, self.origin, contribution, handler)
                };
                if let Err(error) = binding {
                    self.app
                        .runtime()
                        .extensions
                        .borrow_mut()
                        .release_unbound_capability(self.extension, self.origin, contribution);
                    let _ = self.app.unregister_handler_from(handler);
                    return Err(error.into());
                }
                self.registered_handlers.push(handler);
                Ok(handler)
            }
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, contribution);
                Err(error.into())
            }
        }
    }
}

impl Application {
    /// Run post-commit activation for one exact Extension owner generation.
    ///
    /// Activation is intentionally outside the rollback-capable graph transaction. The context
    /// limits what can become live and every operation remains owner/epoch attributed.
    pub fn activate_extension<R>(
        &mut self,
        activation: ExtensionActivation,
        activate: impl FnOnce(&mut ExtensionActivationCx<'_>) -> Result<R, ExtensionActivationError>,
    ) -> Result<R, ExtensionActivationError> {
        self.require_user_dispatch_open()?;
        {
            let ledger = self.runtime().extensions.borrow();
            ledger.validate_activation(activation.extension, activation.origin)?;
        }
        self.validate_origin(activation.origin)?;

        let active = self.runtime().register_static_code(
            activation.origin,
            crate::census::CodeCarrierKind::ActiveExecution,
            "Extension activation",
        );

        let mut cx = ExtensionActivationCx {
            app: self,
            extension: activation.extension,
            origin: activation.origin,
            registered_handlers: Vec::new(),
        };
        let result = catch_unwind(AssertUnwindSafe(|| activate(&mut cx)));
        let registered_handlers = std::mem::take(&mut cx.registered_handlers);
        drop(cx);
        drop(active);
        match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => {
                self.runtime()
                    .request_restart(super::ExtensionRestartReason::ActivationFailed {
                        extension: activation.extension,
                    });
                self.cleanup_failed_extension_activation(registered_handlers);
                Err(error)
            }
            Err(panic) => {
                self.runtime()
                    .request_restart(super::ExtensionRestartReason::ActivationPanic {
                        extension: activation.extension,
                    });
                self.cleanup_failed_extension_activation(registered_handlers);
                resume_unwind(panic)
            }
        }
    }

    fn cleanup_failed_extension_activation(&mut self, handlers: Vec<HandlerId>) {
        for handler in handlers.into_iter().rev() {
            self.runtime()
                .extensions
                .borrow_mut()
                .release_handler_capability(handler);
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                let _ = self.unregister_handler_from(handler);
            })) {
                std::mem::forget(panic);
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionActivationError {
    #[error(transparent)]
    Runtime(#[from] crate::restart::RuntimeEntryError),
    #[error(transparent)]
    Extension(#[from] ExtensionError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error(transparent)]
    Handler(#[from] HandlerError),
}
