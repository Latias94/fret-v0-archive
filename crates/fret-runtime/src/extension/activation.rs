use crate::application::Application;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::handler::{HandlerCx, HandlerError, HandlerId, HandlerRoute};
use crate::owner::{CodeOrigin, OwnerError};
#[cfg(test)]
use crate::subscription::SubscriptionTicket;
use crate::subscription::source::Source;
use crate::subscription::{Subscription, SubscriptionError, SubscriptionId};
use crate::task::{Task, TaskError, TaskId, TaskTicket, dispose_panic_payload};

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
    registered: Vec<ActivatedRuntimeCapability>,
}

enum ActivatedRuntimeCapability {
    Handler(HandlerId),
    Task(TaskId),
    Subscription(SubscriptionId),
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
                self.registered
                    .push(ActivatedRuntimeCapability::Handler(handler));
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

    pub fn register_task<T: Send + 'static>(
        &mut self,
        contribution: ContributionId,
        label: &'static str,
    ) -> Result<(Task, TaskTicket<T>), ExtensionActivationError> {
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                contribution,
                ExtensionContributionKind::Task,
            )?;

        let (task, ticket) = match self.app.register_task_from(self.origin, label) {
            Ok(task) => task,
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, contribution);
                return Err(error.into());
            }
        };
        let retention = task.retain_for_runtime();
        let binding = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_task_capability(
                self.extension,
                self.origin,
                contribution,
                task.id(),
                retention,
            );
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, contribution);
            task.cancel();
            drop(ticket);
            drop(task);
            let _ = self.app.poll_async_work();
            return Err(error.into());
        }
        self.registered
            .push(ActivatedRuntimeCapability::Task(task.id()));
        Ok((task, ticket))
    }

    pub fn register_subscription<S, C>(
        &mut self,
        contribution: ContributionId,
        label: &'static str,
        source: S,
        callback: C,
    ) -> Result<Subscription, ExtensionActivationError>
    where
        S: Source,
        C: FnMut(S::Event) + 'static,
    {
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                contribution,
                ExtensionContributionKind::Subscription,
            )?;

        let subscription = match self.app.start_extension_subscription(
            self.extension,
            contribution,
            self.origin,
            label,
            source,
            callback,
        ) {
            Ok(subscription) => subscription,
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, contribution);
                return Err(error.into());
            }
        };
        let retention = subscription.retain_for_runtime();
        let binding = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_subscription_capability(
                self.extension,
                self.origin,
                contribution,
                subscription.id(),
                retention,
            );
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, contribution);
            subscription.cancel();
            drop(subscription);
            let _ = self.app.poll_async_work();
            return Err(error.into());
        }
        self.registered
            .push(ActivatedRuntimeCapability::Subscription(subscription.id()));
        Ok(subscription)
    }

    #[cfg(test)]
    pub(crate) fn register_subscription_ticket_for_test(
        &mut self,
        contribution: ContributionId,
        label: &'static str,
    ) -> Result<(Subscription, SubscriptionTicket), ExtensionActivationError> {
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                contribution,
                ExtensionContributionKind::Subscription,
            )?;

        let (subscription, ticket) = match self.app.register_subscription_from(self.origin, label) {
            Ok(subscription) => subscription,
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, contribution);
                return Err(error.into());
            }
        };
        let retention = subscription.retain_for_runtime();
        let binding = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_subscription_capability(
                self.extension,
                self.origin,
                contribution,
                subscription.id(),
                retention,
            );
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, contribution);
            subscription.cancel();
            drop(ticket);
            drop(subscription);
            let _ = self.app.poll_async_work();
            return Err(error.into());
        }
        self.registered
            .push(ActivatedRuntimeCapability::Subscription(subscription.id()));
        Ok((subscription, ticket))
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
        let admission = self.runtime().extensions.borrow_mut().begin_activation(
            activation.extension,
            activation.origin,
            fret_core::time::Instant::now(),
        );
        if let Err(error) = admission {
            if matches!(error, ExtensionError::ActivationDeadlineExceeded { .. }) {
                self.runtime().request_restart(
                    super::ExtensionRestartReason::ActivationDeadlineExceeded {
                        extensions: vec![activation.extension],
                    },
                );
            }
            return Err(error.into());
        }
        self.validate_origin_for_activation(activation.origin)?;

        let active = self.runtime().register_static_code(
            activation.origin,
            crate::census::CodeCarrierKind::ActiveExecution,
            "Extension activation",
        );

        let mut cx = ExtensionActivationCx {
            app: self,
            extension: activation.extension,
            origin: activation.origin,
            registered: Vec::new(),
        };
        let result = catch_unwind(AssertUnwindSafe(|| activate(&mut cx)));
        let finished_at = fret_core::time::Instant::now();
        let registered = std::mem::take(&mut cx.registered);
        drop(cx);
        drop(active);
        match result {
            Ok(Ok(value)) => {
                let completed = self.runtime().extensions.borrow_mut().complete_activation(
                    activation.extension,
                    activation.origin,
                    finished_at,
                );
                match completed {
                    Ok(()) => Ok(value),
                    Err(error) => {
                        let deadline_exceeded = self.finish_failed_extension_activation(
                            activation.extension,
                            activation.origin,
                            finished_at,
                        );
                        self.request_extension_activation_restart(
                            activation.extension,
                            deadline_exceeded,
                        );
                        self.cleanup_failed_extension_activation_preserving_primary(registered);
                        Err(error.into())
                    }
                }
            }
            Ok(Err(error)) => {
                let deadline_exceeded = self.finish_failed_extension_activation(
                    activation.extension,
                    activation.origin,
                    finished_at,
                );
                self.request_extension_activation_restart(activation.extension, deadline_exceeded);
                self.cleanup_failed_extension_activation_preserving_primary(registered);
                Err(error)
            }
            Err(panic) => {
                let deadline_exceeded = self.finish_failed_extension_activation(
                    activation.extension,
                    activation.origin,
                    finished_at,
                );
                if deadline_exceeded {
                    self.request_extension_activation_restart(activation.extension, true);
                } else {
                    self.runtime().request_restart(
                        super::ExtensionRestartReason::ActivationPanic {
                            extension: activation.extension,
                        },
                    );
                }
                self.cleanup_failed_extension_activation_preserving_primary(registered);
                resume_unwind(panic)
            }
        }
    }

    fn finish_failed_extension_activation(
        &self,
        extension: ExtensionId,
        origin: CodeOrigin,
        finished_at: fret_core::time::Instant,
    ) -> bool {
        self.runtime()
            .extensions
            .borrow_mut()
            .finish_failed_activation(extension, origin, finished_at)
            .unwrap_or(false)
    }

    fn request_extension_activation_restart(
        &self,
        extension: ExtensionId,
        deadline_exceeded: bool,
    ) {
        let reason = if deadline_exceeded {
            super::ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![extension],
            }
        } else {
            super::ExtensionRestartReason::ActivationFailed { extension }
        };
        self.runtime().request_restart(reason);
    }

    fn cleanup_failed_extension_activation_preserving_primary(
        &mut self,
        registered: Vec<ActivatedRuntimeCapability>,
    ) {
        if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| {
            self.cleanup_failed_extension_activation(registered);
        })) {
            let _ = dispose_panic_payload(secondary);
        }
    }

    fn cleanup_failed_extension_activation(&mut self, registered: Vec<ActivatedRuntimeCapability>) {
        for capability in registered.into_iter().rev() {
            match capability {
                ActivatedRuntimeCapability::Handler(handler) => {
                    self.runtime()
                        .extensions
                        .borrow_mut()
                        .release_handler_capability(handler);
                    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                        let _ = self.unregister_handler_for_runtime_cleanup(handler);
                    })) {
                        std::mem::forget(panic);
                    }
                }
                ActivatedRuntimeCapability::Task(task) => self.cancel_task_from(task),
                ActivatedRuntimeCapability::Subscription(subscription) => {
                    self.cancel_subscription_from(subscription);
                }
            }
        }
        let _ = self.poll_async_work();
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
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Subscription(#[from] SubscriptionError),
}
