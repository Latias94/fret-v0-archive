#![allow(
    dead_code,
    reason = "U8a scope-factory substrate stays private until focused facade authoring lands"
)]

use crate::application::Application;
use crate::code_registry::{CodeEntry, CodeRegistry, CodeSlotId};
use crate::owner::CodeOrigin;
use crate::resource::{ScopeId, ScopeKind};

use super::{ExtensionFailure, ExtensionId, LocalContributionKey};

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
    pub(crate) local_key: LocalContributionKey,
    pub(crate) selector: ScopeFactorySelector,
    pub(crate) id: ScopeFactoryId,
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
