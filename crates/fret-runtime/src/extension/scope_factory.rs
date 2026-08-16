#![allow(
    dead_code,
    reason = "U8a scope-factory substrate stays private until focused facade authoring lands"
)]

use crate::application::Application;
use crate::code_registry::{CodeEntry, CodeRegistry, CodeSlotId, RestoreCodeError};
use crate::owner::CodeOrigin;
use crate::resource::{PreparedScopeCommit, PreparedScopeOpen, ScopeError, ScopeId, ScopeKind};
use crate::restart::{RuntimeEntryError, RuntimeRestartReason};
use crate::task::dispose_panic_payload;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use super::ledger::ExtensionChildSessionCloseClaim;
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

/// Exact code-free descriptor stored in the committed Extension graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ScopeFactoryDescriptor {
    selector: ScopeFactorySelector,
}

impl ScopeFactoryDescriptor {
    pub(crate) const fn new(selector: ScopeFactorySelector) -> Self {
        Self { selector }
    }

    pub(crate) const fn selector(self) -> ScopeFactorySelector {
        self.selector
    }
}

/// Generational registry identity for one installed factory implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ScopeFactoryId {
    origin: CodeOrigin,
    slot: CodeSlotId,
}

impl ScopeFactoryId {
    pub(crate) const fn new(origin: CodeOrigin, slot: CodeSlotId) -> Self {
        Self { origin, slot }
    }

    pub(crate) const fn origin(self) -> CodeOrigin {
        self.origin
    }

    pub(crate) const fn slot(self) -> CodeSlotId {
        self.slot
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScopeFactoryMetadata {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) selector: ScopeFactorySelector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActiveScopeFactory {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) selector: ScopeFactorySelector,
    pub(crate) id: ScopeFactoryId,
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
}

impl PendingFutureScopeOpenRecovery {
    fn new(prepared: PreparedScopeCommit) -> Self {
        Self {
            prepared,
            claims: None,
            scope_owner: None,
        }
    }

    pub(crate) const fn scope(&self) -> ScopeId {
        self.prepared.scope()
    }
}

pub(crate) enum ScopeFactoryInvocationError {
    Stale {
        factory: ActiveScopeFactory,
        scope: ScopeId,
    },
    Author {
        factory: ActiveScopeFactory,
        scope: ScopeId,
        failure: Box<ExtensionFailure>,
    },
}

impl ScopeFactoryInvocationError {
    pub(crate) const fn factory(&self) -> ActiveScopeFactory {
        match self {
            Self::Stale { factory, .. } | Self::Author { factory, .. } => *factory,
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
}

impl<'a> ScopeFactoryCx<'a> {
    fn new(app: &'a mut Application, scope: ScopeId) -> Self {
        Self { app, scope }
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
    ) -> Result<(), ExtensionFailure> {
        let mut cx = ScopeFactoryCx::new(app, scope);
        (self.callback)(&mut cx)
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
        let (factories, opening) = match cohort {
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
        if factories.is_empty() {
            return self.commit_pending_future_scope_open();
        }

        for factory in factories.iter().copied() {
            let first_fault = self.begin_unwind_first_fault_reservation(
                ExtensionRestartReason::ScopeFactoryPanicked {
                    extension: factory.extension,
                    local_key: factory.local_key,
                    scope,
                }
                .into(),
            );
            let invocation = catch_unwind(AssertUnwindSafe(|| {
                self.invoke_active_scope_factory(factory, scope)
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

        if self
            .activate_future_extension_child_sessions(opening)
            .is_err()
        {
            let factory = factories[0];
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

    fn commit_pending_future_scope_open(&mut self) -> Result<ScopeId, ScopeError> {
        let scope = {
            let pending = self
                .pending_future_scope_open
                .as_ref()
                .expect("one validated future scope commit remains installed");
            self.publish_scope_commit(&pending.prepared)
        };
        self.pending_future_scope_open = None;
        Ok(scope)
    }

    fn enter_scope_factory_recovery(&self, reason: ExtensionRestartReason) -> ScopeError {
        let reason = self
            .runtime()
            .request_restart_no_unwind(RuntimeRestartReason::Extension(reason));
        ScopeError::Runtime(RuntimeEntryError::RestartPending { reason })
    }

    pub(crate) fn invoke_active_scope_factory(
        &mut self,
        factory: ActiveScopeFactory,
        scope: ScopeId,
    ) -> Result<(), ScopeFactoryInvocationError> {
        let entry = self
            .runtime()
            .scope_factories
            .borrow_mut()
            .take(factory.id.slot())
            .map_err(|_| ScopeFactoryInvocationError::Stale { factory, scope })?;
        let exact = entry.origin == factory.id.origin()
            && entry.metadata.extension == factory.extension
            && entry.metadata.local_key == factory.local_key
            && entry.metadata.selector == factory.selector;
        let mut value = Some(entry.value);
        let result = exact.then(|| {
            catch_unwind(AssertUnwindSafe(|| {
                value
                    .as_mut()
                    .expect("a taken scope factory remains owned during invocation")
                    .invoke(self, scope)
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
                return Err(ScopeFactoryInvocationError::Stale { factory, scope });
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
                return Err(ScopeFactoryInvocationError::Stale { factory, scope });
            }
        }
        let Some(result) = result else {
            return Err(ScopeFactoryInvocationError::Stale { factory, scope });
        };
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(failure)) => Err(ScopeFactoryInvocationError::Author {
                factory,
                scope,
                failure: Box::new(failure),
            }),
            Err(panic) => resume_unwind(panic),
        }
    }
}
