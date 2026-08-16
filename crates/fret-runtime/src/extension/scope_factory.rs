#![allow(
    dead_code,
    reason = "U8a scope-factory substrate stays private until focused facade authoring lands"
)]

use crate::application::Application;
use crate::census::{CodeCarrierKind, CodeLease, TransferableCodeCarrier};
use crate::code_registry::{CodeEntry, CodeRegistry, CodeSlotId, RestoreCodeError};
use crate::owner::CodeOrigin;
use crate::resource::{
    OwnedResourceDescriptor, PreparedScopeCommit, PreparedScopeOpen, Resource, ResourceId,
    ResourceSlotId, ScopeError, ScopeId, ScopeKind,
};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::task::dispose_panic_payload;
use std::any::{Any, TypeId};
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use super::ledger::{
    ExtensionChildSessionCloseClaim, ExtensionChildSessionError, OpeningExtensionChildSession,
};
use super::{ExtensionFailure, ExtensionId, ExtensionRestartReason, LocalContributionKey};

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
}

/// Exact code-free descriptor stored in the committed Extension graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopeFactoryDescriptor {
    selector: ScopeFactorySelector,
    output: ScopeFactoryOutputDescriptor,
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

    pub(crate) const fn selector(&self) -> ScopeFactorySelector {
        self.selector
    }

    pub(crate) const fn output(&self) -> &ScopeFactoryOutputDescriptor {
        &self.output
    }

    pub(crate) const fn resource_output(&self) -> Option<&OwnedResourceDescriptor> {
        match &self.output {
            ScopeFactoryOutputDescriptor::Resource(resource) => Some(resource),
            ScopeFactoryOutputDescriptor::Empty => None,
        }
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
}

impl PendingFutureScopeOpenRecovery {
    fn new(prepared: PreparedScopeCommit) -> Self {
        Self {
            prepared,
            claims: None,
            scope_owner: None,
            published: false,
            announced_resources: None,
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
    scope: ScopeId,
    factory: ActiveScopeFactory,
    child_origin: CodeOrigin,
    output_lease: Option<CodeLease>,
    output: Option<PreparedScopeFactoryResource>,
}

impl<'a> ScopeFactoryCx<'a> {
    fn new(
        app: &'a mut Application,
        scope: ScopeId,
        factory: ActiveScopeFactory,
        child_origin: CodeOrigin,
    ) -> Self {
        let output_lease = factory.descriptor.resource_output().map(|resource| {
            app.runtime().register_code_carrier(
                child_origin,
                CodeCarrierKind::TypedState,
                resource.diagnostic_name.to_string(),
            )
        });
        Self {
            app,
            scope,
            factory,
            child_origin,
            output_lease,
            output: None,
        }
    }

    pub(crate) fn provide_resource<T: 'static>(&mut self, resource: Resource<T>, value: T) {
        let expected = self
            .factory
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

    fn finish(mut self) -> Result<ScopeFactoryInvocationOutput, ExtensionFailure> {
        match self.factory.descriptor.output() {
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
        }
    }

    #[cfg(test)]
    pub(crate) const fn scope_for_test(&self) -> ScopeId {
        self.scope
    }

    #[cfg(test)]
    pub(crate) fn app_scope_for_test(&self) -> ScopeId {
        self.app.app_scope()
    }

    #[cfg(test)]
    pub(crate) fn scope_kind_for_test(&self) -> Result<ScopeKind, ScopeError> {
        self.app.scope_kind(self.scope)
    }
}

type ScopeFactoryFn =
    dyn for<'a> FnMut(&mut ScopeFactoryCx<'a>) -> Result<(), ExtensionFailure> + 'static;

pub(crate) struct PreparedScopeFactoryResource {
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) type_id: TypeId,
    pub(crate) carrier: TransferableCodeCarrier<Box<dyn Any>>,
}

pub(crate) enum ScopeFactoryInvocationOutput {
    Empty,
    Resource(PreparedScopeFactoryResource),
}

/// Type-erased executable factory retained only in the counted owner registry.
pub(crate) struct ManagedScopeFactory {
    callback: Box<ScopeFactoryFn>,
}

impl ManagedScopeFactory {
    pub(crate) fn new<F>(callback: F) -> Self
    where
        F: for<'a> FnMut(&mut ScopeFactoryCx<'a>) -> Result<(), ExtensionFailure> + 'static,
    {
        Self {
            callback: Box::new(callback),
        }
    }

    pub(crate) fn invoke(
        &mut self,
        app: &mut Application,
        scope: ScopeId,
        factory: ActiveScopeFactory,
        child_origin: CodeOrigin,
    ) -> Result<ScopeFactoryInvocationOutput, ExtensionFailure> {
        let mut cx = ScopeFactoryCx::new(app, scope, factory, child_origin);
        (self.callback)(&mut cx)?;
        cx.finish()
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
            return self.commit_pending_future_scope_open();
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
                Ok(Ok(())) => {}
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
            Ok(result) => result,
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
            self.commit_pending_future_scope_open()
                .map(|_| ())
                .map_err(|_| ())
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
        self.pending_future_scope_open = None;
        Ok(scope)
    }

    fn enter_scope_factory_recovery(&self, reason: ExtensionRestartReason) -> ScopeError {
        let reason = self
            .runtime()
            .request_restart_no_unwind(RuntimeRestartReason::Extension(reason));
        ScopeError::Runtime(RuntimeEntryError::RestartPending { reason })
    }

    pub(super) fn invoke_active_scope_factory(
        &mut self,
        invocation: &OpeningScopeFactoryInvocation,
        announce_resource: bool,
    ) -> Result<(), ScopeFactoryInvocationError> {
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
                    .invoke(self, scope, factory.clone(), invocation.origin())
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
    ) -> Result<(), ScopeFactoryInvocationError> {
        let factory = invocation.factory();
        let scope = invocation.scope();
        match output {
            ScopeFactoryInvocationOutput::Empty
                if factory.descriptor.resource_output().is_none()
                    && factory.id.output_type().is_none() =>
            {
                Ok(())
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
                Ok(())
            }
            ScopeFactoryInvocationOutput::Empty => Err(ScopeFactoryInvocationError::Stale {
                factory: Box::new(factory.clone()),
                scope,
            }),
        }
    }
}
