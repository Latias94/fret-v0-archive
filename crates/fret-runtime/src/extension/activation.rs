use crate::application::{
    Application, OwnedOwnerReapDeferralGuard, PreparedExtensionSubscription, PreparedExtensionTask,
};
use crate::census::{CodeCarrierKind, CodeLease, TransferableCodeCarrier};
use std::any::TypeId;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use crate::handler::{
    HandlerCategory, HandlerCx, HandlerError, HandlerId, HandlerRoute, HandlerTarget,
};
use crate::owner::{CodeOrigin, OwnerError};
#[cfg(test)]
use crate::subscription::SubscriptionTicket;
use crate::subscription::source::Source;
use crate::subscription::{Subscription, SubscriptionError, SubscriptionId};
use crate::task::{Task, TaskError, TaskId, TaskTicket, dispose_panic_payload};

use super::ledger::{
    CurrentExtensionChildSessionRequest, ExtensionChildSessionError, OpeningExtensionChildSession,
};
use super::scope_factory::{PreparedScopeFactoryWork, ScopeFactoryWorkError};
use super::{
    ActivationSlot, ExtensionContributionKind, ExtensionError, ExtensionFailure, ExtensionId,
    ExtensionSessionCx, HandlerSlot, LocalContributionKey, ManagedHandlerRecipe,
    ManagedScopeFactory, ManagedScopeResourceMutation, ManagedSubscriptionRecipe,
    ManagedTaskRecipe, ScopeFactoryId, ScopeFactoryInvocationError, ScopeFactoryMetadata,
    ScopeFactorySlot, ScopeResourceMutationDescriptor, ScopeResourceMutationSlot, SubscriptionSlot,
    TaskSlot,
};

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

    pub(crate) const fn origin(&self) -> CodeOrigin {
        self.origin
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
    revision: u64,
    entry: ExtensionActivationEntry,
    registered: Vec<ActivatedRuntimeCapability>,
    pending_scope_work: VecDeque<PreparedScopeFactoryWork>,
}

pub(super) struct CurrentExtensionChildSessionAdmission {
    extension: ExtensionId,
    origin: CodeOrigin,
    revision: u64,
}

impl CurrentExtensionChildSessionAdmission {
    pub(super) const fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub(super) const fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub(super) const fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(test)]
    pub(super) const fn for_test(
        extension: ExtensionId,
        origin: CodeOrigin,
        revision: u64,
    ) -> Self {
        Self {
            extension,
            origin,
            revision,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ExtensionActivationEntry {
    User,
    Commit,
}

#[derive(Clone, Copy)]
pub(crate) struct ExtensionSessionBinding {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) origin: CodeOrigin,
    pub(crate) entry: ExtensionActivationEntry,
}

impl ExtensionActivationEntry {
    pub(crate) fn require(
        self,
        app: &Application,
    ) -> Result<(), crate::restart::RuntimeEntryError> {
        match self {
            Self::User => app.require_user_dispatch_open(),
            Self::Commit => app.runtime().require_extension_commit_activation(),
        }
    }
}

enum ActivatedRuntimeCapability {
    Handler {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        origin: CodeOrigin,
        handler: Option<HandlerId>,
    },
    Task(TaskId),
    Subscription(SubscriptionId),
    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    ScopeFactory {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        origin: CodeOrigin,
        factory: ScopeFactoryId,
    },
    ScopeResourceMutation {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        origin: CodeOrigin,
        factory: ScopeFactoryId,
        attached: bool,
    },
}

pub(crate) struct PreparedExtensionHandler {
    local_key: LocalContributionKey,
    category: HandlerCategory,
    tracking_index: usize,
}

#[allow(
    dead_code,
    reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
)]
pub(crate) struct PreparedExtensionScopeFactory {
    local_key: LocalContributionKey,
    descriptor: super::ScopeFactoryDescriptor,
    output_type: Option<TypeId>,
}

pub(crate) struct PreparedExtensionScopeResourceMutation {
    local_key: LocalContributionKey,
    descriptor: ScopeResourceMutationDescriptor,
    type_id: TypeId,
    factory: ScopeFactoryId,
    tracking_index: usize,
}

impl ExtensionActivationCx<'_> {
    #[cfg(test)]
    pub(crate) fn user_dispatch_open_for_test(&self) -> bool {
        self.app.user_dispatch_open()
    }

    #[allow(
        dead_code,
        reason = "U8a per-scope factory activation calls this coordinator"
    )]
    pub(super) fn begin_current_child_sessions(
        &mut self,
        requests: &[CurrentExtensionChildSessionRequest],
    ) -> Result<Vec<OpeningExtensionChildSession>, ExtensionChildSessionError> {
        let admission = CurrentExtensionChildSessionAdmission {
            extension: self.extension,
            origin: self.origin,
            revision: self.revision,
        };
        self.app
            .begin_current_extension_child_sessions(&admission, requests)
    }

    #[allow(
        dead_code,
        reason = "U8a per-scope factory activation consumes this authority"
    )]
    pub(super) fn activate_child_session(
        &mut self,
        opening: OpeningExtensionChildSession,
    ) -> Result<(), ExtensionChildSessionError> {
        self.app.activate_extension_child_session(opening)
    }

    pub(super) fn activate_current_child_sessions(
        &mut self,
        opening: Vec<OpeningExtensionChildSession>,
    ) -> Result<(), ExtensionChildSessionError> {
        self.app.activate_current_extension_child_sessions(opening)
    }

    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    pub(crate) fn prepare_scope_factory_slot(
        &mut self,
        slot: ActivationSlot<ScopeFactorySlot>,
        descriptor: super::ScopeFactoryDescriptor,
        output_type: Option<TypeId>,
    ) -> Result<PreparedExtensionScopeFactory, ExtensionActivationError> {
        assert_eq!(slot.extension(), self.extension);
        assert_eq!(slot.revision(), self.revision);
        assert_eq!(slot.origin(), self.origin);
        if descriptor.resource_output().is_some() != output_type.is_some() {
            return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                extension: self.extension,
                local_key: slot.local_key(),
            }
            .into());
        }
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_scope_factory_capability(
                self.extension,
                self.origin,
                slot.local_key(),
                &descriptor,
            )?;
        Ok(PreparedExtensionScopeFactory {
            local_key: slot.local_key(),
            descriptor,
            output_type,
        })
    }

    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    pub(crate) fn start_prepared_scope_factory_slot(
        &mut self,
        prepared: PreparedExtensionScopeFactory,
        factory: ManagedScopeFactory,
    ) -> Result<(), ExtensionActivationError> {
        let runtime = self.app.runtime();
        let lease = runtime.register_code_carrier(
            self.origin,
            CodeCarrierKind::CodeRegistry,
            format!("{} scope factory", prepared.local_key),
        );
        let carrier = TransferableCodeCarrier::new(lease, factory);
        let (origin, carrier_id, factory) = carrier.into_registered_parts(runtime);
        let metadata = ScopeFactoryMetadata {
            extension: self.extension,
            local_key: prepared.local_key,
            selector: prepared.descriptor.selector(),
        };
        let slot = runtime
            .scope_factories
            .borrow_mut()
            .insert(factory, origin, metadata, carrier_id);
        let factory = ScopeFactoryId::new(origin, slot, prepared.output_type);
        if let Err(error) = runtime
            .extensions
            .borrow_mut()
            .bind_scope_factory_capability(self.extension, self.origin, prepared.local_key, factory)
        {
            let removed = runtime
                .scope_factories
                .borrow_mut()
                .remove(slot)
                .expect("a newly inserted scope factory remains removable");
            runtime.extensions.borrow_mut().release_unbound_capability(
                self.extension,
                self.origin,
                prepared.local_key,
            );
            let _ = runtime.drop_carrier_value(
                removed.origin,
                removed.carrier,
                removed.value,
                crate::application::OwnerReapPolicy::Deferred,
            );
            return Err(error.into());
        }
        self.registered
            .push(ActivatedRuntimeCapability::ScopeFactory {
                extension: self.extension,
                local_key: prepared.local_key,
                origin: self.origin,
                factory,
            });
        Ok(())
    }

    pub(crate) fn prepare_scope_resource_mutation_slot<T: 'static>(
        &mut self,
        slot: ActivationSlot<ScopeResourceMutationSlot<T>>,
        descriptor: ScopeResourceMutationDescriptor,
        type_id: TypeId,
    ) -> Result<PreparedExtensionScopeResourceMutation, ExtensionActivationError> {
        assert_eq!(slot.extension(), self.extension);
        assert_eq!(slot.revision(), self.revision);
        assert_eq!(slot.origin(), self.origin);
        if type_id != TypeId::of::<T>() || descriptor.factory().resource_output().is_none() {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension: self.extension,
                local_key: slot.local_key(),
            }
            .into());
        }
        self.registered.reserve(1);
        let factory = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_scope_resource_mutation_capability(
                self.extension,
                self.origin,
                slot.local_key(),
                &descriptor,
            )?;
        if factory.output_type() != Some(type_id) {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, slot.local_key());
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension: self.extension,
                local_key: slot.local_key(),
            }
            .into());
        }
        let tracking_index = self.registered.len();
        self.registered
            .push(ActivatedRuntimeCapability::ScopeResourceMutation {
                extension: self.extension,
                local_key: slot.local_key(),
                origin: self.origin,
                factory,
                attached: false,
            });
        Ok(PreparedExtensionScopeResourceMutation {
            local_key: slot.local_key(),
            descriptor,
            type_id,
            factory,
            tracking_index,
        })
    }

    pub(crate) fn start_prepared_scope_resource_mutation_slot(
        &mut self,
        prepared: PreparedExtensionScopeResourceMutation,
        mutation: ManagedScopeResourceMutation,
    ) -> Result<(), ExtensionActivationError> {
        if mutation.type_id() != prepared.type_id {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension: self.extension,
                local_key: prepared.local_key,
            }
            .into());
        }
        let runtime = self.app.runtime();
        let entry = runtime
            .scope_factories
            .borrow_mut()
            .take(prepared.factory.slot())
            .map_err(|_| ExtensionError::StaleActivation {
                extension: self.extension,
            })?;
        let exact = entry.origin == prepared.factory.origin()
            && entry.metadata.extension == self.extension
            && entry.metadata.local_key == prepared.descriptor.factory_local_key()
            && entry.metadata.selector == prepared.descriptor.factory().selector();
        let mut factory = entry.value;
        let inserted = exact
            && factory
                .insert_resource_mutation(prepared.local_key, mutation)
                .is_ok();
        let restore = runtime
            .scope_factories
            .borrow_mut()
            .restore(prepared.factory.slot(), factory);
        if !inserted || restore.is_err() {
            if let Err(error) = restore {
                std::mem::forget(error.into_value());
            }
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension: self.extension,
                local_key: prepared.local_key,
            }
            .into());
        }
        runtime
            .extensions
            .borrow_mut()
            .bind_scope_resource_mutation_capability(
                self.extension,
                self.origin,
                prepared.local_key,
                prepared.factory,
            )?;
        let ActivatedRuntimeCapability::ScopeResourceMutation { attached, .. } =
            &mut self.registered[prepared.tracking_index]
        else {
            unreachable!("the prepared scoped Resource mutation retains its cleanup slot")
        };
        *attached = true;
        Ok(())
    }

    pub(crate) fn activate_current_scope_factories(
        &mut self,
    ) -> Result<(), ExtensionActivationError> {
        let factories = self
            .app
            .runtime()
            .extensions
            .borrow()
            .active_scope_factories(self.extension, self.origin)?;
        if factories.is_empty() {
            return Ok(());
        }

        let mut requests = Vec::new();
        {
            let scopes = self.app.runtime().resource_scopes.borrow();
            for factory in &factories {
                for (_, scope) in scopes.open_scopes_of_kind(factory.selector().scope_kind()) {
                    requests.push(CurrentExtensionChildSessionRequest::new(
                        factory.local_key,
                        scope,
                        factory.selector().scope_kind(),
                    ));
                }
            }
        }
        let opening = self.begin_current_child_sessions(&requests).map_err(|_| {
            ExtensionError::ChildSessionActivationFailed {
                extension: self.extension,
            }
        })?;
        let mut changed_resources = Vec::new();
        let mut prepared_children = Vec::with_capacity(opening.len());
        debug_assert!(self.pending_scope_work.is_empty());
        for child in opening {
            let factory = factories
                .iter()
                .find(|factory| factory.local_key == child.factory_local_key())
                .cloned()
                .expect("the exact current-scope cohort references one installed factory");
            let invocation = super::scope_factory::OpeningScopeFactoryInvocation::new(
                factory, child,
            )
            .map_err(|_| ExtensionError::ChildSessionActivationFailed {
                extension: self.extension,
            })?;
            let resource = invocation
                .factory()
                .descriptor
                .resource_output()
                .map(|descriptor| descriptor.id);
            let work = self.invoke_scope_factory(&invocation)?;
            prepared_children.push(invocation.into_opening());
            self.pending_scope_work.extend(work);
            changed_resources.extend(resource);
        }
        self.activate_current_child_sessions(prepared_children)
            .map_err(|_| ExtensionError::ChildSessionActivationFailed {
                extension: self.extension,
            })?;
        while let Some(work) = self.pending_scope_work.pop_front() {
            let local_key = work.local_key();
            let scope = work.scope();
            let origin = work.origin();
            if let Err(error) = work.activate(self.app) {
                return Err(match error {
                    ScopeFactoryWorkError::Task(error) => ExtensionActivationError::ScopedTask {
                        local_key,
                        scope,
                        origin,
                        error: Box::new(error),
                    },
                    ScopeFactoryWorkError::Subscription(error) => {
                        ExtensionActivationError::ScopedSubscription {
                            local_key,
                            scope,
                            origin,
                            error: Box::new(error),
                        }
                    }
                });
            }
        }
        self.app
            .runtime()
            .invalidate_resource_dependencies_for_resources(changed_resources);
        Ok(())
    }

    fn invoke_scope_factory(
        &mut self,
        invocation: &super::scope_factory::OpeningScopeFactoryInvocation,
    ) -> Result<Option<PreparedScopeFactoryWork>, ExtensionActivationError> {
        let factory = invocation.factory();
        let scope = invocation.scope();
        match self.app.invoke_active_scope_factory(invocation, true) {
            Ok(task) => Ok(task),
            Err(ScopeFactoryInvocationError::Author { failure, .. }) => {
                Err(ExtensionActivationError::ScopeFactory {
                    local_key: factory.local_key,
                    scope,
                    failure,
                })
            }
            Err(ScopeFactoryInvocationError::Stale { .. }) => {
                Err(ExtensionError::StaleActivation {
                    extension: self.extension,
                }
                .into())
            }
        }
    }

    pub fn register_handler(
        &mut self,
        local_key: LocalContributionKey,
        route: HandlerRoute,
        mut handler: impl for<'a> FnMut(&mut HandlerCx<'a>) + 'static,
    ) -> Result<HandlerId, ExtensionActivationError> {
        if route.target() != HandlerTarget::Application {
            return Err(HandlerError::TargetMismatch.into());
        }
        if route.protocol() != crate::handler::HandlerProtocolId::UNIT {
            return Err(HandlerError::ProtocolMismatch {
                expected: crate::handler::HandlerProtocolId::UNIT,
                actual: route.protocol(),
            }
            .into());
        }
        self.registered.reserve(1);
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_handler_capability(self.extension, self.origin, local_key, route.category())?;
        let tracking_index = self.registered.len();
        self.registered.push(ActivatedRuntimeCapability::Handler {
            extension: self.extension,
            local_key,
            origin: self.origin,
            handler: None,
        });

        match self
            .app
            .register_extension_handler_from(self.origin, route, self.entry, move |cx| {
                handler(cx);
                Ok(())
            }) {
            Ok(handler) => {
                let ActivatedRuntimeCapability::Handler {
                    handler: tracked, ..
                } = &mut self.registered[tracking_index]
                else {
                    unreachable!("the reserved Handler cleanup slot remains stable")
                };
                *tracked = Some(handler);
                let binding = {
                    self.app
                        .runtime()
                        .extensions
                        .borrow_mut()
                        .bind_handler_capability(self.extension, self.origin, local_key, handler)
                };
                if let Err(error) = binding {
                    return Err(error.into());
                }
                Ok(handler)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn prepare_handler_slot(
        &mut self,
        slot: ActivationSlot<HandlerSlot>,
        category: HandlerCategory,
    ) -> Result<PreparedExtensionHandler, ExtensionActivationError> {
        assert_eq!(
            slot.extension(),
            self.extension,
            "an activation slot belongs to its exact Extension session"
        );
        assert_eq!(
            slot.revision(),
            self.revision,
            "an activation slot belongs to its exact committed graph revision"
        );
        assert_eq!(
            slot.origin(),
            self.origin,
            "an activation slot belongs to its exact opening owner generation"
        );
        self.registered.reserve(1);
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_handler_capability(self.extension, self.origin, slot.local_key(), category)?;
        let tracking_index = self.registered.len();
        self.registered.push(ActivatedRuntimeCapability::Handler {
            extension: self.extension,
            local_key: slot.local_key(),
            origin: self.origin,
            handler: None,
        });
        Ok(PreparedExtensionHandler {
            local_key: slot.local_key(),
            category,
            tracking_index,
        })
    }

    pub(crate) fn start_prepared_handler_slot<C>(
        &mut self,
        prepared: PreparedExtensionHandler,
        recipe: ManagedHandlerRecipe<C>,
    ) -> Result<(), ExtensionActivationError>
    where
        C: FnMut(&mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let extension = self.extension;
        let local_key = prepared.local_key;
        let origin = self.origin;
        let mut callback = recipe.into_callback();
        let route = HandlerRoute::new(prepared.category, HandlerTarget::Application);
        let handler = self.app.register_extension_handler_from(
            origin,
            route,
            self.entry,
            move |handler_cx| {
                let mut session_cx =
                    ExtensionSessionCx::new(handler_cx.app, extension, local_key, origin);
                callback(&mut session_cx).map_err(|failure| HandlerError::ExtensionCallbackFailed {
                    extension,
                    local_key,
                    code: Arc::from(failure.code()),
                    message: Arc::from(failure.message()),
                })
            },
        )?;
        let ActivatedRuntimeCapability::Handler {
            handler: tracked, ..
        } = &mut self.registered[prepared.tracking_index]
        else {
            unreachable!("the prepared Handler retains its exact cleanup slot")
        };
        *tracked = Some(handler);
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_handler_capability(extension, origin, local_key, handler)?;
        Ok(())
    }

    pub fn register_task<T: Send + 'static>(
        &mut self,
        local_key: LocalContributionKey,
        label: &'static str,
    ) -> Result<(Task, TaskTicket<T>), ExtensionActivationError> {
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                local_key,
                ExtensionContributionKind::Task,
            )?;

        let (task, ticket) = match self.app.register_task_from(self.origin, label) {
            Ok(task) => task,
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, local_key);
                return Err(error.into());
            }
        };
        let retention = task.retain_for_runtime();
        let binding = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_task_capability(self.extension, self.origin, local_key, task.id(), retention);
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, local_key);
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

    fn prepare_session_task(
        &mut self,
        local_key: LocalContributionKey,
        label: &'static str,
    ) -> Result<PreparedExtensionTask, ExtensionActivationError> {
        let binding = ExtensionSessionBinding {
            extension: self.extension,
            local_key,
            origin: self.origin,
            entry: self.entry,
        };
        let prepared = self.app.prepare_extension_task(binding, label)?;
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                local_key,
                ExtensionContributionKind::Task,
            )?;
        Ok(prepared)
    }

    fn start_prepared_session_task<F, Fut>(
        &mut self,
        prepared: PreparedExtensionTask,
        recipe: ManagedTaskRecipe<F>,
    ) -> Result<Task, ExtensionActivationError>
    where
        F: FnOnce(crate::task::TaskCancellation) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let local_key = prepared.local_key();
        let registered = self.app.register_prepared_extension_task(prepared);
        let retention = registered.task.retain_for_runtime();
        let binding = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_task_capability(
                self.extension,
                self.origin,
                local_key,
                registered.task.id(),
                retention,
            );
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, local_key);
            registered.task.cancel();
            drop(registered.ticket);
            drop(registered.task);
            drop(registered.driver_permit);
            recipe.discard_preserving_primary();
            let _ = self.app.poll_async_work();
            return Err(error.into());
        }

        self.registered
            .push(ActivatedRuntimeCapability::Task(registered.task.id()));
        let driver =
            registered
                .ticket
                .into_send_driver(recipe.into_factory(), registered.dispatcher, None);
        registered.driver_permit.submit(driver);
        self.app
            .validate_extension_task_after_submission(registered.task.id())?;
        Ok(registered.task)
    }

    pub fn register_subscription<S, C>(
        &mut self,
        local_key: LocalContributionKey,
        label: &'static str,
        source: S,
        callback: C,
    ) -> Result<Subscription, ExtensionActivationError>
    where
        S: Source,
        C: FnMut(S::Event) + 'static,
    {
        let mut callback = callback;
        self.register_session_subscription(local_key, label, source, move |event, _cx| {
            callback(event);
            Ok(())
        })
    }

    fn register_session_subscription<S, C>(
        &mut self,
        local_key: LocalContributionKey,
        label: &'static str,
        source: S,
        callback: C,
    ) -> Result<Subscription, ExtensionActivationError>
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let recipe = ManagedSubscriptionRecipe::new(source, callback);
        let prepared = match self.prepare_session_subscription(local_key, label, recipe.source()) {
            Ok(prepared) => prepared,
            Err(error) => {
                recipe.discard_preserving_primary();
                return Err(error);
            }
        };
        self.start_prepared_session_subscription(prepared, recipe)
    }

    fn prepare_session_subscription<S>(
        &mut self,
        local_key: LocalContributionKey,
        label: &'static str,
        source: &S,
    ) -> Result<PreparedExtensionSubscription<S>, ExtensionActivationError>
    where
        S: Source,
    {
        let binding = ExtensionSessionBinding {
            extension: self.extension,
            local_key,
            origin: self.origin,
            entry: self.entry,
        };
        let prepared = self
            .app
            .prepare_extension_subscription(binding, label, source)?;
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                local_key,
                ExtensionContributionKind::Subscription,
            )?;
        Ok(prepared)
    }

    fn start_prepared_session_subscription<S, C>(
        &mut self,
        prepared: PreparedExtensionSubscription<S>,
        recipe: ManagedSubscriptionRecipe<S, C>,
    ) -> Result<Subscription, ExtensionActivationError>
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let local_key = prepared.local_key();
        let subscription = match self
            .app
            .start_prepared_extension_subscription(prepared, recipe)
        {
            Ok(subscription) => subscription,
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, local_key);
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
                local_key,
                subscription.id(),
                retention,
            );
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, local_key);
            subscription.cancel();
            drop(subscription);
            let _ = self.app.poll_async_work();
            return Err(error.into());
        }
        self.registered
            .push(ActivatedRuntimeCapability::Subscription(subscription.id()));
        Ok(subscription)
    }

    pub(crate) fn prepare_subscription_slot<S>(
        &mut self,
        slot: ActivationSlot<SubscriptionSlot>,
        label: &'static str,
        source: &S,
    ) -> Result<PreparedExtensionSubscription<S>, ExtensionActivationError>
    where
        S: Source,
    {
        assert_eq!(
            slot.extension(),
            self.extension,
            "an activation slot belongs to its exact Extension session"
        );
        assert_eq!(
            slot.revision(),
            self.revision,
            "an activation slot belongs to its exact committed graph revision"
        );
        assert_eq!(
            slot.origin(),
            self.origin,
            "an activation slot belongs to its exact opening owner generation"
        );
        self.prepare_session_subscription(slot.local_key(), label, source)
    }

    pub(crate) fn prepare_task_slot(
        &mut self,
        slot: ActivationSlot<TaskSlot>,
        label: &'static str,
    ) -> Result<PreparedExtensionTask, ExtensionActivationError> {
        assert_eq!(
            slot.extension(),
            self.extension,
            "an activation slot belongs to its exact Extension session"
        );
        assert_eq!(
            slot.revision(),
            self.revision,
            "an activation slot belongs to its exact committed graph revision"
        );
        assert_eq!(
            slot.origin(),
            self.origin,
            "an activation slot belongs to its exact opening owner generation"
        );
        self.prepare_session_task(slot.local_key(), label)
    }

    pub(crate) fn start_prepared_task_slot<F, Fut>(
        &mut self,
        prepared: PreparedExtensionTask,
        recipe: ManagedTaskRecipe<F>,
    ) -> Result<Task, ExtensionActivationError>
    where
        F: FnOnce(crate::task::TaskCancellation) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.start_prepared_session_task(prepared, recipe)
    }

    pub(crate) fn start_prepared_subscription_slot<S, C>(
        &mut self,
        prepared: PreparedExtensionSubscription<S>,
        recipe: ManagedSubscriptionRecipe<S, C>,
    ) -> Result<Subscription, ExtensionActivationError>
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        self.start_prepared_session_subscription(prepared, recipe)
    }

    #[cfg(test)]
    pub(crate) fn register_subscription_ticket_for_test(
        &mut self,
        local_key: LocalContributionKey,
        label: &'static str,
    ) -> Result<(Subscription, SubscriptionTicket), ExtensionActivationError> {
        self.app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_capability(
                self.extension,
                self.origin,
                local_key,
                ExtensionContributionKind::Subscription,
            )?;

        let (subscription, ticket) = match self.app.register_subscription_from(self.origin, label) {
            Ok(subscription) => subscription,
            Err(error) => {
                self.app
                    .runtime()
                    .extensions
                    .borrow_mut()
                    .release_unbound_capability(self.extension, self.origin, local_key);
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
                local_key,
                subscription.id(),
                retention,
            );
        if let Err(error) = binding {
            self.app
                .runtime()
                .extensions
                .borrow_mut()
                .release_unbound_capability(self.extension, self.origin, local_key);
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
        self.activate_extension_with_entry(activation, ExtensionActivationEntry::User, activate)
    }

    pub(crate) fn activate_extension_during_commit<R>(
        &mut self,
        activation: ExtensionActivation,
        activate: impl FnOnce(&mut ExtensionActivationCx<'_>) -> Result<R, ExtensionActivationError>,
    ) -> Result<R, ExtensionActivationError> {
        self.activate_extension_with_entry(activation, ExtensionActivationEntry::Commit, activate)
    }

    fn activate_extension_with_entry<R>(
        &mut self,
        activation: ExtensionActivation,
        entry: ExtensionActivationEntry,
        activate: impl FnOnce(&mut ExtensionActivationCx<'_>) -> Result<R, ExtensionActivationError>,
    ) -> Result<R, ExtensionActivationError> {
        entry.require(self)?;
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

        // User code, executor submission, and failed-capability cleanup may release the final
        // handle for an unrelated or departing owner. Keep every resulting owner reaper deferred
        // until the activation boundary has fixed its primary disposition.
        let reaper = self.runtime().defer_owner_reaping_owned(true);
        let active = self.runtime().register_static_code(
            activation.origin,
            crate::census::CodeCarrierKind::ActiveExecution,
            "Extension activation",
        );

        let mut cx = ExtensionActivationCx {
            app: self,
            extension: activation.extension,
            origin: activation.origin,
            revision: activation.revision,
            entry,
            registered: Vec::new(),
            pending_scope_work: VecDeque::new(),
        };
        let result = catch_unwind(AssertUnwindSafe(|| activate(&mut cx)));
        let finished_at = fret_core::time::Instant::now();
        let registered = std::mem::take(&mut cx.registered);
        let pending_scope_work = std::mem::take(&mut cx.pending_scope_work);
        drop(cx);
        match result {
            Ok(Ok(value)) => {
                let completed = self.runtime().extensions.borrow_mut().complete_activation(
                    activation.extension,
                    activation.origin,
                    finished_at,
                );
                match completed {
                    Ok(()) => {
                        debug_assert!(pending_scope_work.is_empty());
                        self.finish_extension_activation_execution(active, reaper);
                        Ok(value)
                    }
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
                        self.cleanup_failed_scope_work_preserving_primary(pending_scope_work);
                        self.cleanup_failed_extension_activation_preserving_primary(registered);
                        self.finish_extension_activation_execution(active, reaper);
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
                self.request_extension_activation_error_restart(
                    activation.extension,
                    activation.origin,
                    deadline_exceeded,
                    &error,
                );
                self.cleanup_failed_scope_work_preserving_primary(pending_scope_work);
                self.cleanup_failed_extension_activation_preserving_primary(registered);
                self.finish_extension_activation_execution(active, reaper);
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
                self.cleanup_failed_scope_work_preserving_primary(pending_scope_work);
                self.cleanup_failed_extension_activation_preserving_primary(registered);
                self.finish_extension_activation_execution(active, reaper);
                resume_unwind(panic)
            }
        }
    }

    fn finish_extension_activation_execution(
        &self,
        active: CodeLease,
        reaper: OwnedOwnerReapDeferralGuard,
    ) {
        let origin = active.origin();
        let active_released =
            match catch_unwind(AssertUnwindSafe(|| active.unregister_without_reap())) {
                Ok(Ok(())) => true,
                Ok(Err(_)) => {
                    self.runtime()
                        .record_carrier_accounting_fault(origin.owner());
                    false
                }
                Err(panic) => {
                    self.runtime()
                        .record_carrier_accounting_fault(origin.owner());
                    let _ = dispose_panic_payload(panic);
                    false
                }
            };

        // Release the compound deferral before the sole explicit checkpoint. If active
        // unregistration failed, retain the census blocker and skip reaping rather than forging
        // an executable-owner zero.
        reaper.release_without_flush();
        if !active_released {
            return;
        }
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
            self.runtime().reap_pending_owner_closures()
        })) {
            let _ = dispose_panic_payload(panic);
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

    fn request_extension_activation_error_restart(
        &self,
        extension: ExtensionId,
        origin: CodeOrigin,
        deadline_exceeded: bool,
        error: &ExtensionActivationError,
    ) {
        if deadline_exceeded {
            self.request_extension_activation_restart(extension, true);
            return;
        }

        let reason = match error {
            ExtensionActivationError::Task(TaskError::DriverFailed { task }) => {
                crate::restart::RuntimeRestartReason::TaskDriverFailed {
                    owner: origin.owner(),
                    task: *task,
                }
            }
            ExtensionActivationError::Task(TaskError::Panicked { task }) => {
                crate::restart::RuntimeRestartReason::TaskPanicked {
                    owner: origin.owner(),
                    task: *task,
                }
            }
            ExtensionActivationError::ScopedTask { origin, error, .. } => match error.as_ref() {
                TaskError::DriverFailed { task } => {
                    crate::restart::RuntimeRestartReason::TaskDriverFailed {
                        owner: origin.owner(),
                        task: *task,
                    }
                }
                TaskError::Panicked { task } => {
                    crate::restart::RuntimeRestartReason::TaskPanicked {
                        owner: origin.owner(),
                        task: *task,
                    }
                }
                _ => {
                    self.request_extension_activation_restart(extension, false);
                    return;
                }
            },
            _ => {
                self.request_extension_activation_restart(extension, false);
                return;
            }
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

    fn cleanup_failed_scope_work_preserving_primary(
        &mut self,
        pending_scope_work: VecDeque<PreparedScopeFactoryWork>,
    ) {
        for work in pending_scope_work.into_iter().rev() {
            match catch_unwind(AssertUnwindSafe(|| work.abort_before_activation(self))) {
                Ok(Ok(())) => {}
                Ok(Err(())) => {}
                Err(secondary) => {
                    let _ = dispose_panic_payload(secondary);
                }
            }
        }
    }

    fn cleanup_failed_extension_activation(&mut self, registered: Vec<ActivatedRuntimeCapability>) {
        for capability in registered.into_iter().rev() {
            match capability {
                ActivatedRuntimeCapability::Handler {
                    extension,
                    local_key,
                    origin,
                    handler,
                } => {
                    if let Some(handler) = handler {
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
                    self.runtime()
                        .extensions
                        .borrow_mut()
                        .release_unbound_capability(extension, origin, local_key);
                }
                ActivatedRuntimeCapability::Task(task) => self.cancel_task_from(task),
                ActivatedRuntimeCapability::Subscription(subscription) => {
                    self.cancel_subscription_from(subscription);
                }
                ActivatedRuntimeCapability::ScopeFactory {
                    extension,
                    local_key,
                    origin,
                    factory,
                } => {
                    self.runtime()
                        .extensions
                        .borrow_mut()
                        .release_scope_factory_capability(factory);
                    let removed = self
                        .runtime()
                        .scope_factories
                        .borrow_mut()
                        .remove(factory.slot());
                    if let Ok(removed) = removed {
                        let _ = self.runtime().drop_carrier_value(
                            removed.origin,
                            removed.carrier,
                            removed.value,
                            crate::application::OwnerReapPolicy::Deferred,
                        );
                    }
                    self.runtime()
                        .extensions
                        .borrow_mut()
                        .release_unbound_capability(extension, origin, local_key);
                }
                ActivatedRuntimeCapability::ScopeResourceMutation {
                    extension,
                    local_key,
                    origin,
                    factory,
                    attached,
                } => {
                    if attached {
                        self.runtime()
                            .extensions
                            .borrow_mut()
                            .release_scope_resource_mutation_capability(
                                extension, origin, local_key, factory,
                            );
                    }
                    self.runtime()
                        .extensions
                        .borrow_mut()
                        .release_unbound_capability(extension, origin, local_key);
                }
            }
        }
        let _ = self.poll_async_work();
    }
}

impl Application {
    /// Invoke the currently active Application-targeted unit Handler for one Extension-local key.
    ///
    /// Resolution happens at the call boundary so replacement cannot leak a cached generational
    /// [`HandlerId`]. Ordinary `fret` authors receive no `Application` or raw Handler authority;
    /// the future focused Extension controller will delegate to this owner-crate seam.
    pub fn invoke_extension_root_handler(
        &mut self,
        extension: ExtensionId,
        local_key: LocalContributionKey,
    ) -> Result<(), ExtensionActivationError> {
        let (handler, category) = self
            .runtime()
            .extensions
            .borrow()
            .resolve_active_handler(extension, local_key)?;
        let _first_fault = self.begin_unwind_first_fault_reservation(
            crate::restart::RuntimeRestartReason::Extension(
                super::ExtensionRestartReason::HandlerPanicked {
                    extension,
                    local_key,
                },
            ),
        );
        self.invoke_handler(
            handler,
            HandlerRoute::new(category, HandlerTarget::Application),
        )?;
        Ok(())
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
    #[error("scope factory {local_key} Task failed for {scope:?}: {error}")]
    ScopedTask {
        local_key: LocalContributionKey,
        scope: crate::resource::ScopeId,
        origin: CodeOrigin,
        #[source]
        error: Box<TaskError>,
    },
    #[error("scope factory {local_key} Subscription failed for {scope:?}: {error}")]
    ScopedSubscription {
        local_key: LocalContributionKey,
        scope: crate::resource::ScopeId,
        origin: CodeOrigin,
        #[source]
        error: Box<SubscriptionError>,
    },
    #[error(transparent)]
    Subscription(#[from] SubscriptionError),
    #[error("scope factory {local_key} failed for {scope:?}: {failure}")]
    ScopeFactory {
        local_key: LocalContributionKey,
        scope: crate::resource::ScopeId,
        failure: Box<ExtensionFailure>,
    },
}
