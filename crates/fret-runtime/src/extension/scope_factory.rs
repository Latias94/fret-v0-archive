#![allow(
    dead_code,
    reason = "U8a scope-factory substrate stays private until focused facade authoring lands"
)]

use crate::application::{
    Application, CarrierTeardownOutcome, OwnerReapPolicy, PanicPayload,
    PreparedManagedSubscription, PreparedManagedTask, RegisteredManagedSubscription,
    remember_first_panic,
};
use crate::census::{CodeCarrierKind, CodeLease, TransferableCodeCarrier};
use crate::code_registry::{CodeEntry, CodeRegistry, CodeSlotId, RestoreCodeError};
use crate::execution::{SendDriver, SendDriverPermit};
use crate::owner::CodeOrigin;
use crate::resource::{
    OwnedResourceDescriptor, PreparedScopeCommit, PreparedScopeOpen, Resource, ResourceId,
    ResourceSlotId, ScopeError, ScopeId, ScopeKind,
};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::subscription::source::{Source, SourceActivationError};
use crate::subscription::{Subscription, SubscriptionError};
use crate::task::{Task, TaskError, dispose_panic_payload};
use std::any::{Any, TypeId};
use std::collections::{BTreeMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use super::ledger::{
    ExtensionChildSessionCloseClaim, ExtensionChildSessionError, OpeningExtensionChildSession,
};
use super::{
    ExtensionFailure, ExtensionId, ExtensionRestartReason, LocalContributionKey,
    ManagedSubscriptionRecipe, ManagedTaskRecipe,
};

/// Code-free selector committed for one repeatable per-scope factory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ScopeFactorySelector {
    EachWorkspace,
    EachWindow,
}

impl ScopeFactorySelector {
    pub(crate) const fn scope_kind(self) -> ScopeKind {
        match self {
            Self::EachWorkspace => ScopeKind::Workspace,
            Self::EachWindow => ScopeKind::Window,
        }
    }
}

/// Code-free output contract for one repeatable factory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScopeFactoryOutputDescriptor {
    Empty,
    Resource(OwnedResourceDescriptor),
    Task,
    Subscription,
}

/// Exact code-free descriptor stored in the committed Extension graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopeFactoryDescriptor {
    selector: ScopeFactorySelector,
    output: ScopeFactoryOutputDescriptor,
}

/// Code-free protocol for one provider-defined scoped Resource mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScopeResourceMutationProtocol {
    ReplaceV1,
}

/// Exact code-free descriptor stored in the committed Extension graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopeResourceMutationDescriptor {
    factory_local_key: LocalContributionKey,
    factory: ScopeFactoryDescriptor,
    protocol: ScopeResourceMutationProtocol,
}

impl ScopeResourceMutationDescriptor {
    pub(crate) fn replace_v1(
        factory_local_key: LocalContributionKey,
        factory: ScopeFactoryDescriptor,
    ) -> Self {
        Self {
            factory_local_key,
            factory,
            protocol: ScopeResourceMutationProtocol::ReplaceV1,
        }
    }

    pub(crate) const fn factory_local_key(&self) -> LocalContributionKey {
        self.factory_local_key
    }

    pub(crate) const fn factory(&self) -> &ScopeFactoryDescriptor {
        &self.factory
    }

    pub(crate) const fn protocol(&self) -> ScopeResourceMutationProtocol {
        self.protocol
    }
}

impl ScopeFactoryDescriptor {
    pub(crate) const fn new(selector: ScopeFactorySelector) -> Self {
        Self {
            selector,
            output: ScopeFactoryOutputDescriptor::Empty,
        }
    }

    pub(crate) fn resource<T>(selector: ScopeFactorySelector, resource: Resource<T>) -> Self {
        Self {
            selector,
            output: ScopeFactoryOutputDescriptor::Resource(OwnedResourceDescriptor::from_resource(
                resource,
            )),
        }
    }

    pub(crate) const fn task(selector: ScopeFactorySelector) -> Self {
        Self {
            selector,
            output: ScopeFactoryOutputDescriptor::Task,
        }
    }

    pub(crate) const fn subscription(selector: ScopeFactorySelector) -> Self {
        Self {
            selector,
            output: ScopeFactoryOutputDescriptor::Subscription,
        }
    }

    pub(crate) const fn selector(&self) -> ScopeFactorySelector {
        self.selector
    }

    pub(crate) const fn output(&self) -> &ScopeFactoryOutputDescriptor {
        &self.output
    }

    pub(crate) const fn resource_output(&self) -> Option<&OwnedResourceDescriptor> {
        match &self.output {
            ScopeFactoryOutputDescriptor::Resource(resource) => Some(resource),
            ScopeFactoryOutputDescriptor::Empty
            | ScopeFactoryOutputDescriptor::Task
            | ScopeFactoryOutputDescriptor::Subscription => None,
        }
    }

    pub(crate) const fn task_output(&self) -> bool {
        matches!(self.output, ScopeFactoryOutputDescriptor::Task)
    }

    pub(crate) const fn subscription_output(&self) -> bool {
        matches!(self.output, ScopeFactoryOutputDescriptor::Subscription)
    }
}

/// Generational registry identity for one installed factory implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ScopeFactoryId {
    origin: CodeOrigin,
    slot: CodeSlotId,
    output_type: Option<TypeId>,
}

impl ScopeFactoryId {
    pub(crate) const fn new(
        origin: CodeOrigin,
        slot: CodeSlotId,
        output_type: Option<TypeId>,
    ) -> Self {
        Self {
            origin,
            slot,
            output_type,
        }
    }

    pub(crate) const fn origin(self) -> CodeOrigin {
        self.origin
    }

    pub(crate) const fn slot(self) -> CodeSlotId {
        self.slot
    }

    pub(crate) const fn output_type(self) -> Option<TypeId> {
        self.output_type
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScopeFactoryMetadata {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) selector: ScopeFactorySelector,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActiveScopeFactory {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) descriptor: ScopeFactoryDescriptor,
    pub(crate) id: ScopeFactoryId,
}

impl ActiveScopeFactory {
    pub(crate) const fn selector(&self) -> ScopeFactorySelector {
        self.descriptor.selector()
    }
}

/// Exact move-only pairing of one installed factory and its Opening child-session authority.
pub(super) struct OpeningScopeFactoryInvocation {
    factory: ActiveScopeFactory,
    opening: OpeningExtensionChildSession,
}

impl OpeningScopeFactoryInvocation {
    pub(super) fn new(
        factory: ActiveScopeFactory,
        opening: OpeningExtensionChildSession,
    ) -> Result<Self, ExtensionChildSessionError> {
        if factory.extension != opening.extension()
            || factory.local_key != opening.factory_local_key()
        {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        Ok(Self { factory, opening })
    }

    pub(super) const fn factory(&self) -> &ActiveScopeFactory {
        &self.factory
    }

    pub(super) const fn opening(&self) -> &OpeningExtensionChildSession {
        &self.opening
    }

    pub(super) const fn scope(&self) -> ScopeId {
        self.opening.scope()
    }

    pub(super) const fn origin(&self) -> CodeOrigin {
        self.opening.origin()
    }

    pub(super) fn into_opening(self) -> OpeningExtensionChildSession {
        self.opening
    }
}

/// Durable authority retained while one future scope is either committing or rolling back.
///
/// The capsule lives in `Application` before any author callback runs. Cleanup advances by
/// borrowing claims in place, so a panic or pending owner transition cannot lose the exact scope
/// commit or child-session close authority.
#[derive(Debug)]
pub(crate) struct PendingFutureScopeOpenRecovery {
    prepared: PreparedScopeCommit,
    claims: Option<Vec<ExtensionChildSessionCloseClaim>>,
    scope_owner: Option<crate::owner::OwnerId>,
    published: bool,
    announced_resources: Option<Vec<(ResourceSlotId, ResourceId)>>,
    work: Vec<PreparedScopeFactoryWork>,
}

impl PendingFutureScopeOpenRecovery {
    fn new(prepared: PreparedScopeCommit) -> Self {
        Self {
            prepared,
            claims: None,
            scope_owner: None,
            published: false,
            announced_resources: None,
            work: Vec::new(),
        }
    }

    pub(crate) const fn scope(&self) -> ScopeId {
        self.prepared.scope()
    }
}

pub(crate) enum ScopeFactoryInvocationError {
    Stale {
        factory: Box<ActiveScopeFactory>,
        scope: ScopeId,
    },
    Author {
        factory: Box<ActiveScopeFactory>,
        scope: ScopeId,
        failure: Box<ExtensionFailure>,
    },
}

impl ScopeFactoryInvocationError {
    pub(crate) fn factory(&self) -> ActiveScopeFactory {
        match self {
            Self::Stale { factory, .. } | Self::Author { factory, .. } => (**factory).clone(),
        }
    }

    pub(crate) const fn scope(&self) -> ScopeId {
        match self {
            Self::Stale { scope, .. } | Self::Author { scope, .. } => *scope,
        }
    }

    pub(crate) fn into_author_failure(self) -> Option<Box<ExtensionFailure>> {
        match self {
            Self::Author { failure, .. } => Some(failure),
            Self::Stale { .. } => None,
        }
    }
}

pub(crate) type ScopeFactoryEntry = CodeEntry<ManagedScopeFactory, ScopeFactoryMetadata>;
pub(crate) type ScopeFactoryRegistry = CodeRegistry<ManagedScopeFactory, ScopeFactoryMetadata>;

/// Narrow context for one exact scope-factory invocation.
///
/// The first substrate slice deliberately exposes no operations. Scoped Resource and managed-work
/// slots will be added only after their code-free output descriptors are committed in the graph.
pub(crate) struct ScopeFactoryCx<'a> {
    app: &'a mut Application,
    invocation: &'a OpeningScopeFactoryInvocation,
    output_lease: Option<CodeLease>,
    output: Option<PreparedScopeFactoryResource>,
    task: Option<PreparedScopeFactoryTask>,
    subscription: Option<PreparedScopeFactorySubscription>,
}

impl<'a> ScopeFactoryCx<'a> {
    fn new(app: &'a mut Application, invocation: &'a OpeningScopeFactoryInvocation) -> Self {
        let output_lease = invocation
            .factory()
            .descriptor
            .resource_output()
            .map(|resource| {
                app.runtime().register_code_carrier(
                    invocation.origin(),
                    CodeCarrierKind::TypedState,
                    resource.diagnostic_name.to_string(),
                )
            });
        Self {
            app,
            invocation,
            output_lease,
            output: None,
            task: None,
            subscription: None,
        }
    }

    pub(crate) fn provide_resource<T: 'static>(&mut self, resource: Resource<T>, value: T) {
        let expected = self
            .invocation
            .factory()
            .descriptor
            .resource_output()
            .expect("a scoped Resource factory declares one Resource output");
        assert_eq!(
            *expected,
            OwnedResourceDescriptor::from_resource(resource),
            "a scoped Resource factory can provide only its committed declaration"
        );
        assert!(
            self.output.is_none(),
            "a scoped Resource factory provides its required output once"
        );
        let lease = self
            .output_lease
            .take()
            .expect("a scoped Resource factory reserves one child-owned value carrier");
        self.output = Some(PreparedScopeFactoryResource {
            descriptor: expected.clone(),
            type_id: TypeId::of::<T>(),
            carrier: TransferableCodeCarrier::new(lease, Box::new(value)),
        });
    }

    pub(crate) fn prepare_task(
        &mut self,
        label: &'static str,
    ) -> Result<PreparedScopeFactoryTaskAdmission, ExtensionFailure> {
        if !self.invocation.factory().descriptor.task_output() || self.task.is_some() {
            return Err(ExtensionFailure::new(
                "scope-factory-task-mismatch",
                "the scope factory did not declare one available Task output",
            ));
        }
        let prepared = self
            .app
            .prepare_managed_task_from_origin(self.invocation.origin(), label)
            .map_err(|error| ExtensionFailure::new("task-admission", error.to_string()))?;
        self.app
            .validate_scope_factory_invocation(self.invocation)
            .map_err(|_| {
                ExtensionFailure::new(
                    "scope-factory-stale",
                    "the exact child session changed during Task executor admission",
                )
            })?;
        Ok(PreparedScopeFactoryTaskAdmission { prepared })
    }

    pub(crate) fn provide_task<F, Fut>(
        &mut self,
        admission: PreparedScopeFactoryTaskAdmission,
        recipe: ManagedTaskRecipe<F>,
    ) -> Result<(), ExtensionFailure>
    where
        F: FnOnce(crate::task::TaskCancellation) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        if !self.invocation.factory().descriptor.task_output() || self.task.is_some() {
            recipe.discard_preserving_primary();
            return Err(ExtensionFailure::new(
                "scope-factory-task-mismatch",
                "the scope factory can provide only its committed Task output once",
            ));
        }
        self.app
            .validate_scope_factory_invocation(self.invocation)
            .map_err(|_| {
                ExtensionFailure::new(
                    "scope-factory-stale",
                    "the exact child session changed before Task registration",
                )
            })?;
        let registered = self.app.register_prepared_managed_task(admission.prepared);
        if registered.task.origin() != self.invocation.origin() {
            recipe.discard_preserving_primary();
            registered.task.cancel();
            drop(registered.ticket);
            drop(registered.task);
            drop(registered.driver_permit);
            let _ = self.app.poll_async_work();
            return Err(ExtensionFailure::new(
                "scope-factory-stale",
                "the registered Task did not retain the exact child origin",
            ));
        }
        let task = registered.task.id();
        let retention = registered.task.retain_for_runtime();
        let binding = self.app.runtime().extensions.borrow_mut().bind_child_task(
            self.invocation,
            task,
            retention,
        );
        if binding.is_err() {
            recipe.discard_preserving_primary();
            registered.task.cancel();
            drop(registered.ticket);
            drop(registered.task);
            drop(registered.driver_permit);
            let _ = self.app.poll_async_work();
            return Err(ExtensionFailure::new(
                "scope-factory-stale",
                "the Task could not bind to the exact opening child session",
            ));
        }
        let driver =
            registered
                .ticket
                .into_send_driver(recipe.into_factory(), registered.dispatcher, None);
        self.task = Some(PreparedScopeFactoryTask {
            extension: self.invocation.factory().extension,
            local_key: self.invocation.factory().local_key,
            scope: self.invocation.scope(),
            origin: self.invocation.origin(),
            task: registered.task,
            driver_permit: registered.driver_permit,
            driver,
        });
        Ok(())
    }

    pub(crate) fn prepare_subscription<S>(
        &mut self,
        label: &'static str,
        source: &S,
    ) -> Result<PreparedScopeFactorySubscriptionAdmission<S>, ExtensionFailure>
    where
        S: Source,
    {
        if !self.invocation.factory().descriptor.subscription_output()
            || self.subscription.is_some()
        {
            return Err(ExtensionFailure::new(
                "scope-factory-subscription-mismatch",
                "the scope factory did not declare one available Subscription output",
            ));
        }
        let prepared = self
            .app
            .prepare_managed_subscription_from_origin(self.invocation.origin(), label, source)
            .map_err(|error| ExtensionFailure::new("subscription-admission", error.to_string()))?;
        self.app
            .validate_scope_factory_invocation(self.invocation)
            .map_err(|_| {
                ExtensionFailure::new(
                    "scope-factory-stale",
                    "the exact child session changed during Subscription source admission",
                )
            })?;
        Ok(PreparedScopeFactorySubscriptionAdmission { prepared })
    }

    pub(crate) fn provide_subscription<S, C>(
        &mut self,
        admission: PreparedScopeFactorySubscriptionAdmission<S>,
        recipe: ManagedSubscriptionRecipe<S, C>,
    ) -> Result<(), ExtensionFailure>
    where
        S: Source,
        C: FnMut(S::Event, &mut super::ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure>
            + 'static,
    {
        if !self.invocation.factory().descriptor.subscription_output()
            || self.subscription.is_some()
        {
            recipe.discard_preserving_primary();
            return Err(ExtensionFailure::new(
                "scope-factory-subscription-mismatch",
                "the scope factory can provide only its committed Subscription output once",
            ));
        }
        self.app
            .validate_scope_factory_invocation(self.invocation)
            .map_err(|_| {
                ExtensionFailure::new(
                    "scope-factory-stale",
                    "the exact child session changed before Subscription registration",
                )
            })?;
        let (source, callback) = recipe.into_parts();
        let activator = ScopeSubscriptionActivator::new(source);
        let registered = self.app.register_prepared_managed_subscription(
            admission.prepared,
            self.invocation.factory().extension,
            self.invocation.factory().local_key,
            Some(self.invocation.scope()),
            callback,
        );
        if registered.subscription().origin() != self.invocation.origin() {
            let _ = self
                .app
                .abort_registered_managed_subscription_before_activation(registered);
            drop(activator);
            return Err(ExtensionFailure::new(
                "scope-factory-stale",
                "the registered Subscription did not retain the exact child origin",
            ));
        }

        let activation_lease = self.app.runtime().register_code_carrier(
            self.invocation.origin(),
            CodeCarrierKind::ExternalRegistration,
            "scoped Subscription source activation",
        );
        let activator = TransferableCodeCarrier::new(activation_lease, activator);
        let subscription = registered.subscription().id();
        let retention = registered.subscription().retain_for_runtime();
        let binding = self
            .app
            .runtime()
            .extensions
            .borrow_mut()
            .bind_child_subscription(self.invocation, subscription, retention);
        if binding.is_err() {
            let _ = self
                .app
                .abort_registered_managed_subscription_before_activation(registered);
            let _ = activator.finish(OwnerReapPolicy::Deferred);
            return Err(ExtensionFailure::new(
                "scope-factory-stale",
                "the Subscription could not bind to the exact opening child session",
            ));
        }
        self.subscription = Some(PreparedScopeFactorySubscription {
            extension: self.invocation.factory().extension,
            local_key: self.invocation.factory().local_key,
            scope: self.invocation.scope(),
            origin: self.invocation.origin(),
            registered: Some(registered),
            activator: Some(activator),
        });
        Ok(())
    }

    fn finish(mut self) -> Result<ScopeFactoryInvocationOutput, ExtensionFailure> {
        match self.invocation.factory().descriptor.output() {
            ScopeFactoryOutputDescriptor::Empty => Ok(ScopeFactoryInvocationOutput::Empty),
            ScopeFactoryOutputDescriptor::Resource(_) => self
                .output
                .take()
                .map(ScopeFactoryInvocationOutput::Resource)
                .ok_or_else(|| {
                    ExtensionFailure::new(
                        "scope-factory-output-missing",
                        "the scoped Resource factory did not provide its required output",
                    )
                }),
            ScopeFactoryOutputDescriptor::Task => self
                .task
                .take()
                .map(ScopeFactoryInvocationOutput::Task)
                .ok_or_else(|| {
                    ExtensionFailure::new(
                        "scope-factory-output-missing",
                        "the scoped Task factory did not provide its required output",
                    )
                }),
            ScopeFactoryOutputDescriptor::Subscription => self
                .subscription
                .take()
                .map(Box::new)
                .map(ScopeFactoryInvocationOutput::Subscription)
                .ok_or_else(|| {
                    ExtensionFailure::new(
                        "scope-factory-output-missing",
                        "the scoped Subscription factory did not provide its required output",
                    )
                }),
        }
    }

    #[cfg(test)]
    pub(crate) const fn scope_for_test(&self) -> ScopeId {
        self.invocation.scope()
    }

    #[cfg(test)]
    pub(crate) fn app_scope_for_test(&self) -> ScopeId {
        self.app.app_scope()
    }

    #[cfg(test)]
    pub(crate) fn scope_kind_for_test(&self) -> Result<ScopeKind, ScopeError> {
        self.app.scope_kind(self.invocation.scope())
    }
}

type ScopeFactoryFn =
    dyn for<'a> FnMut(&mut ScopeFactoryCx<'a>) -> Result<(), ExtensionFailure> + 'static;

type ScopeResourceMutationFn =
    dyn FnMut(&dyn Any) -> Result<Box<dyn Any>, ExtensionFailure> + 'static;

/// Type-erased provider callback retained inside its exact root-owned scope-factory carrier.
pub(crate) struct ManagedScopeResourceMutation {
    type_id: TypeId,
    callback: Box<ScopeResourceMutationFn>,
}

impl ManagedScopeResourceMutation {
    pub(crate) fn new<T, C>(mut callback: C) -> Self
    where
        T: 'static,
        C: FnMut(&T) -> Result<T, ExtensionFailure> + 'static,
    {
        Self {
            type_id: TypeId::of::<T>(),
            callback: Box::new(move |current| {
                let current = current.downcast_ref::<T>().ok_or_else(|| {
                    ExtensionFailure::new(
                        "scoped-resource-mutation-type-mismatch",
                        "the scoped Resource mutation received a different Rust type",
                    )
                })?;
                callback(current).map(|next| Box::new(next) as Box<dyn Any>)
            }),
        }
    }

    pub(crate) const fn type_id(&self) -> TypeId {
        self.type_id
    }

    fn invoke<T: 'static>(&mut self, current: &T) -> Result<T, ExtensionFailure> {
        if self.type_id != TypeId::of::<T>() {
            return Err(ExtensionFailure::new(
                "scoped-resource-mutation-type-mismatch",
                "the scoped Resource mutation declaration is stale",
            ));
        }
        let next = (self.callback)(current)?;
        next.downcast::<T>().map(|next| *next).map_err(|_| {
            ExtensionFailure::new(
                "scoped-resource-mutation-type-mismatch",
                "the scoped Resource mutation returned a different Rust type",
            )
        })
    }
}

pub(crate) struct PreparedScopeFactoryResource {
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) type_id: TypeId,
    pub(crate) carrier: TransferableCodeCarrier<Box<dyn Any>>,
}

pub(crate) struct PreparedScopeFactoryTaskAdmission {
    prepared: PreparedManagedTask,
}

pub(crate) struct PreparedScopeFactorySubscriptionAdmission<S> {
    prepared: PreparedManagedSubscription<S>,
}

pub(crate) struct PreparedScopeFactoryTask {
    extension: ExtensionId,
    local_key: LocalContributionKey,
    scope: ScopeId,
    origin: CodeOrigin,
    task: Task,
    driver_permit: SendDriverPermit,
    driver: SendDriver,
}

impl std::fmt::Debug for PreparedScopeFactoryTask {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedScopeFactoryTask")
            .field("extension", &self.extension)
            .field("local_key", &self.local_key)
            .field("scope", &self.scope)
            .field("owner", &self.origin.owner())
            .field("task", &self.task.id())
            .finish_non_exhaustive()
    }
}

impl PreparedScopeFactoryTask {
    pub(super) const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub(super) const fn scope(&self) -> ScopeId {
        self.scope
    }

    pub(super) const fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub(super) fn submit(self, app: &Application) -> Result<(), TaskError> {
        let Self {
            scope,
            task,
            driver_permit,
            driver,
            ..
        } = self;
        let task_id = task.id();
        if app.scope_kind(scope).is_err() {
            return Err(TaskError::Stale { task: task_id });
        }
        driver_permit.submit(driver);
        app.validate_extension_task_after_submission(task_id)
    }

    fn abort_before_submission(self, app: &mut Application) -> Result<(), ()> {
        let Self {
            origin,
            task,
            driver_permit,
            driver,
            ..
        } = self;
        let task_id = task.id();
        task.cancel();
        let acknowledged = driver.acknowledge_cancelled_before_submission();
        drop(driver_permit);
        drop(task);
        if !acknowledged {
            return Err(());
        }
        app.reap_staged_managed_task(task_id, origin)
            .map_err(|_| ())
    }
}

type ScopeSubscriptionActivation = Box<
    dyn FnOnce(
            &mut Application,
            RegisteredManagedSubscription,
        ) -> Result<Subscription, SubscriptionError>
        + 'static,
>;

struct ScopeSubscriptionActivator {
    activation: Option<ScopeSubscriptionActivation>,
}

impl ScopeSubscriptionActivator {
    fn new<S>(source: S) -> Self
    where
        S: Source,
    {
        Self {
            activation: Some(Box::new(move |app, registered| {
                app.activate_registered_managed_subscription(registered, source)
            })),
        }
    }

    fn activate(
        &mut self,
        app: &mut Application,
        registered: RegisteredManagedSubscription,
    ) -> Result<Subscription, SubscriptionError> {
        self.activation
            .take()
            .expect("a staged scoped Subscription activates once")(app, registered)
    }
}

impl Drop for ScopeSubscriptionActivator {
    fn drop(&mut self) {
        let Some(activation) = self.activation.take() else {
            return;
        };
        let was_panicking = std::thread::panicking();
        let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(activation))) else {
            return;
        };
        if was_panicking {
            std::mem::forget(panic);
        } else {
            resume_unwind(panic);
        }
    }
}

pub(super) struct PreparedScopeFactorySubscription {
    extension: ExtensionId,
    local_key: LocalContributionKey,
    scope: ScopeId,
    origin: CodeOrigin,
    registered: Option<RegisteredManagedSubscription>,
    activator: Option<TransferableCodeCarrier<ScopeSubscriptionActivator>>,
}

impl std::fmt::Debug for PreparedScopeFactorySubscription {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedScopeFactorySubscription")
            .field("extension", &self.extension)
            .field("local_key", &self.local_key)
            .field("scope", &self.scope)
            .field("owner", &self.origin.owner())
            .field(
                "subscription",
                &self
                    .registered
                    .as_ref()
                    .map(|registered| registered.subscription().id()),
            )
            .finish_non_exhaustive()
    }
}

impl PreparedScopeFactorySubscription {
    fn activate(mut self, app: &mut Application) -> Result<(), SubscriptionError> {
        let subscription = self
            .registered
            .as_ref()
            .expect("a staged scoped Subscription retains its registration")
            .subscription()
            .id();
        app.runtime()
            .extensions
            .borrow()
            .validate_active_child_subscription(
                self.extension,
                self.local_key,
                self.scope,
                subscription,
                self.origin,
            )
            .map_err(|_| {
                SubscriptionError::Activation(SourceActivationError::new(
                    "the exact scoped Subscription child session is stale",
                ))
            })?;
        app.scope_kind(self.scope).map_err(|_| {
            SubscriptionError::Activation(SourceActivationError::new(
                "the scoped Subscription target is stale",
            ))
        })?;
        let registered = self
            .registered
            .take()
            .expect("a staged scoped Subscription retains its registration");
        let mut activator = self
            .activator
            .take()
            .expect("a staged scoped Subscription retains its source activator");
        let activated = activator.value_mut().activate(app, registered);
        let released = release_scope_subscription_activator(activator);
        match activated {
            Ok(subscription) if released => {
                drop(subscription);
                Ok(())
            }
            Ok(subscription) => {
                subscription.cancel();
                drop(subscription);
                Err(SubscriptionError::Activation(SourceActivationError::new(
                    "the scoped Subscription source carrier could not be released",
                )))
            }
            Err(error) => Err(error),
        }
    }

    fn abort_before_activation(mut self, app: &mut Application) -> Result<(), ()> {
        let registered = self
            .registered
            .take()
            .expect("a staged scoped Subscription retains its registration");
        let registration_released = app
            .abort_registered_managed_subscription_before_activation(registered)
            .is_ok();
        let activator = self
            .activator
            .take()
            .expect("a staged scoped Subscription retains its source activator");
        let source_released = release_scope_subscription_activator(activator);
        (registration_released && source_released)
            .then_some(())
            .ok_or(())
    }
}

fn release_scope_subscription_activator(
    activator: TransferableCodeCarrier<ScopeSubscriptionActivator>,
) -> bool {
    match activator.finish(OwnerReapPolicy::Deferred) {
        CarrierTeardownOutcome::Released => true,
        CarrierTeardownOutcome::AccountingFault => false,
        CarrierTeardownOutcome::ValueDropPanicked(panic)
        | CarrierTeardownOutcome::OwnerReapPanicked(panic) => {
            dispose_panic_payload(panic);
            false
        }
    }
}

pub(super) enum PreparedScopeFactoryWork {
    Task(PreparedScopeFactoryTask),
    Subscription(Box<PreparedScopeFactorySubscription>),
}

impl std::fmt::Debug for PreparedScopeFactoryWork {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Task(task) => formatter
                .debug_tuple("Task")
                .field(&task.local_key)
                .finish(),
            Self::Subscription(subscription) => formatter
                .debug_tuple("Subscription")
                .field(&subscription.local_key)
                .finish(),
        }
    }
}

impl PreparedScopeFactoryWork {
    pub(super) fn extension(&self) -> ExtensionId {
        match self {
            Self::Task(task) => task.extension,
            Self::Subscription(subscription) => subscription.extension,
        }
    }

    pub(super) fn local_key(&self) -> LocalContributionKey {
        match self {
            Self::Task(task) => task.local_key(),
            Self::Subscription(subscription) => subscription.local_key,
        }
    }

    pub(super) fn scope(&self) -> ScopeId {
        match self {
            Self::Task(task) => task.scope(),
            Self::Subscription(subscription) => subscription.scope,
        }
    }

    pub(super) fn origin(&self) -> CodeOrigin {
        match self {
            Self::Task(task) => task.origin(),
            Self::Subscription(subscription) => subscription.origin,
        }
    }

    pub(super) fn activate(self, app: &mut Application) -> Result<(), ScopeFactoryWorkError> {
        match self {
            Self::Task(task) => task.submit(app).map_err(ScopeFactoryWorkError::Task),
            Self::Subscription(subscription) => (*subscription)
                .activate(app)
                .map_err(ScopeFactoryWorkError::Subscription),
        }
    }

    pub(super) fn abort_before_activation(self, app: &mut Application) -> Result<(), ()> {
        match self {
            Self::Task(task) => task.abort_before_submission(app),
            Self::Subscription(subscription) => (*subscription).abort_before_activation(app),
        }
    }
}

pub(super) enum ScopeFactoryWorkError {
    Task(TaskError),
    Subscription(SubscriptionError),
}

pub(crate) enum ScopeFactoryInvocationOutput {
    Empty,
    Resource(PreparedScopeFactoryResource),
    Task(PreparedScopeFactoryTask),
    Subscription(Box<PreparedScopeFactorySubscription>),
}

/// Type-erased executable factory retained only in the counted owner registry.
pub(crate) struct ManagedScopeFactory {
    callback: Option<Box<ScopeFactoryFn>>,
    resource_mutations: BTreeMap<LocalContributionKey, ManagedScopeResourceMutation>,
}

impl ManagedScopeFactory {
    pub(crate) fn new<F>(callback: F) -> Self
    where
        F: for<'a> FnMut(&mut ScopeFactoryCx<'a>) -> Result<(), ExtensionFailure> + 'static,
    {
        Self {
            callback: Some(Box::new(callback)),
            resource_mutations: BTreeMap::new(),
        }
    }

    pub(crate) fn insert_resource_mutation(
        &mut self,
        local_key: LocalContributionKey,
        mutation: ManagedScopeResourceMutation,
    ) -> Result<(), ManagedScopeResourceMutation> {
        if self.resource_mutations.contains_key(&local_key) {
            return Err(mutation);
        }
        self.resource_mutations.insert(local_key, mutation);
        Ok(())
    }

    pub(crate) fn remove_resource_mutation(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Option<ManagedScopeResourceMutation> {
        self.resource_mutations.remove(&local_key)
    }

    pub(crate) fn has_resource_mutation(&self, local_key: LocalContributionKey) -> bool {
        self.resource_mutations.contains_key(&local_key)
    }

    pub(crate) fn invoke_resource_mutation<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        current: &T,
    ) -> Result<T, ExtensionFailure> {
        self.resource_mutations
            .get_mut(&local_key)
            .ok_or_else(|| {
                ExtensionFailure::new(
                    "scoped-resource-mutation-unavailable",
                    "the scoped Resource mutation is not registered in this provider generation",
                )
            })?
            .invoke(current)
    }

    fn invoke(
        &mut self,
        app: &mut Application,
        invocation: &OpeningScopeFactoryInvocation,
    ) -> Result<ScopeFactoryInvocationOutput, ExtensionFailure> {
        let callback = self
            .callback
            .as_mut()
            .expect("a managed scope factory retains its callback while live");
        let mut cx = ScopeFactoryCx::new(app, invocation);
        callback(&mut cx)?;
        cx.finish()
    }
}

impl Drop for ManagedScopeFactory {
    fn drop(&mut self) {
        // One counted factory carrier may retain several independent author callbacks. Drop each
        // value under its own catch boundary so a secondary callback destructor cannot turn a
        // supervised first fault into a process-aborting double panic.
        let mut first_panic: Option<PanicPayload> = None;
        if let Some(callback) = self.callback.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(callback)))
        {
            remember_first_panic(&mut first_panic, Some(panic));
        }
        for (_, mutation) in std::mem::take(&mut self.resource_mutations) {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(mutation))) {
                remember_first_panic(&mut first_panic, Some(panic));
            }
        }
        if let Some(panic) = first_panic {
            if std::thread::panicking() {
                std::mem::forget(panic);
            } else {
                resume_unwind(panic);
            }
        }
    }
}

impl Application {
    pub(crate) fn commit_prepared_scope_with_extension_factories(
        &mut self,
        prepared: PreparedScopeOpen,
    ) -> Result<ScopeId, ScopeError> {
        let prepared = self.prepare_scope_commit(prepared)?;
        let scope = prepared.scope();
        let cohort = catch_unwind(AssertUnwindSafe(|| {
            self.begin_future_extension_child_sessions(prepared.open_authority(), prepared.kind())
        }));
        let cohort = match cohort {
            Ok(Ok(cohort)) => cohort,
            Ok(Err(_)) => {
                self.retain_pending_future_scope_open(prepared);
                let reason = self.enter_scope_factory_recovery(
                    ExtensionRestartReason::ScopeFactoryCohortUnavailable { scope },
                );
                let cleanup = catch_unwind(AssertUnwindSafe(|| {
                    self.rollback_pending_future_scope_open()
                }));
                if let Err(cleanup_panic) = cleanup {
                    dispose_panic_payload(cleanup_panic);
                }
                return Err(reason);
            }
            Err(panic) => {
                self.retain_pending_future_scope_open(prepared);
                self.enter_scope_factory_recovery(
                    ExtensionRestartReason::ScopeFactoryCohortUnavailable { scope },
                );
                let cleanup = catch_unwind(AssertUnwindSafe(|| {
                    self.rollback_pending_future_scope_open()
                }));
                if let Err(cleanup_panic) = cleanup {
                    dispose_panic_payload(cleanup_panic);
                }
                resume_unwind(panic);
            }
        };
        self.retain_pending_future_scope_open(prepared);
        if cohort.is_empty() {
            let scope = self.commit_pending_future_scope_open()?;
            self.pending_future_scope_open = None;
            return Ok(scope);
        }

        for invocation in &cohort {
            let factory = invocation.factory().clone();
            let first_fault = self.begin_unwind_first_fault_reservation(
                ExtensionRestartReason::ScopeFactoryPanicked {
                    extension: factory.extension,
                    local_key: factory.local_key,
                    scope,
                }
                .into(),
            );
            let invocation = catch_unwind(AssertUnwindSafe(|| {
                self.invoke_active_scope_factory(invocation, false)
            }));
            match invocation {
                Ok(Ok(work)) => {
                    if let Some(work) = work {
                        self.pending_future_scope_open
                            .as_mut()
                            .expect("one future scope transaction retains staged managed work")
                            .work
                            .push(work);
                    }
                }
                Ok(Err(ScopeFactoryInvocationError::Author { failure, .. })) => {
                    drop(first_fault);
                    let cleanup = catch_unwind(AssertUnwindSafe(|| {
                        self.rollback_pending_future_scope_open()
                    }));
                    return match cleanup {
                        Ok(Ok(())) => Err(ScopeError::ExtensionFactoryRejected {
                            extension: factory.extension,
                            local_key: factory.local_key,
                            scope,
                            failure,
                        }),
                        Ok(Err(())) => Err(self.enter_scope_factory_recovery(
                            ExtensionRestartReason::ScopeFactoryOpenFailed {
                                extension: factory.extension,
                                local_key: factory.local_key,
                                scope,
                            },
                        )),
                        Err(cleanup_panic) => {
                            let reason = self.enter_scope_factory_recovery(
                                ExtensionRestartReason::ScopeFactoryOpenFailed {
                                    extension: factory.extension,
                                    local_key: factory.local_key,
                                    scope,
                                },
                            );
                            dispose_panic_payload(cleanup_panic);
                            Err(reason)
                        }
                    };
                }
                Ok(Err(ScopeFactoryInvocationError::Stale { .. })) => {
                    drop(first_fault);
                    let reason = self.enter_scope_factory_recovery(
                        ExtensionRestartReason::ScopeFactoryOpenFailed {
                            extension: factory.extension,
                            local_key: factory.local_key,
                            scope,
                        },
                    );
                    let cleanup = catch_unwind(AssertUnwindSafe(|| {
                        self.rollback_pending_future_scope_open()
                    }));
                    if let Err(cleanup_panic) = cleanup {
                        dispose_panic_payload(cleanup_panic);
                    }
                    return Err(reason);
                }
                Err(panic) => {
                    let _ = first_fault.commit_captured_primary();
                    let cleanup = catch_unwind(AssertUnwindSafe(|| {
                        self.rollback_pending_future_scope_open()
                    }));
                    if let Err(cleanup_panic) = cleanup {
                        dispose_panic_payload(cleanup_panic);
                    }
                    resume_unwind(panic);
                }
            }
        }

        let first_factory = cohort[0].factory().clone();
        let opening = cohort
            .into_iter()
            .map(OpeningScopeFactoryInvocation::into_opening)
            .collect();
        if self
            .activate_future_extension_child_sessions(opening)
            .is_err()
        {
            let factory = first_factory;
            let reason =
                self.enter_scope_factory_recovery(ExtensionRestartReason::ScopeFactoryOpenFailed {
                    extension: factory.extension,
                    local_key: factory.local_key,
                    scope,
                });
            let cleanup = catch_unwind(AssertUnwindSafe(|| {
                self.rollback_pending_future_scope_open()
            }));
            if let Err(cleanup_panic) = cleanup {
                dispose_panic_payload(cleanup_panic);
            }
            return Err(reason);
        }

        let published = catch_unwind(AssertUnwindSafe(|| self.commit_pending_future_scope_open()));
        match published {
            Ok(Ok(scope)) => {
                let work = std::mem::take(
                    &mut self
                        .pending_future_scope_open
                        .as_mut()
                        .expect("one published future scope retains staged managed work")
                        .work,
                );
                for work in work {
                    let extension = work.extension();
                    let local_key = work.local_key();
                    let origin = work.origin();
                    let first_fault = self.begin_unwind_first_fault_reservation(
                        ExtensionRestartReason::ScopeFactoryPanicked {
                            extension,
                            local_key,
                            scope,
                        }
                        .into(),
                    );
                    match catch_unwind(AssertUnwindSafe(|| work.activate(self))) {
                        Ok(Ok(())) => drop(first_fault),
                        Ok(Err(error)) => {
                            drop(first_fault);
                            let reason = self.enter_scope_factory_work_recovery(
                                extension, local_key, scope, origin, error,
                            );
                            self.pending_future_scope_open = None;
                            return Err(reason);
                        }
                        Err(panic) => {
                            let _ = first_fault.commit_captured_primary();
                            self.pending_future_scope_open = None;
                            resume_unwind(panic);
                        }
                    }
                }
                self.pending_future_scope_open = None;
                Ok(scope)
            }
            Ok(Err(error)) => Err(error),
            Err(panic) => {
                self.enter_scope_factory_recovery(
                    ExtensionRestartReason::ScopeFactoryCohortUnavailable { scope },
                );
                resume_unwind(panic)
            }
        }
    }

    fn retain_pending_future_scope_open(&mut self, prepared: PreparedScopeCommit) {
        assert!(
            self.pending_future_scope_open.is_none(),
            "one Application cannot stage overlapping future scope opens"
        );
        self.pending_future_scope_open = Some(PendingFutureScopeOpenRecovery::new(prepared));
    }

    pub(crate) fn rollback_pending_future_scope_open(&mut self) -> Result<(), ()> {
        let Some(scope) = self
            .pending_future_scope_open
            .as_ref()
            .map(PendingFutureScopeOpenRecovery::scope)
        else {
            return Ok(());
        };
        if self
            .pending_future_scope_open
            .as_ref()
            .is_some_and(|pending| pending.published)
        {
            return Err(());
        }

        let work = std::mem::take(
            &mut self
                .pending_future_scope_open
                .as_mut()
                .expect("the unpublished future scope retains its staged managed work")
                .work,
        );
        let mut work_cleanup_failed = false;
        for work in work.into_iter().rev() {
            match catch_unwind(AssertUnwindSafe(|| work.abort_before_activation(self))) {
                Ok(Ok(())) => {}
                Ok(Err(())) => work_cleanup_failed = true,
                Err(panic) => {
                    work_cleanup_failed = true;
                    dispose_panic_payload(panic);
                }
            }
        }
        if work_cleanup_failed {
            return Err(());
        }

        if self
            .pending_future_scope_open
            .as_ref()
            .is_some_and(|pending| pending.claims.is_none())
        {
            let claims = self
                .prepare_provisional_extension_child_session_rollback(scope)
                .map_err(|_| ())?;
            self.pending_future_scope_open
                .as_mut()
                .expect("the pending future scope remains installed")
                .claims = Some(claims);
        }

        loop {
            let owner = self
                .pending_future_scope_open
                .as_ref()
                .and_then(|pending| pending.claims.as_ref())
                .and_then(|claims| claims.last())
                .map(ExtensionChildSessionCloseClaim::owner);
            let Some(owner) = owner else {
                break;
            };
            let owner_is_stale = match self.owner_state(owner) {
                Ok(crate::owner::OwnerState::Open) => {
                    self.begin_owner_close_internal(owner).map_err(|_| ())?;
                    false
                }
                Ok(crate::owner::OwnerState::Closing) => false,
                Ok(crate::owner::OwnerState::Poisoned) => return Err(()),
                Err(crate::owner::OwnerError::Stale { owner: stale }) if stale == owner => true,
                Err(_) => return Err(()),
            };
            if !owner_is_stale {
                let proof = self.poll_owner_quiescence_internal(owner).map_err(|_| ())?;
                self.finish_owner_close_internal(owner, proof)
                    .map_err(|_| ())?;
            }
            {
                let claim = self
                    .pending_future_scope_open
                    .as_ref()
                    .and_then(|pending| pending.claims.as_ref())
                    .and_then(|claims| claims.last())
                    .expect("one claimed future-scope child remains installed");
                self.runtime()
                    .extensions
                    .borrow_mut()
                    .finish_child_session_close(claim)
                    .map_err(|_| ())?;
            }
            self.pending_future_scope_open
                .as_mut()
                .and_then(|pending| pending.claims.as_mut())
                .expect("one claimed future-scope child cohort remains installed")
                .pop();
        }

        if self
            .pending_future_scope_open
            .as_ref()
            .is_some_and(|pending| pending.scope_owner.is_none())
        {
            let owner = {
                let pending = self
                    .pending_future_scope_open
                    .as_ref()
                    .expect("the pending future scope remains installed");
                self.abort_scope_commit_record(&pending.prepared)
                    .map_err(|_| ())?
            };
            self.pending_future_scope_open
                .as_mut()
                .expect("the pending future scope remains installed")
                .scope_owner = Some(owner);
        }
        let owner = self
            .pending_future_scope_open
            .as_ref()
            .and_then(|pending| pending.scope_owner)
            .expect("an aborted future scope retains its provisional owner");
        self.retire_provisional_resource_scope_owner(owner)
            .map_err(|_| ())?;
        self.pending_future_scope_open = None;
        Ok(())
    }

    pub(crate) fn pending_future_scope_open(&self) -> Option<ScopeId> {
        self.pending_future_scope_open
            .as_ref()
            .map(PendingFutureScopeOpenRecovery::scope)
    }

    pub(crate) fn settle_pending_future_scope_open(&mut self) -> Result<(), ()> {
        if self
            .pending_future_scope_open
            .as_ref()
            .is_some_and(|pending| pending.published)
        {
            self.commit_pending_future_scope_open().map_err(|_| ())?;
            let work = std::mem::take(
                &mut self
                    .pending_future_scope_open
                    .as_mut()
                    .expect("the published future scope retains its staged managed work")
                    .work,
            );
            drop(work);
            self.pending_future_scope_open = None;
            Ok(())
        } else {
            self.rollback_pending_future_scope_open()
        }
    }

    fn commit_pending_future_scope_open(&mut self) -> Result<ScopeId, ScopeError> {
        let scope = self
            .pending_future_scope_open
            .as_ref()
            .expect("one validated future scope commit remains installed")
            .scope();
        if !self
            .pending_future_scope_open
            .as_ref()
            .expect("one validated future scope commit remains installed")
            .published
        {
            let published = {
                let pending = self
                    .pending_future_scope_open
                    .as_ref()
                    .expect("one validated future scope commit remains installed");
                self.publish_scope_commit(&pending.prepared)
            };
            debug_assert_eq!(published, scope);
            self.pending_future_scope_open
                .as_mut()
                .expect("one published future scope commit remains installed")
                .published = true;
        }
        if self
            .pending_future_scope_open
            .as_ref()
            .expect("one published future scope commit remains installed")
            .announced_resources
            .is_none()
        {
            let announced = self.runtime().resources.borrow_mut().announce_scope(scope);
            self.pending_future_scope_open
                .as_mut()
                .expect("one published future scope commit remains installed")
                .announced_resources = Some(announced);
        }
        let pending = self
            .pending_future_scope_open
            .as_ref()
            .expect("one published future scope commit remains installed");
        let announced = pending
            .announced_resources
            .as_ref()
            .expect("one published future scope records its announced Resources");
        self.runtime()
            .invalidate_resource_dependencies_for_resources(
                announced.iter().map(|(_, resource)| *resource),
            );
        Ok(scope)
    }

    fn enter_scope_factory_recovery(&self, reason: ExtensionRestartReason) -> ScopeError {
        let reason = self
            .runtime()
            .request_restart_no_unwind(RuntimeRestartReason::Extension(reason));
        ScopeError::Runtime(RuntimeEntryError::RestartPending { reason })
    }

    fn enter_scope_factory_work_recovery(
        &self,
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
        origin: CodeOrigin,
        error: ScopeFactoryWorkError,
    ) -> ScopeError {
        let reason = match error {
            ScopeFactoryWorkError::Task(TaskError::DriverFailed { task }) => {
                RuntimeRestartReason::TaskDriverFailed {
                    owner: origin.owner(),
                    task,
                }
            }
            ScopeFactoryWorkError::Task(TaskError::Panicked { task }) => {
                RuntimeRestartReason::TaskPanicked {
                    owner: origin.owner(),
                    task,
                }
            }
            ScopeFactoryWorkError::Task(_) | ScopeFactoryWorkError::Subscription(_) => {
                RuntimeRestartReason::Extension(ExtensionRestartReason::ScopeFactoryOpenFailed {
                    extension,
                    local_key,
                    scope,
                })
            }
        };
        let reason = self.runtime().request_restart_no_unwind(reason);
        ScopeError::Runtime(RuntimeEntryError::RestartPending { reason })
    }

    pub(super) fn invoke_active_scope_factory(
        &mut self,
        invocation: &OpeningScopeFactoryInvocation,
        announce_resource: bool,
    ) -> Result<Option<PreparedScopeFactoryWork>, ScopeFactoryInvocationError> {
        let factory = invocation.factory().clone();
        let scope = invocation.scope();
        self.validate_scope_factory_invocation(invocation)?;
        let entry = self
            .runtime()
            .scope_factories
            .borrow_mut()
            .take(factory.id.slot())
            .map_err(|_| ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            })?;
        let exact = entry.origin == factory.id.origin()
            && entry.metadata.extension == factory.extension
            && entry.metadata.local_key == factory.local_key
            && entry.metadata.selector == factory.selector();
        let mut value = Some(entry.value);
        let result = exact.then(|| {
            catch_unwind(AssertUnwindSafe(|| {
                value
                    .as_mut()
                    .expect("a taken scope factory remains owned during invocation")
                    .invoke(self, invocation)
            }))
        });
        let restore = self
            .runtime()
            .scope_factories
            .try_borrow_mut()
            .ok()
            .map(|mut registry| {
                registry.restore(
                    factory.id.slot(),
                    value
                        .take()
                        .expect("one taken scope factory is restored once"),
                )
            });
        match restore {
            Some(Ok(())) => {}
            Some(Err(RestoreCodeError::Stale(value) | RestoreCodeError::Busy(value))) => {
                std::mem::forget(value);
                if let Some(Err(panic)) = result {
                    resume_unwind(panic);
                }
                return Err(ScopeFactoryInvocationError::Stale {
                    factory: Box::new(factory),
                    scope,
                });
            }
            None => {
                std::mem::forget(
                    value
                        .take()
                        .expect("a contended restore retains the taken scope factory"),
                );
                if let Some(Err(panic)) = result {
                    resume_unwind(panic);
                }
                return Err(ScopeFactoryInvocationError::Stale {
                    factory: Box::new(factory),
                    scope,
                });
            }
        }
        let Some(result) = result else {
            return Err(ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory),
                scope,
            });
        };
        match result {
            Ok(Ok(output)) => {
                self.validate_scope_factory_invocation(invocation)?;
                self.install_scope_factory_output(invocation, output, announce_resource)
            }
            Ok(Err(failure)) => Err(ScopeFactoryInvocationError::Author {
                factory: Box::new(factory),
                scope,
                failure: Box::new(failure),
            }),
            Err(panic) => resume_unwind(panic),
        }
    }

    fn validate_scope_factory_invocation(
        &self,
        invocation: &OpeningScopeFactoryInvocation,
    ) -> Result<(), ScopeFactoryInvocationError> {
        let factory = invocation.factory();
        let scope = invocation.scope();
        self.runtime()
            .extensions
            .borrow()
            .validate_scope_factory_invocation(invocation)
            .map_err(|_| ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            })?;
        let expected_kind = factory.selector().scope_kind();
        let kind_is_exact = if self
            .pending_future_scope_open
            .as_ref()
            .is_some_and(|pending| pending.scope() == scope)
        {
            let pending = self
                .pending_future_scope_open
                .as_ref()
                .expect("the exact pending future scope remains installed");
            self.runtime()
                .resource_scopes
                .borrow()
                .prepared_scope_descriptor(pending.prepared.open_authority())
                .is_ok_and(|(kind, _)| kind == expected_kind)
        } else {
            self.runtime()
                .resource_scopes
                .borrow()
                .validate_child_session_scope(scope, expected_kind)
                .is_ok()
        };
        if !kind_is_exact {
            return Err(ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            });
        }
        let Some(descriptor) = factory.descriptor.resource_output() else {
            return Ok(());
        };
        let Some(type_id) = factory.id.output_type() else {
            return Err(ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            });
        };
        self.runtime()
            .resources
            .borrow()
            .validate_extension_batch(
                &HashSet::new(),
                &[crate::resource::ErasedResourceInsert {
                    scope,
                    kind: expected_kind,
                    descriptor,
                    type_id,
                    actual_provider: crate::resource::ResourceProviderAuthority::Extension(
                        factory.extension,
                    ),
                }],
            )
            .map_err(|_| ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            })
    }

    fn install_scope_factory_output(
        &mut self,
        invocation: &OpeningScopeFactoryInvocation,
        output: ScopeFactoryInvocationOutput,
        announce_resource: bool,
    ) -> Result<Option<PreparedScopeFactoryWork>, ScopeFactoryInvocationError> {
        let factory = invocation.factory();
        let scope = invocation.scope();
        match output {
            ScopeFactoryInvocationOutput::Empty
                if matches!(
                    factory.descriptor.output(),
                    ScopeFactoryOutputDescriptor::Empty
                ) && factory.id.output_type().is_none() =>
            {
                Ok(None)
            }
            ScopeFactoryInvocationOutput::Resource(output) => {
                let exact = factory
                    .descriptor
                    .resource_output()
                    .is_some_and(|descriptor| *descriptor == output.descriptor)
                    && factory.id.output_type() == Some(output.type_id)
                    && output.carrier.origin() == invocation.origin()
                    && output.carrier.belongs_to(self.runtime());
                if !exact {
                    return Err(ScopeFactoryInvocationError::Stale {
                        factory: Box::new(factory.clone()),
                        scope,
                    });
                }
                let (origin, carrier, value) = output.carrier.into_registered_parts(self.runtime());
                debug_assert_eq!(origin, invocation.origin());
                let mut resources = self.runtime().resources.borrow_mut();
                if announce_resource {
                    resources.insert_erased(
                        scope,
                        output.descriptor,
                        output.type_id,
                        origin,
                        value,
                        carrier,
                    );
                } else {
                    resources.insert_erased_unannounced(
                        scope,
                        output.descriptor,
                        output.type_id,
                        origin,
                        value,
                        carrier,
                    );
                }
                Ok(None)
            }
            ScopeFactoryInvocationOutput::Task(task)
                if factory.descriptor.task_output()
                    && factory.id.output_type().is_none()
                    && task.extension == factory.extension
                    && task.local_key == factory.local_key
                    && task.scope == scope =>
            {
                Ok(Some(PreparedScopeFactoryWork::Task(task)))
            }
            ScopeFactoryInvocationOutput::Subscription(subscription)
                if factory.descriptor.subscription_output()
                    && factory.id.output_type().is_none()
                    && subscription.extension == factory.extension
                    && subscription.local_key == factory.local_key
                    && subscription.scope == scope
                    && subscription.origin == invocation.origin() =>
            {
                Ok(Some(PreparedScopeFactoryWork::Subscription(subscription)))
            }
            ScopeFactoryInvocationOutput::Empty => Err(ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            }),
            ScopeFactoryInvocationOutput::Task(_)
            | ScopeFactoryInvocationOutput::Subscription(_) => {
                Err(ScopeFactoryInvocationError::Stale {
                    factory: Box::new(factory.clone()),
                    scope,
                })
            }
        }
    }
}
