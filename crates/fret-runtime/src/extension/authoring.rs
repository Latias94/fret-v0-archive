use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use serde::Serialize;

use crate::application::{Application, PanicPayload};
use crate::census::TransferableCodeCarrier;
use crate::handler::HandlerCategory;
use crate::owner::CodeOrigin;
use crate::resource::{Resource, ResourceError, ResourceProviderAuthority};
use crate::subscription::source::Source;
use crate::task::TaskCancellation;

use super::{
    ContributionMode, Extension, ExtensionActivationCx, ExtensionActivationError,
    ExtensionContributionKind, ExtensionId, ExtensionManifest, ExtensionManifestError,
    ExtensionPoint, ExtensionRegistrar, ExtensionScopeTarget, ExtensionStageError,
    ExtensionVersion, LocalContributionKey, ManagedScopeFactory, RejectedResourceContribution,
    ScopeFactoryCx, ScopeFactorySelector,
};

/// Capability marker for one root-session Subscription declaration.
pub enum SubscriptionSlot {}

/// Capability marker for one root-session Task declaration.
pub enum TaskSlot {}

/// Capability marker for one Application-targeted root-session Handler declaration.
pub enum HandlerSlot {}

/// Internal capability marker for one repeatable per-scope factory declaration.
pub(crate) enum ScopeFactorySlot {}

/// A move-only declaration receipt bound to one exact Extension builder.
///
/// The receipt carries no live runtime authority. Activating it only stores an inert recipe in the
/// originating builder; the runtime creates and consumes an exact-generation activation proof only
/// after commit.
#[must_use = "bind the declared Extension capability to one activation recipe"]
pub struct DeclaredSlot<K> {
    extension: ExtensionId,
    local_key: LocalContributionKey,
    declaration: ManagedCapabilityDeclaration,
    builder: Weak<RefCell<BuilderActivationState>>,
    _kind: PhantomData<fn(K) -> K>,
}

impl<K> DeclaredSlot<K> {
    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }
}

impl<K> std::fmt::Debug for DeclaredSlot<K> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeclaredSlot")
            .field("extension", &self.extension)
            .field("local_key", &self.local_key)
            .finish_non_exhaustive()
    }
}

/// A single-use capability bound to one committed Extension owner generation.
///
/// The runtime constructs this value only while running the builder-owned activation program.
/// Ordinary authors cannot construct, clone, retain, or apply it to another provider or revision.
#[must_use = "an Extension activation slot must be consumed by its matching runtime operation"]
pub(crate) struct ActivationSlot<K> {
    extension: ExtensionId,
    local_key: LocalContributionKey,
    revision: u64,
    origin: CodeOrigin,
    _kind: PhantomData<fn(K) -> K>,
}

impl<K> ActivationSlot<K> {
    fn new(
        extension: ExtensionId,
        local_key: LocalContributionKey,
        revision: u64,
        origin: CodeOrigin,
    ) -> Self {
        Self {
            extension,
            local_key,
            revision,
            origin,
            _kind: PhantomData,
        }
    }

    pub(crate) const fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub(crate) const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) const fn origin(&self) -> CodeOrigin {
        self.origin
    }
}

/// Structured failure returned by one runtime-managed Extension session callback.
///
/// The failure is ordinary author data. It cannot manufacture or replace a runtime-owned restart
/// disposition, and it contains no mutable Application, owner, epoch, scope, or dispatcher handle.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ExtensionFailure {
    code: &'static str,
    message: Arc<str>,
}

impl ExtensionFailure {
    pub fn new(code: &'static str, message: impl Into<Arc<str>>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub const fn code(&self) -> &'static str {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    fn resource(error: ResourceError) -> Self {
        Self::new("resource", error.to_string())
    }

    fn runtime(error: impl std::fmt::Display) -> Self {
        Self::new("runtime", error.to_string())
    }
}

/// Capabilities available during one exact runtime-managed root Extension session callback.
///
/// This callback context permits only provider-bound App Resource access. A managed Task receives
/// its separate cancellation-only factory input; nested Handler registration, child-scope,
/// ExtensionPoint, host, and publication capabilities remain unavailable until their own typed
/// session contracts land.
pub struct ExtensionSessionCx<'a> {
    app: &'a mut Application,
    extension: ExtensionId,
    local_key: LocalContributionKey,
    origin: CodeOrigin,
}

impl<'a> ExtensionSessionCx<'a> {
    pub(crate) fn new(
        app: &'a mut Application,
        extension: ExtensionId,
        local_key: LocalContributionKey,
        origin: CodeOrigin,
    ) -> Self {
        Self {
            app,
            extension,
            local_key,
            origin,
        }
    }

    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub fn read_resource<T: 'static, R>(
        &self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ExtensionFailure> {
        self.validate_resource(resource)?;
        self.app
            .read_resource(self.app.app_scope(), resource, read)
            .map_err(ExtensionFailure::resource)
    }

    pub fn update_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        update: impl FnOnce(&mut T) -> R,
    ) -> Result<R, ExtensionFailure> {
        self.validate_resource(resource)?;
        let scope = self.app.app_scope();
        self.app
            .update_resource(scope, resource, |value, _cx| update(value))
            .map_err(ExtensionFailure::resource)
    }

    fn validate_resource<T: 'static>(&self, resource: Resource<T>) -> Result<(), ExtensionFailure> {
        self.app
            .validate_origin(self.origin)
            .map_err(ExtensionFailure::runtime)?;
        resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.extension))
            .map_err(ExtensionFailure::resource)
    }
}

impl<K> std::fmt::Debug for ActivationSlot<K> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ActivationSlot")
            .field("extension", &self.extension)
            .field("local_key", &self.local_key)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

/// Extension definition failure before any live runtime owns the staged artifact.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionBuildError {
    #[error("Extension {extension} manifest is invalid: {message}")]
    InvalidManifest {
        extension: ExtensionId,
        message: Arc<str>,
    },
    #[error("Extension {extension} declared the nil local contribution key {local_key}")]
    InvalidLocalContributionKey {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Extension {extension} declared duplicate local contribution key {local_key}")]
    DuplicateLocalContributionKey {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Extension {extension} contribution {local_key} is invalid: {message}")]
    InvalidContribution {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        message: Arc<str>,
    },
    #[error("Extension builder for {extension} is already finished")]
    BuilderFinished { extension: ExtensionId },
    #[error("Extension builder for {extension} no longer exists")]
    BuilderDropped { extension: ExtensionId },
    #[error(
        "Extension {extension} has executable declarations without activation recipes: {pending:?}"
    )]
    MissingActivationRecipes {
        extension: ExtensionId,
        pending: Vec<LocalContributionKey>,
    },
    #[error(
        "Extension {extension} activation receipt {local_key} no longer names a pending declaration"
    )]
    StaleDeclaredSlot {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
}

impl ExtensionBuildError {
    fn manifest(extension: ExtensionId, error: ExtensionManifestError) -> Self {
        Self::InvalidManifest {
            extension,
            message: error.to_string().into(),
        }
    }

    fn stage(
        extension: ExtensionId,
        local_key: LocalContributionKey,
        error: ExtensionStageError,
    ) -> Self {
        match error {
            ExtensionStageError::Manifest(error) => Self::manifest(extension, error),
            ExtensionStageError::InvalidLocalContributionKey { .. } => {
                Self::InvalidLocalContributionKey {
                    extension,
                    local_key,
                }
            }
            ExtensionStageError::DuplicateLocalContributionKey { .. } => {
                Self::DuplicateLocalContributionKey {
                    extension,
                    local_key,
                }
            }
            error => Self::InvalidContribution {
                extension,
                local_key,
                message: error.to_string().into(),
            },
        }
    }
}

/// An activation recipe rejected before the builder takes ownership of its captured values.
pub struct RejectedActivation<R> {
    reason: ExtensionBuildError,
    recipe: R,
}

impl<R> RejectedActivation<R> {
    fn new(reason: ExtensionBuildError, recipe: R) -> Self {
        Self { reason, recipe }
    }

    pub fn reason(&self) -> &ExtensionBuildError {
        &self.reason
    }

    pub fn into_recipe(self) -> R {
        self.recipe
    }

    pub fn into_parts(self) -> (ExtensionBuildError, R) {
        (self.reason, self.recipe)
    }
}

impl<R> std::fmt::Debug for RejectedActivation<R> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedActivation")
            .field("reason", &self.reason)
            .field("recipe_type", &std::any::type_name::<R>())
            .finish_non_exhaustive()
    }
}

/// A Resource contribution rejected before the Extension builder takes its typed value.
pub struct RejectedExtensionResource<T> {
    local_key: LocalContributionKey,
    reason: ExtensionBuildError,
    value: T,
}

impl<T> RejectedExtensionResource<T> {
    fn new(local_key: LocalContributionKey, reason: ExtensionBuildError, value: T) -> Self {
        Self {
            local_key,
            reason,
            value,
        }
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub fn reason(&self) -> &ExtensionBuildError {
        &self.reason
    }

    pub fn into_value(self) -> T {
        self.value
    }

    pub fn into_parts(self) -> (ExtensionBuildError, T) {
        (self.reason, self.value)
    }
}

impl<T> std::fmt::Debug for RejectedExtensionResource<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedExtensionResource")
            .field("local_key", &self.local_key)
            .field("reason", &self.reason)
            .field("value_type", &std::any::type_name::<T>())
            .finish_non_exhaustive()
    }
}

/// Focused constructors for root-session Subscription activation recipes.
pub mod subscription {
    use crate::subscription::source::Source;

    /// An inert Subscription recipe captured by an [`Extension`](super::Extension) builder.
    ///
    /// Constructing the recipe does not activate the source or access a live runtime. Returning an
    /// [`ExtensionFailure`](super::ExtensionFailure) from the callback records one exact Callback
    /// diagnostic and cancels this Subscription; it does not claim state rollback or select a
    /// runtime restart disposition.
    pub struct Recipe<S, C> {
        pub(super) label: &'static str,
        pub(super) source: S,
        pub(super) callback: C,
    }

    impl<S, C> std::fmt::Debug for Recipe<S, C> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("SubscriptionRecipe")
                .field("label", &self.label)
                .field("source_type", &std::any::type_name::<S>())
                .field("callback_type", &std::any::type_name::<C>())
                .finish_non_exhaustive()
        }
    }

    pub fn listen<S, C>(label: &'static str, source: S, callback: C) -> Recipe<S, C>
    where
        S: Source,
        C: FnMut(
                S::Event,
                &mut super::ExtensionSessionCx<'_>,
            ) -> Result<(), super::ExtensionFailure>
            + 'static,
    {
        Recipe {
            label,
            source,
            callback,
        }
    }
}

/// Focused constructors for root-session Task activation recipes.
pub mod task {
    use std::future::Future;

    pub use crate::task::TaskCancellation;

    /// An inert sendable Task recipe captured by an [`Extension`](super::Extension) builder.
    ///
    /// The factory is not invoked until the runtime has committed the exact Extension generation,
    /// reserved executor admission, registered the Task carrier, and bound root-session retention.
    /// Dropping the public Task observation after activation therefore cannot detach or cancel the
    /// session-owned operation.
    pub struct Recipe<F> {
        pub(super) label: &'static str,
        pub(super) factory: F,
    }

    impl<F> std::fmt::Debug for Recipe<F> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("TaskRecipe")
                .field("label", &self.label)
                .field("factory_type", &std::any::type_name::<F>())
                .finish_non_exhaustive()
        }
    }

    pub fn run<F, Fut>(label: &'static str, factory: F) -> Recipe<F>
    where
        F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        Recipe { label, factory }
    }
}

/// Focused constructors for Application-targeted, unit-protocol root-session Handlers.
pub mod handler {
    use crate::handler::HandlerCategory;

    /// Code-free Handler route declaration captured in the committed Extension graph.
    ///
    /// V1 fixes the target to the Application root and the payload/response protocol to unit. The
    /// private category is the only route coordinate ordinary Extension authors can choose.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Declaration {
        pub(super) category: HandlerCategory,
    }

    /// An inert root-session Handler recipe captured by an [`Extension`](super::Extension)
    /// builder.
    pub struct Recipe<C> {
        pub(super) callback: C,
    }

    impl<C> std::fmt::Debug for Recipe<C> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("HandlerRecipe")
                .field("callback_type", &std::any::type_name::<C>())
                .finish_non_exhaustive()
        }
    }

    pub const fn event() -> Declaration {
        Declaration {
            category: HandlerCategory::Event,
        }
    }

    pub const fn action() -> Declaration {
        Declaration {
            category: HandlerCategory::Action,
        }
    }

    pub const fn command() -> Declaration {
        Declaration {
            category: HandlerCategory::Command,
        }
    }

    pub fn handle<C>(callback: C) -> Recipe<C>
    where
        C: FnMut(&mut super::ExtensionSessionCx<'_>) -> Result<(), super::ExtensionFailure>
            + 'static,
    {
        Recipe { callback }
    }
}

impl DeclaredSlot<HandlerSlot> {
    /// Bind this declaration to one runtime-managed root-session Handler recipe.
    pub fn bind<C>(
        self,
        recipe: handler::Recipe<C>,
    ) -> Result<(), Box<RejectedActivation<handler::Recipe<C>>>>
    where
        C: FnMut(&mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let Some(builder) = self.builder.upgrade() else {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderDropped {
                    extension: self.extension,
                },
                recipe,
            )));
        };
        let mut builder = builder.borrow_mut();
        if builder.finished {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderFinished {
                    extension: self.extension,
                },
                recipe,
            )));
        }
        match builder.pending.remove(&self.local_key) {
            Some(declaration) if declaration == self.declaration => {}
            Some(declaration) => {
                builder.pending.insert(self.local_key, declaration);
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    recipe,
                )));
            }
            None => {
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    recipe,
                )));
            }
        }
        let ManagedCapabilityDeclaration::Handler(category) = self.declaration else {
            unreachable!("a Handler slot carries one Handler declaration")
        };
        builder.steps.push_back(Box::new(ManagedHandlerStep {
            local_key: self.local_key,
            category,
            recipe: Some(ManagedHandlerRecipe::new(recipe.callback)),
        }));
        Ok(())
    }
}

impl DeclaredSlot<TaskSlot> {
    /// Bind this declaration to one runtime-managed root-session Task recipe.
    ///
    /// Executor admission, Task registration, session retention, and driver submission occur only
    /// after graph commit for the exact Extension owner generation. The builder never exposes the
    /// raw Task ticket, dispatcher, or spawner.
    pub fn bind<F, Fut>(
        self,
        recipe: task::Recipe<F>,
    ) -> Result<(), Box<RejectedActivation<task::Recipe<F>>>>
    where
        F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let Some(builder) = self.builder.upgrade() else {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderDropped {
                    extension: self.extension,
                },
                recipe,
            )));
        };
        let mut builder = builder.borrow_mut();
        if builder.finished {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderFinished {
                    extension: self.extension,
                },
                recipe,
            )));
        }
        match builder.pending.remove(&self.local_key) {
            Some(ManagedCapabilityDeclaration::Task) => {}
            Some(declaration) => {
                builder.pending.insert(self.local_key, declaration);
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    recipe,
                )));
            }
            None => {
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    recipe,
                )));
            }
        }
        builder.steps.push_back(Box::new(ManagedTaskStep {
            local_key: self.local_key,
            label: recipe.label,
            recipe: Some(ManagedTaskRecipe::new(recipe.factory)),
        }));
        Ok(())
    }
}

impl DeclaredSlot<SubscriptionSlot> {
    /// Bind this declaration to one root-session Subscription recipe.
    ///
    /// This consumes only builder-local authority. The source is activated later, after a complete
    /// graph commit creates the exact Extension owner generation and runtime-owned root session.
    pub fn bind<S, C>(
        self,
        recipe: subscription::Recipe<S, C>,
    ) -> Result<(), Box<RejectedActivation<subscription::Recipe<S, C>>>>
    where
        S: Source,
        C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
    {
        let Some(builder) = self.builder.upgrade() else {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderDropped {
                    extension: self.extension,
                },
                recipe,
            )));
        };
        let mut builder = builder.borrow_mut();
        if builder.finished {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderFinished {
                    extension: self.extension,
                },
                recipe,
            )));
        }
        match builder.pending.remove(&self.local_key) {
            Some(ManagedCapabilityDeclaration::Subscription) => {}
            Some(declaration) => {
                builder.pending.insert(self.local_key, declaration);
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    recipe,
                )));
            }
            None => {
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    recipe,
                )));
            }
        }
        builder.steps.push_back(Box::new(ManagedSubscriptionStep {
            local_key: self.local_key,
            label: recipe.label,
            recipe: Some(ManagedSubscriptionRecipe::new(
                recipe.source,
                recipe.callback,
            )),
        }));
        Ok(())
    }
}

#[allow(
    dead_code,
    reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
)]
impl DeclaredSlot<ScopeFactorySlot> {
    pub(crate) fn bind<F>(self, factory: F) -> Result<(), Box<RejectedActivation<F>>>
    where
        F: for<'a> FnMut(&mut ScopeFactoryCx<'a>) -> Result<(), ExtensionFailure> + 'static,
    {
        let Some(builder) = self.builder.upgrade() else {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderDropped {
                    extension: self.extension,
                },
                factory,
            )));
        };
        let mut builder = builder.borrow_mut();
        if builder.finished {
            return Err(Box::new(RejectedActivation::new(
                ExtensionBuildError::BuilderFinished {
                    extension: self.extension,
                },
                factory,
            )));
        }
        match builder.pending.remove(&self.local_key) {
            Some(declaration) if declaration == self.declaration => {}
            Some(declaration) => {
                builder.pending.insert(self.local_key, declaration);
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    factory,
                )));
            }
            None => {
                return Err(Box::new(RejectedActivation::new(
                    ExtensionBuildError::StaleDeclaredSlot {
                        extension: self.extension,
                        local_key: self.local_key,
                    },
                    factory,
                )));
            }
        }
        let ManagedCapabilityDeclaration::ScopeFactory(selector) = self.declaration else {
            unreachable!("a scope-factory slot carries one selector")
        };
        builder.steps.push_back(Box::new(ManagedScopeFactoryStep {
            local_key: self.local_key,
            selector,
            factory: Some(factory),
        }));
        Ok(())
    }
}

/// Inert third-party builder for one Extension generation.
///
/// It has no live Application, scheduler, host, renderer, registry, or source-activation access.
/// Executable recipes remain unadmitted author values until the Extension transaction reserves the
/// exact opening owner and transfers the complete activation program into one counted carrier.
pub struct ExtensionBuilder {
    extension: ExtensionId,
    registrar: Option<ExtensionRegistrar>,
    activation: Rc<RefCell<BuilderActivationState>>,
    replacement_policy: ExtensionBuilderReplacementPolicy,
}

/// Replacement dispositions available to the focused third-party Extension builder.
///
/// Typed migration remains a maintainer/runtime capability until the builder can declare both
/// exact codecs and migration routes. The facade therefore cannot construct a migration artifact
/// that is guaranteed to fail with `CodecMissing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionBuilderReplacementPolicy {
    Reject,
    Reset,
}

impl From<ExtensionBuilderReplacementPolicy> for super::ExtensionReplacementPolicy {
    fn from(policy: ExtensionBuilderReplacementPolicy) -> Self {
        match policy {
            ExtensionBuilderReplacementPolicy::Reject => Self::Reject,
            ExtensionBuilderReplacementPolicy::Reset => Self::Reset,
        }
    }
}

impl ExtensionBuilder {
    pub(crate) fn new(
        id: ExtensionId,
        name: impl Into<std::sync::Arc<str>>,
        version: ExtensionVersion,
    ) -> Result<Self, ExtensionBuildError> {
        let registrar = ExtensionRegistrar::new(ExtensionManifest::new(id, name, version))
            .map_err(|error| ExtensionBuildError::manifest(id, error))?;
        Ok(Self {
            extension: id,
            registrar: Some(registrar),
            activation: Rc::new(RefCell::new(BuilderActivationState::new())),
            replacement_policy: ExtensionBuilderReplacementPolicy::Reject,
        })
    }

    pub const fn extension(&self) -> ExtensionId {
        self.extension
    }

    /// Select the exact in-process disposition for an installed generation.
    ///
    /// Fresh installation ignores this field. Replacement remains `Reject` unless the author
    /// explicitly opts into a destructive `Reset`. Typed migration remains unavailable through
    /// the focused builder until it can declare exact codecs and migration routes.
    pub fn replacement_policy(
        &mut self,
        policy: ExtensionBuilderReplacementPolicy,
    ) -> Result<(), ExtensionBuildError> {
        if self.registrar.is_none() {
            return Err(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            });
        }
        self.replacement_policy = policy;
        Ok(())
    }

    pub fn provide_app_resource<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        resource: Resource<T>,
        value: T,
    ) -> Result<(), Box<RejectedExtensionResource<T>>> {
        let Some(registrar) = self.registrar.as_mut() else {
            return Err(Box::new(RejectedExtensionResource::new(
                local_key,
                ExtensionBuildError::BuilderFinished {
                    extension: self.extension,
                },
                value,
            )));
        };
        registrar
            .provide_resource(local_key, ExtensionScopeTarget::App, resource, value)
            .map_err(|rejected: Box<RejectedResourceContribution<T>>| {
                let local_key = rejected.local_key();
                let reason = rejected.reason().clone();
                let value = rejected.into_value();
                Box::new(RejectedExtensionResource::new(
                    local_key,
                    ExtensionBuildError::stage(self.extension, local_key, reason),
                    value,
                ))
            })
    }

    /// Declare one typed, code-free ExtensionPoint contract.
    pub fn extension_point<T>(
        &mut self,
        local_key: LocalContributionKey,
        point: ExtensionPoint<T>,
    ) -> Result<(), ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .extension_point(local_key, point)
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))
    }

    /// Contribute one App-scoped, serialized value to a declared ExtensionPoint.
    ///
    /// Workspace- and Window-scoped factories remain unavailable until their exact child-session
    /// contract lands; this method cannot manufacture a raw scope target.
    pub fn contribute_app<T: Serialize>(
        &mut self,
        local_key: LocalContributionKey,
        point: ExtensionPoint<T>,
        priority: i32,
        mode: ContributionMode,
        value: &T,
    ) -> Result<(), ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .contribute(
                local_key,
                ExtensionScopeTarget::App,
                point,
                priority,
                mode,
                value,
            )
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))
    }

    pub fn subscription(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Result<DeclaredSlot<SubscriptionSlot>, ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_owned_capability(local_key, ExtensionContributionKind::Subscription)
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, ManagedCapabilityDeclaration::Subscription);
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration: ManagedCapabilityDeclaration::Subscription,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    pub fn task(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Result<DeclaredSlot<TaskSlot>, ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_owned_capability(local_key, ExtensionContributionKind::Task)
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, ManagedCapabilityDeclaration::Task);
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration: ManagedCapabilityDeclaration::Task,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    pub fn handler(
        &mut self,
        local_key: LocalContributionKey,
        declaration: handler::Declaration,
    ) -> Result<DeclaredSlot<HandlerSlot>, ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_owned_handler(local_key, declaration.category)
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::Handler(declaration.category);
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration);
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    pub(crate) fn scope_factory(
        &mut self,
        local_key: LocalContributionKey,
        selector: ScopeFactorySelector,
    ) -> Result<DeclaredSlot<ScopeFactorySlot>, ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_scope_factory(local_key, selector)
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::ScopeFactory(selector);
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration);
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    pub fn finish(&mut self) -> Result<Extension, ExtensionBuildError> {
        let mut activation = self.activation.borrow_mut();
        if activation.finished || self.registrar.is_none() {
            return Err(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            });
        }
        if !activation.pending.is_empty() {
            return Err(ExtensionBuildError::MissingActivationRecipes {
                extension: self.extension,
                pending: activation.pending.keys().copied().collect(),
            });
        }
        activation.finished = true;
        let program = ManagedActivationProgram {
            extension: self.extension,
            steps: std::mem::take(&mut activation.steps),
        };
        drop(activation);

        let registrar = self
            .registrar
            .take()
            .expect("an open Extension builder retains its registrar");
        let mut extension = registrar.finish();
        extension.manifest = extension
            .manifest
            .clone()
            .replacement_policy(self.replacement_policy.into());
        if !program.steps.is_empty() {
            extension.set_managed_activation_program(program);
        }
        extension.mark_managed_builder_artifact();
        Ok(extension)
    }
}

impl std::fmt::Debug for ExtensionBuilder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let activation = self.activation.borrow();
        formatter
            .debug_struct("ExtensionBuilder")
            .field("extension", &self.extension)
            .field("pending_activation_count", &activation.pending.len())
            .field("bound_activation_count", &activation.steps.len())
            .field("finished", &activation.finished)
            .finish_non_exhaustive()
    }
}

struct BuilderActivationState {
    pending: BTreeMap<LocalContributionKey, ManagedCapabilityDeclaration>,
    steps: VecDeque<Box<dyn ManagedActivationStep>>,
    finished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManagedCapabilityDeclaration {
    Handler(HandlerCategory),
    Task,
    Subscription,
    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    ScopeFactory(ScopeFactorySelector),
}

impl BuilderActivationState {
    fn new() -> Self {
        Self {
            pending: BTreeMap::new(),
            steps: VecDeque::new(),
            finished: false,
        }
    }
}

impl Drop for BuilderActivationState {
    fn drop(&mut self) {
        debug_assert!(
            self.pending.is_empty() || !self.finished,
            "a finished Extension builder cannot retain unresolved activation slots"
        );
    }
}

pub(crate) struct ManagedActivationProgram {
    extension: ExtensionId,
    steps: VecDeque<Box<dyn ManagedActivationStep>>,
}

impl ManagedActivationProgram {
    pub(crate) fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub(crate) fn step_count(&self) -> usize {
        self.steps.len()
    }

    pub(crate) fn run(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError> {
        debug_assert_eq!(extension, self.extension);
        while let Some(step) = self.steps.front_mut() {
            step.activate(extension, revision, origin, cx)?;
            let completed = self
                .steps
                .pop_front()
                .expect("the activated managed step remains at the program front");
            drop(completed);
        }
        cx.activate_current_scope_factories()?;
        Ok(())
    }
}

impl Drop for ManagedActivationProgram {
    fn drop(&mut self) {
        let mut first_panic = None;
        while let Some(step) = self.steps.pop_front() {
            drop_managed_value(step, &mut first_panic);
        }
        resume_managed_drop_panic(first_panic);
    }
}

trait ManagedActivationStep {
    fn activate(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError>;
}

struct ManagedSubscriptionStep<S, C> {
    local_key: LocalContributionKey,
    label: &'static str,
    recipe: Option<ManagedSubscriptionRecipe<S, C>>,
}

struct ManagedTaskStep<F> {
    local_key: LocalContributionKey,
    label: &'static str,
    recipe: Option<ManagedTaskRecipe<F>>,
}

struct ManagedHandlerStep<C> {
    local_key: LocalContributionKey,
    category: HandlerCategory,
    recipe: Option<ManagedHandlerRecipe<C>>,
}

#[allow(
    dead_code,
    reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
)]
struct ManagedScopeFactoryStep<F> {
    local_key: LocalContributionKey,
    selector: ScopeFactorySelector,
    factory: Option<F>,
}

pub(crate) struct ManagedHandlerRecipe<C> {
    callback: Option<C>,
}

impl<C> ManagedHandlerRecipe<C> {
    fn new(callback: C) -> Self {
        Self {
            callback: Some(callback),
        }
    }

    pub(crate) fn into_callback(mut self) -> C {
        self.callback
            .take()
            .expect("a prepared managed Handler recipe transfers its callback once")
    }
}

impl<C> Drop for ManagedHandlerRecipe<C> {
    fn drop(&mut self) {
        let Some(callback) = self.callback.take() else {
            return;
        };
        let mut first_panic = None;
        drop_managed_value(callback, &mut first_panic);
        resume_managed_drop_panic(first_panic);
    }
}

pub(crate) struct ManagedTaskRecipe<F> {
    factory: Option<F>,
}

impl<F> ManagedTaskRecipe<F> {
    fn new(factory: F) -> Self {
        Self {
            factory: Some(factory),
        }
    }

    pub(crate) fn into_factory(mut self) -> F {
        self.factory
            .take()
            .expect("a prepared managed Task recipe transfers its factory once")
    }

    pub(crate) fn discard_preserving_primary(self) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(self))) {
            let _ = crate::task::dispose_panic_payload(panic);
        }
    }
}

impl<F> Drop for ManagedTaskRecipe<F> {
    fn drop(&mut self) {
        let Some(factory) = self.factory.take() else {
            return;
        };
        let mut first_panic = None;
        drop_managed_value(factory, &mut first_panic);
        resume_managed_drop_panic(first_panic);
    }
}

pub(crate) struct ManagedSubscriptionRecipe<S, C> {
    source: Option<S>,
    callback: Option<C>,
}

impl<S, C> ManagedSubscriptionRecipe<S, C> {
    pub(crate) fn new(source: S, callback: C) -> Self {
        Self {
            source: Some(source),
            callback: Some(callback),
        }
    }

    pub(crate) fn source(&self) -> &S {
        self.source
            .as_ref()
            .expect("a pending managed Subscription recipe retains its source")
    }

    pub(crate) fn into_parts(mut self) -> (S, C) {
        let source = self
            .source
            .take()
            .expect("a prepared managed Subscription recipe transfers its source once");
        let callback = self
            .callback
            .take()
            .expect("a prepared managed Subscription recipe transfers its callback once");
        (source, callback)
    }

    pub(crate) fn discard_preserving_primary(self) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(self))) {
            let _ = crate::task::dispose_panic_payload(panic);
        }
    }
}

impl<S, C> Drop for ManagedSubscriptionRecipe<S, C> {
    fn drop(&mut self) {
        let mut first_panic = None;
        if let Some(source) = self.source.take() {
            drop_managed_value(source, &mut first_panic);
        }
        if let Some(callback) = self.callback.take() {
            drop_managed_value(callback, &mut first_panic);
        }
        resume_managed_drop_panic(first_panic);
    }
}

fn drop_managed_value<T>(value: T, first_panic: &mut Option<PanicPayload>) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
        if first_panic.is_none() {
            *first_panic = Some(panic);
        } else {
            // A second author panic payload may itself own hostile Drop glue. The first failed
            // value already keeps the enclosing carrier as a restart blocker.
            std::mem::forget(panic);
        }
    }
}

fn resume_managed_drop_panic(panic: Option<PanicPayload>) {
    let Some(panic) = panic else {
        return;
    };
    if std::thread::panicking() {
        std::mem::forget(panic);
    } else {
        resume_unwind(panic);
    }
}

impl<S, C> ManagedActivationStep for ManagedSubscriptionStep<S, C>
where
    S: Source,
    C: FnMut(S::Event, &mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
{
    fn activate(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError> {
        let slot =
            ActivationSlot::<SubscriptionSlot>::new(extension, self.local_key, revision, origin);
        let prepared = cx.prepare_subscription_slot(
            slot,
            self.label,
            self.recipe
                .as_ref()
                .expect("a managed Subscription recipe activates once")
                .source(),
        )?;
        let recipe = self
            .recipe
            .take()
            .expect("a prepared managed Subscription recipe transfers once");
        let subscription = cx.start_prepared_subscription_slot(prepared, recipe)?;
        drop(subscription);
        Ok(())
    }
}

impl<C> ManagedActivationStep for ManagedHandlerStep<C>
where
    C: FnMut(&mut ExtensionSessionCx<'_>) -> Result<(), ExtensionFailure> + 'static,
{
    fn activate(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError> {
        let slot = ActivationSlot::<HandlerSlot>::new(extension, self.local_key, revision, origin);
        let prepared = cx.prepare_handler_slot(slot, self.category)?;
        let recipe = self
            .recipe
            .take()
            .expect("a prepared managed Handler recipe transfers once");
        cx.start_prepared_handler_slot(prepared, recipe)
    }
}

impl<F, Fut> ManagedActivationStep for ManagedTaskStep<F>
where
    F: FnOnce(TaskCancellation) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    fn activate(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError> {
        let slot = ActivationSlot::<TaskSlot>::new(extension, self.local_key, revision, origin);
        let prepared = cx.prepare_task_slot(slot, self.label)?;
        let recipe = self
            .recipe
            .take()
            .expect("a prepared managed Task recipe transfers once");
        let task = cx.start_prepared_task_slot(prepared, recipe)?;
        drop(task);
        Ok(())
    }
}

impl<F> ManagedActivationStep for ManagedScopeFactoryStep<F>
where
    F: for<'a> FnMut(&mut ScopeFactoryCx<'a>) -> Result<(), ExtensionFailure> + 'static,
{
    fn activate(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError> {
        let slot =
            ActivationSlot::<ScopeFactorySlot>::new(extension, self.local_key, revision, origin);
        let prepared = cx.prepare_scope_factory_slot(slot, self.selector)?;
        let factory = self
            .factory
            .take()
            .expect("a managed scope factory transfers once");
        cx.start_prepared_scope_factory_slot(prepared, ManagedScopeFactory::new(factory))
    }
}

pub(crate) enum StagedManagedActivationProgram {
    Unadmitted(ManagedActivationProgram),
    Admitted(TransferableCodeCarrier<ManagedActivationProgram>),
}

impl StagedManagedActivationProgram {
    pub(crate) fn step_count(&self) -> usize {
        match self {
            Self::Unadmitted(program) => program.step_count(),
            Self::Admitted(carrier) => carrier.value_ref().step_count(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::future::{Future as _, poll_fn};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use fret_core::AppWindowId;

    use crate::ExecCapabilities;
    use crate::census::CodeCarrierKind;
    use crate::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use crate::extension::ExtensionRestartReason;
    use crate::subscription::source::{
        ByteChannelSource, SourceActivation, SourceActivationError, SourceActivationReceipt,
        SourceCodec, SourceDecodeError, SourceDriverKind, SourceKindId, byte_channel,
    };

    use super::*;

    struct TestDispatcher;

    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {}

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[derive(Clone, Default)]
    struct RetainedSpawner {
        drivers: Arc<Mutex<Vec<SendDriver>>>,
    }

    unsafe impl FutureSpawner for RetainedSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.drivers.lock().unwrap().push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let drivers = Arc::clone(&self.drivers);
            Ok(unsafe {
                SendDriverPermit::new(move |driver| drivers.lock().unwrap().push(driver), || {})
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    impl RetainedSpawner {
        fn driver_count(&self) -> usize {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len()
        }

        fn poll_drivers(&self) -> Vec<Poll<()>> {
            let mut drivers = self
                .drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut pending = Vec::new();
            let mut outcomes = Vec::with_capacity(drivers.len());
            let mut context = Context::from_waker(Waker::noop());
            for mut driver in std::mem::take(&mut *drivers) {
                let outcome = Pin::new(&mut driver).poll(&mut context);
                if outcome.is_pending() {
                    pending.push(driver);
                }
                outcomes.push(outcome);
            }
            *drivers = pending;
            outcomes
        }

        fn drop_drivers(&self) {
            let drivers = std::mem::take(
                &mut *self
                    .drivers
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
            drop(drivers);
        }
    }

    #[derive(Default)]
    struct DroppingSpawner;

    unsafe impl FutureSpawner for DroppingSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            drop(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe { SendDriverPermit::new(drop, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct InlinePollingSpawner;

    unsafe impl FutureSpawner for InlinePollingSpawner {
        fn spawn_send(
            &self,
            mut driver: SendDriver,
        ) -> Result<(), FutureSpawnRejected<SendDriver>> {
            let mut context = Context::from_waker(Waker::noop());
            let _ = Pin::new(&mut driver).poll(&mut context);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe {
                SendDriverPermit::new(
                    |mut driver| {
                        let mut context = Context::from_waker(Waker::noop());
                        let _ = Pin::new(&mut driver).poll(&mut context);
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Clone, Copy)]
    enum DelayedInlineDriverAction {
        Drop,
        Poll,
    }

    thread_local! {
        static MANAGED_TASK_SUBMISSION_HOOK: RefCell<Option<Box<dyn FnOnce()>>> =
            RefCell::new(None);
    }

    fn install_managed_task_submission_hook(hook: impl FnOnce() + 'static) {
        MANAGED_TASK_SUBMISSION_HOOK.with(|slot| {
            let mut slot = slot.borrow_mut();
            assert!(
                slot.is_none(),
                "a managed Task test installs one submission hook"
            );
            *slot = Some(Box::new(hook));
        });
    }

    fn run_managed_task_submission_hook() {
        let hook = MANAGED_TASK_SUBMISSION_HOOK.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    struct ReaperFaultInlineSpawner {
        action: DelayedInlineDriverAction,
        delay: bool,
    }

    impl ReaperFaultInlineSpawner {
        fn run(&self, mut driver: SendDriver) {
            if self.delay {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            run_managed_task_submission_hook();
            if matches!(self.action, DelayedInlineDriverAction::Poll) {
                let mut context = Context::from_waker(Waker::noop());
                let _ = Pin::new(&mut driver).poll(&mut context);
            }
        }
    }

    unsafe impl FutureSpawner for ReaperFaultInlineSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.run(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let action = self.action;
            let delay = self.delay;
            Ok(unsafe {
                SendDriverPermit::new(
                    move |mut driver| {
                        if delay {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                        run_managed_task_submission_hook();
                        if matches!(action, DelayedInlineDriverAction::Poll) {
                            let mut context = Context::from_waker(Waker::noop());
                            let _ = Pin::new(&mut driver).poll(&mut context);
                        }
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    struct DelayedInlineSpawner {
        action: DelayedInlineDriverAction,
    }

    unsafe impl FutureSpawner for DelayedInlineSpawner {
        fn spawn_send(
            &self,
            mut driver: SendDriver,
        ) -> Result<(), FutureSpawnRejected<SendDriver>> {
            std::thread::sleep(std::time::Duration::from_millis(10));
            if matches!(self.action, DelayedInlineDriverAction::Poll) {
                let mut context = Context::from_waker(Waker::noop());
                let _ = Pin::new(&mut driver).poll(&mut context);
            }
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let action = self.action;
            Ok(unsafe {
                SendDriverPermit::new(
                    move |mut driver| {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        if matches!(action, DelayedInlineDriverAction::Poll) {
                            let mut context = Context::from_waker(Waker::noop());
                            let _ = Pin::new(&mut driver).poll(&mut context);
                        }
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct RejectingSpawner;

    unsafe impl FutureSpawner for RejectingSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Err(FutureSpawnRejected::new(
                FutureSpawnRejectReason::Unavailable,
                driver,
            ))
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Err(FutureSpawnRejectReason::Unavailable)
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    struct SendDropProbe(Arc<AtomicUsize>);

    impl Drop for SendDropProbe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct HandlerDropProbe(Rc<Cell<usize>>);

    impl Drop for HandlerDropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    fn managed_task_counts(app: &Application) -> (usize, usize) {
        let state = app
            .try_lifecycle_runtime_shutdown_state(
                &super::super::LifecycleExtensionShutdownReceipt::empty(),
            )
            .expect("managed Task tests observe an uncontended runtime state");
        (state.tasks, state.extension_capability_sets)
    }

    struct LateFailingSource;

    struct LatePanickingSource;

    struct PanicOnDrop;

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("managed activation callback drop panic");
        }
    }

    fn queue_panicking_owner_reap_during_managed_task_submission(app: &mut Application) {
        let entity = app
            .new_entity(PanicOnDrop)
            .expect("a managed Task test creates one independent owner");
        install_managed_task_submission_hook(move || drop(entity));
    }

    impl SourceCodec for LateFailingSource {
        type Event = ();
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0004);
        const SCHEMA: u32 = 1;

        fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(())
        }
    }

    unsafe impl Source for LateFailingSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            _activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            std::thread::sleep(std::time::Duration::from_millis(10));
            Err(SourceActivationError::new("late managed source failure"))
        }
    }

    impl SourceCodec for LatePanickingSource {
        type Event = ();
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0005);
        const SCHEMA: u32 = 1;

        fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(())
        }
    }

    unsafe impl Source for LatePanickingSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            _activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            std::thread::sleep(std::time::Duration::from_millis(10));
            panic!("late managed source activation panic");
        }
    }

    struct DispatchGateProbe {
        local_key: LocalContributionKey,
        source: Option<ByteChannelSource>,
        closed_observations: Rc<Cell<usize>>,
    }

    fn dispatch_gate_probe_callback(
        _event: Arc<[u8]>,
        _cx: &mut ExtensionSessionCx<'_>,
    ) -> Result<(), ExtensionFailure> {
        Ok(())
    }

    impl ManagedActivationStep for DispatchGateProbe {
        fn activate(
            &mut self,
            extension: ExtensionId,
            revision: u64,
            origin: CodeOrigin,
            cx: &mut ExtensionActivationCx<'_>,
        ) -> Result<(), ExtensionActivationError> {
            if !cx.user_dispatch_open_for_test() {
                self.closed_observations
                    .set(self.closed_observations.get() + 1);
            }
            let slot = ActivationSlot::<SubscriptionSlot>::new(
                extension,
                self.local_key,
                revision,
                origin,
            );
            let prepared = cx.prepare_subscription_slot(
                slot,
                "managed activation close-gate probe",
                self.source
                    .as_ref()
                    .expect("a gate probe source activates once"),
            )?;
            let recipe = ManagedSubscriptionRecipe::new(
                self.source
                    .take()
                    .expect("a gate probe source activates once"),
                dispatch_gate_probe_callback,
            );
            let subscription = cx.start_prepared_subscription_slot(prepared, recipe)?;
            drop(subscription);
            Ok(())
        }
    }

    #[test]
    fn managed_builder_freezes_the_explicit_replacement_policy() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0006);
        let mut default_builder = Extension::builder(
            extension,
            "managed-default-replacement-policy",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        assert_eq!(
            default_builder
                .finish()
                .unwrap()
                .manifest
                .replacement_policy_value(),
            crate::extension::ExtensionReplacementPolicy::Reject
        );

        let mut reset_builder = Extension::builder(
            extension,
            "managed-reset-replacement-policy",
            ExtensionVersion::new(1, 1, 0),
        )
        .unwrap();
        reset_builder
            .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
            .unwrap();
        assert_eq!(
            reset_builder
                .finish()
                .unwrap()
                .manifest
                .replacement_policy_value(),
            crate::extension::ExtensionReplacementPolicy::Reset
        );
    }

    #[test]
    fn managed_handler_activates_under_commit_gate_and_resolves_the_current_generation() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0001);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0002);
        let calls = Rc::new(Cell::new(0));
        let observed_identity = Rc::new(Cell::new(false));
        let calls_by_handler = Rc::clone(&calls);
        let identity_by_handler = Rc::clone(&observed_identity);
        let mut builder = Extension::builder(
            extension,
            "managed-handler-commit-gate",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .handler(local_key, handler::event())
            .unwrap()
            .bind(handler::handle(move |cx| {
                identity_by_handler.set(cx.extension() == extension && cx.local_key() == local_key);
                calls_by_handler.set(calls_by_handler.get() + 1);
                Ok(())
            }))
            .unwrap();

        let mut app = Application::new();
        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();

        assert!(commit.take_activation(extension).is_none());
        assert!(app.user_dispatch_open());
        app.invoke_extension_root_handler(extension, local_key)
            .unwrap();
        app.invoke_extension_root_handler(extension, local_key)
            .unwrap();
        assert_eq!(calls.get(), 2);
        assert!(observed_identity.get());
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn managed_handler_descriptor_changes_the_graph_fingerprint_but_callback_code_does_not() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0003);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0004);
        let fingerprint = |declaration: handler::Declaration, callback_value: usize| {
            let mut builder = Extension::builder(
                extension,
                "managed-handler-fingerprint",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .handler(local_key, declaration)
                .unwrap()
                .bind(handler::handle(move |_cx| {
                    let _ = callback_value;
                    Ok(())
                }))
                .unwrap();
            let mut app = Application::new();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
            app.extension_graph_fingerprint()
        };

        assert_eq!(
            fingerprint(handler::event(), 1),
            fingerprint(handler::event(), 2)
        );
        assert_ne!(
            fingerprint(handler::event(), 1),
            fingerprint(handler::command(), 1)
        );
    }

    #[test]
    fn managed_scope_factory_selector_changes_the_graph_fingerprint_but_callback_code_does_not() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0101);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0102);
        let fingerprint = |selector: ScopeFactorySelector, callback_value: usize| {
            let mut builder = Extension::builder(
                extension,
                "managed-scope-factory-fingerprint",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .scope_factory(local_key, selector)
                .unwrap()
                .bind(move |_cx| {
                    let _ = callback_value;
                    Ok(())
                })
                .unwrap();
            let mut app = Application::new();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
            app.extension_graph_fingerprint()
        };

        assert_eq!(
            fingerprint(ScopeFactorySelector::EachWorkspace, 1),
            fingerprint(ScopeFactorySelector::EachWorkspace, 2)
        );
        assert_ne!(
            fingerprint(ScopeFactorySelector::EachWorkspace, 1),
            fingerprint(ScopeFactorySelector::EachWindow, 1)
        );
    }

    #[test]
    fn managed_scope_factories_activate_the_complete_current_scope_cohort_in_stable_order() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0111);
        let workspace_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0112);
        let window_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0113);
        let workspace_high = crate::resource::ScopeKey::from_u128(0x1120);
        let workspace_low = crate::resource::ScopeKey::from_u128(0x1110);
        let window_high = crate::resource::ScopeKey::from_u128(0x1140);
        let window_low = crate::resource::ScopeKey::from_u128(0x1130);

        let mut app = Application::new();
        let workspace_high_scope = app
            .create_workspace_scope(workspace_high, "workspace-high")
            .unwrap();
        let workspace_low_scope = app
            .create_workspace_scope(workspace_low, "workspace-low")
            .unwrap();
        let window_high_scope = app
            .create_window_scope(window_high, "window-high", Some(workspace_high_scope))
            .unwrap();
        let window_low_scope = app
            .create_window_scope(window_low, "window-low", Some(workspace_low_scope))
            .unwrap();

        let calls = Rc::new(RefCell::new(Vec::new()));
        let drops = Rc::new(Cell::new(0));
        let app_scope = app.app_scope();
        let workspace_calls = Rc::clone(&calls);
        let window_calls = Rc::clone(&calls);
        let workspace_probe = HandlerDropProbe(Rc::clone(&drops));
        let window_probe = HandlerDropProbe(Rc::clone(&drops));
        let mut workspace_invocations = 0;
        let mut builder = Extension::builder(
            extension,
            "managed-current-scope-factories",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(workspace_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| {
                let _ = &workspace_probe;
                workspace_invocations += 1;
                assert!(workspace_invocations <= 2);
                assert_eq!(cx.app_scope_for_test(), app_scope);
                workspace_calls
                    .borrow_mut()
                    .push((workspace_factory, cx.scope_for_test()));
                Ok(())
            })
            .unwrap();
        builder
            .scope_factory(window_factory, ScopeFactorySelector::EachWindow)
            .unwrap()
            .bind(move |cx| {
                let _ = &window_probe;
                window_calls
                    .borrow_mut()
                    .push((window_factory, cx.scope_for_test()));
                Ok(())
            })
            .unwrap();

        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(commit.take_activation(extension).is_none());
        assert!(app.user_dispatch_open());
        assert_eq!(
            calls.borrow().as_slice(),
            [
                (workspace_factory, workspace_low_scope),
                (workspace_factory, workspace_high_scope),
                (window_factory, window_low_scope),
                (window_factory, window_high_scope),
            ]
        );
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 2);
        assert_eq!(drops.get(), 0);
        let origin = {
            let owner = app.runtime().extensions.borrow().owner(extension).unwrap();
            app.owner_origin(owner).unwrap()
        };
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 2);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            4
        );

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 0);
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
        assert_eq!(drops.get(), 2);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn managed_scope_factory_opens_each_future_scope_before_publication() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0131);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0132);
        let first_key = crate::resource::ScopeKey::from_u128(0x1310);
        let second_key = crate::resource::ScopeKey::from_u128(0x1320);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let calls_by_factory = Rc::clone(&calls);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scope-factory",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| {
                let scope = cx.scope_for_test();
                assert!(matches!(
                    cx.scope_kind_for_test(),
                    Err(crate::resource::ScopeError::Opening { scope: opening })
                        if opening == scope
                ));
                calls_by_factory.borrow_mut().push(scope);
                Ok(())
            })
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(calls.borrow().is_empty());

        let first = app
            .create_workspace_scope(first_key, "first future Workspace")
            .unwrap();
        let second = app
            .create_workspace_scope(second_key, "second future Workspace")
            .unwrap();

        assert_eq!(calls.borrow().as_slice(), [first, second]);
        assert_eq!(
            app.resolve_extension_scope_target(ExtensionScopeTarget::Workspace(first_key))
                .unwrap(),
            first
        );
        assert_eq!(
            app.resolve_extension_scope_target(ExtensionScopeTarget::Workspace(second_key))
                .unwrap(),
            second
        );
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            2
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scope_close_retains_the_exact_child_claim_until_owner_retirement_finishes() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0133);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0134);
        let key = crate::resource::ScopeKey::from_u128(0x1330);
        let mut builder = Extension::builder(
            extension,
            "managed-scope-close-claim",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(|_| Ok(()))
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let scope = app
            .create_workspace_scope(key, "scope with one child session")
            .unwrap();
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];
        let child_origin = app.owner_origin(child).unwrap();
        let blocker = app.runtime().register_code_carrier(
            child_origin,
            CodeCarrierKind::CodeRegistry,
            "scope-close child blocker",
        );

        assert!(matches!(
            app.close_workspace_scope(
                scope,
                crate::resource::WorkspaceClosePolicy::CloseWindows,
            ),
            Err(crate::resource::ResourceError::Owner(
                crate::owner::OwnerError::ActiveCarriers { owner },
            )) if owner == child
        ));
        assert_eq!(app.pending_extension_scope_close_scope(), Some(scope));
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            1
        );
        let rejected_uninstall = app.begin_uninstall_extension(extension).unwrap_err();
        assert!(matches!(
            rejected_uninstall,
            crate::extension::ExtensionError::SafePointBusy { owner } if owner == child
        ));

        drop(blocker);
        app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();

        assert_eq!(app.pending_extension_scope_close_scope(), None);
        assert!(matches!(
            app.scope_kind(scope),
            Err(crate::resource::ScopeError::Stale { scope: stale }) if stale == scope
        ));
        assert!(matches!(
            app.owner_state(child),
            Err(crate::owner::OwnerError::Stale { owner }) if owner == child
        ));
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 1);

        let replacement = app
            .create_workspace_scope(key, "replacement scope generation")
            .unwrap();
        assert_ne!(replacement, scope);
        let replacement_child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(replacement)
            .unwrap()[0];
        assert_ne!(replacement_child, child);
        assert!(
            app.runtime()
                .extensions
                .borrow()
                .child_session_owners_for_scope(scope)
                .unwrap()
                .is_empty()
        );
        app.close_workspace_scope(
            replacement,
            crate::resource::WorkspaceClosePolicy::CloseWindows,
        )
        .unwrap();
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn detaching_windows_closes_only_the_workspace_child_session() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0135);
        let workspace_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0136);
        let window_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0137);
        let workspace_key = crate::resource::ScopeKey::from_u128(0x1350);
        let window_key = crate::resource::ScopeKey::from_u128(0x1360);
        let mut builder = Extension::builder(
            extension,
            "managed-detached-workspace-child",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(workspace_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(|_| Ok(()))
            .unwrap();
        builder
            .scope_factory(window_factory, ScopeFactorySelector::EachWindow)
            .unwrap()
            .bind(|_| Ok(()))
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let workspace = app
            .create_workspace_scope(workspace_key, "detached Workspace")
            .unwrap();
        let window = app
            .create_window_scope(window_key, "surviving Window", Some(workspace))
            .unwrap();
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            2
        );

        app.close_workspace_scope(
            workspace,
            crate::resource::WorkspaceClosePolicy::DetachWindows,
        )
        .unwrap();

        assert_eq!(app.window_workspace(window).unwrap(), None);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            1
        );
        app.close_window_scope(window).unwrap();
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn future_scope_factory_author_failure_aborts_the_scope_and_allows_exact_retry() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0141);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0142);
        let key = crate::resource::ScopeKey::from_u128(0x1410);
        let fail_next = Rc::new(Cell::new(true));
        let fail_by_factory = Rc::clone(&fail_next);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let calls_by_factory = Rc::clone(&calls);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scope-rejection",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| {
                calls_by_factory.borrow_mut().push(cx.scope_for_test());
                if fail_by_factory.replace(false) {
                    Err(ExtensionFailure::new(
                        "future-scope-rejected",
                        "the provisional Workspace was rejected",
                    ))
                } else {
                    Ok(())
                }
            })
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let owner_baseline = app.lifecycle_extension_owner_count();
        let rejected = app
            .create_workspace_scope(key, "rejected future Workspace")
            .unwrap_err();
        let rejected_scope = match rejected {
            crate::resource::ScopeError::ExtensionFactoryRejected {
                extension: failed_extension,
                local_key,
                scope,
                failure,
            } => {
                assert_eq!(failed_extension, extension);
                assert_eq!(local_key, factory);
                assert_eq!(failure.code(), "future-scope-rejected");
                assert_eq!(failure.message(), "the provisional Workspace was rejected");
                scope
            }
            other => panic!("unexpected future-scope rejection: {other:?}"),
        };

        assert!(matches!(
            app.scope_kind(rejected_scope),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == rejected_scope
        ));
        assert!(matches!(
            app.resolve_extension_scope_target(ExtensionScopeTarget::Workspace(key)),
            Err(crate::resource::ScopeError::MissingKey {
                kind: crate::resource::ScopeKind::Workspace,
                key: missing,
            }) if missing == key
        ));
        assert_eq!(app.lifecycle_extension_owner_count(), owner_baseline);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(app.extension_restart_reason(), None);

        let retried = app
            .create_workspace_scope(key, "retried future Workspace")
            .unwrap();
        assert_ne!(retried, rejected_scope);
        assert_eq!(calls.borrow().as_slice(), [rejected_scope, retried]);
        assert_eq!(app.lifecycle_extension_owner_count(), owner_baseline + 1);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            1
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn future_scope_factory_panic_restores_factory_custody_and_fails_closed() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0151);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0152);
        let key = crate::resource::ScopeKey::from_u128(0x1510);
        let observed = Rc::new(Cell::new(None));
        let observed_by_factory = Rc::clone(&observed);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scope-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| -> Result<(), ExtensionFailure> {
                observed_by_factory.set(Some(cx.scope_for_test()));
                panic!("future scope factory panic")
            })
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let owner_baseline = app.lifecycle_extension_owner_count();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.create_workspace_scope(key, "panicking future Workspace");
        }));

        assert!(panic.is_err());
        let rejected_scope = observed
            .get()
            .expect("the future factory must observe its provisional scope");
        assert!(matches!(
            app.scope_kind(rejected_scope),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == rejected_scope
        ));
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 1);
        assert_eq!(app.lifecycle_extension_owner_count(), owner_baseline);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ScopeFactoryPanicked {
                extension,
                local_key: factory,
                scope: rejected_scope,
            })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn future_scope_open_ignores_active_extensions_without_scope_factories() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0161);
        let key = crate::resource::ScopeKey::from_u128(0x1610);
        let mut builder = Extension::builder(
            extension,
            "pure-data-extension",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let scope = app
            .create_workspace_scope(key, "Workspace without factories")
            .unwrap();

        assert_eq!(
            app.scope_kind(scope),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn managed_scope_factory_current_cohort_failure_keeps_the_committed_graph_under_recovery() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0121);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0122);
        let workspace_high = crate::resource::ScopeKey::from_u128(0x1220);
        let workspace_low = crate::resource::ScopeKey::from_u128(0x1210);

        let mut app = Application::new();
        let workspace_high_scope = app
            .create_workspace_scope(workspace_high, "workspace-high")
            .unwrap();
        let workspace_low_scope = app
            .create_workspace_scope(workspace_low, "workspace-low")
            .unwrap();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let drops = Rc::new(Cell::new(0));
        let calls_by_factory = Rc::clone(&calls);
        let probe = HandlerDropProbe(Rc::clone(&drops));
        let mut builder = Extension::builder(
            extension,
            "managed-current-scope-factory-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| {
                let _ = &probe;
                let scope = cx.scope_for_test();
                calls_by_factory.borrow_mut().push(scope);
                if scope == workspace_high_scope {
                    return Err(ExtensionFailure::new(
                        "workspace-bootstrap-failed",
                        "the second current Workspace rejected its child session",
                    ));
                }
                Ok(())
            })
            .unwrap();

        let rejected = match app.install_extension(builder.finish().unwrap()) {
            Ok(_) => panic!("a failed current-scope factory cannot reopen ordinary dispatch"),
            Err(rejected) => rejected,
        };

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::ScopeFactoryActivationFailed {
                extension: failed,
                local_key,
                scope,
                failure,
            } if *failed == extension
                && *local_key == factory
                && *scope == workspace_high_scope
                && failure.code() == "workspace-bootstrap-failed"
                && failure.message() == "the second current Workspace rejected its child session"
        ));
        assert!(rejected.extensions().is_empty());
        assert_eq!(app.extension_graph_fingerprint().extension_count(), 1);
        assert_eq!(
            calls.borrow().as_slice(),
            [workspace_low_scope, workspace_high_scope]
        );
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 0);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            2
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_handler_failure_is_owned_author_data_and_does_not_disable_the_handler() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0005);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0006);
        let fail_next = Rc::new(Cell::new(true));
        let fail_by_handler = Rc::clone(&fail_next);
        let mut builder = Extension::builder(
            extension,
            "managed-handler-author-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .handler(local_key, handler::action())
            .unwrap()
            .bind(handler::handle(move |_cx| {
                if fail_by_handler.replace(false) {
                    Err(ExtensionFailure::new("expected", "ordinary author failure"))
                } else {
                    Ok(())
                }
            }))
            .unwrap();
        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        assert!(matches!(
            app.invoke_extension_root_handler(extension, local_key),
            Err(ExtensionActivationError::Handler(
                crate::handler::HandlerError::ExtensionCallbackFailed {
                    extension: failed_extension,
                    local_key: failed_key,
                    ref code,
                    ref message,
                }
            )) if failed_extension == extension
                && failed_key == local_key
                && code.as_ref() == "expected"
                && message.as_ref() == "ordinary author failure"
        ));
        assert_eq!(app.restart_reason(), None);
        app.invoke_extension_root_handler(extension, local_key)
            .unwrap();
    }

    #[test]
    fn managed_handler_panic_commits_the_exact_extension_first_fault() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0007);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0008);
        let mut builder = Extension::builder(
            extension,
            "managed-handler-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .handler(local_key, handler::command())
            .unwrap()
            .bind(handler::handle(|_cx| -> Result<(), ExtensionFailure> {
                panic!("managed Handler panic")
            }))
            .unwrap();
        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.invoke_extension_root_handler(extension, local_key);
        }));

        assert!(panic.is_err());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::HandlerPanicked {
                extension,
                local_key,
            })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_handler_keys_are_provider_local() {
        let first_extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0009);
        let second_extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_000a);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_000b);
        let first_calls = Rc::new(Cell::new(0));
        let second_calls = Rc::new(Cell::new(0));
        let mut app = Application::new();

        for (extension, calls) in [
            (first_extension, Rc::clone(&first_calls)),
            (second_extension, Rc::clone(&second_calls)),
        ] {
            let mut builder = Extension::builder(
                extension,
                "provider-local-managed-handler",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .handler(local_key, handler::event())
                .unwrap()
                .bind(handler::handle(move |_cx| {
                    calls.set(calls.get() + 1);
                    Ok(())
                }))
                .unwrap();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        }

        app.invoke_extension_root_handler(first_extension, local_key)
            .unwrap();
        app.invoke_extension_root_handler(second_extension, local_key)
            .unwrap();
        assert_eq!(first_calls.get(), 1);
        assert_eq!(second_calls.get(), 1);
    }

    #[test]
    fn handler_activation_rejects_a_route_that_differs_from_the_committed_descriptor() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_000f);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0010);
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            extension,
            "managed-handler-descriptor-mismatch",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(local_key, HandlerCategory::Event)
            .unwrap();
        let mut app = Application::new();
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(extension).unwrap();

        let error = app
            .activate_extension(activation, |cx| {
                cx.register_handler(
                    local_key,
                    crate::handler::HandlerRoute::new(
                        HandlerCategory::Command,
                        crate::handler::HandlerTarget::Application,
                    ),
                    |_| {},
                )
                .map(|_| ())
            })
            .unwrap_err();

        assert!(matches!(
            error,
            ExtensionActivationError::Extension(
                super::super::ExtensionError::HandlerCategoryMismatch {
                    extension: failed_extension,
                    local_key: failed_key,
                    declared: HandlerCategory::Event,
                    requested: HandlerCategory::Command,
                }
            ) if failed_extension == extension && failed_key == local_key
        ));
        assert_eq!(app.runtime().handlers.borrow().entry_count_for_test(), 0);
        assert_eq!(managed_task_counts(&app).1, 0);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
    }

    #[test]
    fn handler_activation_rejects_an_entity_target_for_the_root_descriptor() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0013);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0014);
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            extension,
            "managed-handler-target-mismatch",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .declare_owned_handler(local_key, HandlerCategory::Event)
            .unwrap();
        let mut app = Application::new();
        let target = app
            .new_entity(())
            .expect("the target mismatch test creates one live Entity target");
        let mut commit = app.install_extension(registrar.finish()).unwrap();
        let activation = commit.take_activation(extension).unwrap();

        let error = app
            .activate_extension(activation, |cx| {
                cx.register_handler(
                    local_key,
                    crate::handler::HandlerRoute::new(
                        HandlerCategory::Event,
                        crate::handler::HandlerTarget::Entity(target.id()),
                    ),
                    |_| {},
                )
                .map(|_| ())
            })
            .unwrap_err();

        assert!(matches!(
            error,
            ExtensionActivationError::Handler(crate::handler::HandlerError::TargetMismatch)
        ));
        assert_eq!(app.runtime().handlers.borrow().entry_count_for_test(), 0);
        assert_eq!(managed_task_counts(&app).1, 0);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
    }

    #[test]
    fn managed_handler_replacement_and_uninstall_resolve_only_the_current_generation() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0011);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0012);
        let first_calls = Rc::new(Cell::new(0));
        let second_calls = Rc::new(Cell::new(0));
        let first_drops = Rc::new(Cell::new(0));
        let second_drops = Rc::new(Cell::new(0));

        let build = |version: ExtensionVersion, calls: Rc<Cell<usize>>, drops: Rc<Cell<usize>>| {
            let mut builder =
                Extension::builder(extension, "managed-handler-generation", version).unwrap();
            builder
                .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
                .unwrap();
            let probe = HandlerDropProbe(drops);
            builder
                .handler(local_key, handler::event())
                .unwrap()
                .bind(handler::handle(move |_cx| {
                    let _ = &probe;
                    calls.set(calls.get() + 1);
                    Ok(())
                }))
                .unwrap();
            builder.finish().unwrap()
        };

        let mut app = Application::new();
        let _ = app
            .install_extension(build(
                ExtensionVersion::new(1, 0, 0),
                Rc::clone(&first_calls),
                Rc::clone(&first_drops),
            ))
            .unwrap();
        let (stale_handler, category) = app
            .runtime()
            .extensions
            .borrow()
            .resolve_active_handler(extension, local_key)
            .unwrap();
        app.invoke_extension_root_handler(extension, local_key)
            .unwrap();

        let mut replacement = app
            .begin_replace_extension(build(
                ExtensionVersion::new(1, 1, 0),
                Rc::clone(&second_calls),
                Rc::clone(&second_drops),
            ))
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut replacement),
            Poll::Ready(Ok(_))
        ));

        assert_eq!(first_drops.get(), 1);
        assert!(matches!(
            app.invoke_handler(
                stale_handler,
                crate::handler::HandlerRoute::new(
                    category,
                    crate::handler::HandlerTarget::Application,
                ),
            ),
            Err(crate::handler::HandlerError::Stale { .. })
        ));
        app.invoke_extension_root_handler(extension, local_key)
            .unwrap();
        assert_eq!(first_calls.get(), 1);
        assert_eq!(second_calls.get(), 1);

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(second_drops.get(), 1);
        assert!(matches!(
            app.invoke_extension_root_handler(extension, local_key),
            Err(ExtensionActivationError::Extension(
                super::super::ExtensionError::MissingExtension { .. }
            ))
        ));
        assert_eq!(app.runtime().handlers.borrow().entry_count_for_test(), 0);
        assert_eq!(managed_task_counts(&app).1, 0);
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn later_managed_recipe_failure_removes_an_earlier_handler_before_dispatch_reopens() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_000c);
        let handler_key =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_000d);
        let task_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_000e);
        let drops = Rc::new(Cell::new(0));
        let probe = HandlerDropProbe(Rc::clone(&drops));
        let mut builder = Extension::builder(
            extension,
            "managed-handler-later-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .handler(handler_key, handler::event())
            .unwrap()
            .bind(handler::handle(move |_cx| {
                let _ = &probe;
                Ok(())
            }))
            .unwrap();
        builder
            .task(task_key)
            .unwrap()
            .bind(task::run("rejected later managed Task", |_cancel| async {}))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RejectingSpawner),
        );

        let rejected = app
            .install_extension(builder.finish().unwrap())
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired { .. }
        ));
        assert_eq!(drops.get(), 1);
        assert_eq!(app.runtime().handlers.borrow().entry_count_for_test(), 0);
        assert_eq!(managed_task_counts(&app).1, 0);
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_runs_after_commit_and_natural_completion_releases_session_retention() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0001);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0002);
        let ran = Arc::new(AtomicUsize::new(0));
        let observed_cancellation = Arc::new(AtomicBool::new(false));
        let mut builder = Extension::builder(
            extension,
            "managed-task-natural-completion",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let ran_by_task = Arc::clone(&ran);
        let cancellation_by_task = Arc::clone(&observed_cancellation);
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task natural completion",
                move |cancellation| async move {
                    ran_by_task.fetch_add(1, Ordering::SeqCst);
                    cancellation_by_task.store(cancellation.is_cancelled(), Ordering::SeqCst);
                },
            ))
            .unwrap();
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );

        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();

        assert!(commit.take_activation(extension).is_none());
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(managed_task_counts(&app), (1, 1));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        assert!(!observed_cancellation.load(Ordering::SeqCst));
        assert!(app.poll_async_work().made_progress());
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn managed_task_completion_is_not_rewritten_as_cancellation_by_uninstall() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0009);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_000a);
        let cancellation = Arc::new(Mutex::new(None));
        let mut builder = Extension::builder(
            extension,
            "managed-task-completed-before-uninstall",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let cancellation_by_task = Arc::clone(&cancellation);
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task completed before uninstall",
                move |task_cancellation| {
                    *cancellation_by_task.lock().unwrap() = Some(task_cancellation);
                    async {}
                },
            ))
            .unwrap();
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(commit.take_activation(extension).is_none());
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert_eq!(managed_task_counts(&app), (1, 1));

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        let removed = match app.poll_extension_transaction(&mut uninstall) {
            Poll::Ready(Ok(commit)) => commit,
            _ => panic!("a completed managed Task should not delay uninstall"),
        };

        assert_eq!(removed.removed(), [extension]);
        assert!(
            !cancellation
                .lock()
                .unwrap()
                .as_ref()
                .expect("the completed Task exposes its cancellation view")
                .is_cancelled()
        );
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn managed_task_uninstall_waits_for_driver_acknowledgement() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0003);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0004);
        let future_drops = Arc::new(AtomicUsize::new(0));
        let mut builder = Extension::builder(
            extension,
            "managed-task-uninstall",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let future_probe = SendDropProbe(Arc::clone(&future_drops));
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task uninstall wait",
                move |cancellation| async move {
                    let _future_probe = future_probe;
                    poll_fn(move |cx| {
                        if cancellation.is_cancelled() {
                            Poll::Ready(())
                        } else {
                            cx.waker().wake_by_ref();
                            Poll::Pending
                        }
                    })
                    .await;
                },
            ))
            .unwrap();
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(commit.take_activation(extension).is_none());
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Pending
        ));
        assert_eq!(managed_task_counts(&app), (1, 1));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert_eq!(future_drops.load(Ordering::SeqCst), 1);
        assert!(app.poll_async_work().made_progress());
        let removed = match app.poll_extension_transaction(&mut uninstall) {
            Poll::Ready(Ok(commit)) => commit,
            _ => panic!("managed Task uninstall did not complete after acknowledgement"),
        };

        assert_eq!(removed.removed(), [extension]);
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(app.restart_reason().is_none());
    }

    #[test]
    fn managed_task_executor_rejection_drops_the_recipe_without_runtime_residue() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0005);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0006);
        let drops = Arc::new(AtomicUsize::new(0));
        let mut builder = Extension::builder(
            extension,
            "managed-task-executor-rejection",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let probe = SendDropProbe(Arc::clone(&drops));
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task rejected executor",
                move |_cancellation| {
                    let _ = &probe;
                    async {}
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RejectingSpawner),
        );

        let rejected = match app.install_extension(builder.finish().unwrap()) {
            Ok(_) => panic!("executor rejection must reject managed activation"),
            Err(rejected) => rejected,
        };

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::ActivationFailed { extension: failed },
            } if *failed == extension
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_executor_drop_during_activation_requires_runtime_recovery() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_000b);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_000c);
        let drops = Arc::new(AtomicUsize::new(0));
        let mut builder = Extension::builder(
            extension,
            "managed-task-inline-driver-drop",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let probe = SendDropProbe(Arc::clone(&drops));
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task inline driver drop",
                move |_cancellation| {
                    let _ = &probe;
                    async {}
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(DroppingSpawner),
        );

        assert!(app.install_extension(builder.finish().unwrap()).is_err());
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskDriverFailed { .. })
        ));
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_driver_failure_precedes_a_pending_owner_reaper_panic() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0015);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0016);
        let mut builder = Extension::builder(
            extension,
            "managed-task-driver-failure-reaper-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task driver failure before reaper panic",
                |_cancellation| async {},
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(ReaperFaultInlineSpawner {
                action: DelayedInlineDriverAction::Drop,
                delay: false,
            }),
        );
        queue_panicking_owner_reap_during_managed_task_submission(&mut app);

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.install_extension(builder.finish().unwrap())
        }));

        assert!(
            result
                .expect("the secondary owner reaper panic remains isolated")
                .is_err()
        );
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskDriverFailed { .. })
        ));
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_inline_driver_drop_crossing_deadline_preserves_runtime_disposition() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0011);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0012);
        let mut builder = Extension::builder(
            extension,
            "managed-task-deadline-driver-drop",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task late inline driver drop",
                |_cancellation| async {},
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(DelayedInlineSpawner {
                action: DelayedInlineDriverAction::Drop,
            }),
        );
        app.set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));

        let rejected = app
            .install_extension(builder.finish().unwrap())
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::ActivationDeadlineExceeded { extensions },
            } if extensions == &vec![extension]
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![extension],
            })
        );
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_deadline_precedes_a_pending_owner_reaper_panic() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0017);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0018);
        let mut builder = Extension::builder(
            extension,
            "managed-task-deadline-reaper-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task deadline before reaper panic",
                |_cancellation| async {},
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(ReaperFaultInlineSpawner {
                action: DelayedInlineDriverAction::Drop,
                delay: true,
            }),
        );
        app.set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));
        queue_panicking_owner_reap_during_managed_task_submission(&mut app);

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.install_extension(builder.finish().unwrap())
        }));

        let rejected = result
            .expect("the secondary owner reaper panic remains isolated")
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::ActivationDeadlineExceeded { extensions },
            } if extensions == &vec![extension]
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![extension],
            })
        );
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_executor_drop_after_activation_requires_runtime_recovery() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_000d);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_000e);
        let future_drops = Arc::new(AtomicUsize::new(0));
        let mut builder = Extension::builder(
            extension,
            "managed-task-late-driver-drop",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let future_probe = SendDropProbe(Arc::clone(&future_drops));
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task late driver drop",
                move |_cancellation| async move {
                    let _future_probe = future_probe;
                    poll_fn(|_cx| Poll::<()>::Pending).await;
                },
            ))
            .unwrap();
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(commit.take_activation(extension).is_none());
        assert_eq!(spawner.poll_drivers(), [Poll::Pending]);

        spawner.drop_drivers();
        assert_eq!(future_drops.load(Ordering::SeqCst), 1);
        assert!(app.poll_async_work().made_progress());

        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskDriverFailed { .. })
        ));
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_inline_panic_blocks_activation_before_dispatch_reopens() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_000f);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0010);
        let mut builder = Extension::builder(
            extension,
            "managed-task-inline-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task inline panic",
                |_cancellation| async move {
                    panic!("managed Task inline panic");
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(InlinePollingSpawner),
        );

        assert!(app.install_extension(builder.finish().unwrap()).is_err());
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskPanicked { .. })
        ));
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_panic_precedes_a_pending_owner_reaper_panic() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0019);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_001a);
        let mut builder = Extension::builder(
            extension,
            "managed-task-panic-reaper-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task panic before reaper panic",
                |_cancellation| async move {
                    panic!("managed Task primary panic");
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(ReaperFaultInlineSpawner {
                action: DelayedInlineDriverAction::Poll,
                delay: false,
            }),
        );
        queue_panicking_owner_reap_during_managed_task_submission(&mut app);

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.install_extension(builder.finish().unwrap())
        }));

        assert!(
            result
                .expect("the secondary owner reaper panic remains isolated")
                .is_err()
        );
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskPanicked { .. })
        ));
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_inline_panic_crossing_deadline_preserves_runtime_disposition() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0013);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0014);
        let mut builder = Extension::builder(
            extension,
            "managed-task-deadline-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task late inline panic",
                |_cancellation| async move {
                    panic!("managed Task late inline panic");
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(DelayedInlineSpawner {
                action: DelayedInlineDriverAction::Poll,
            }),
        );
        app.set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));

        let rejected = app
            .install_extension(builder.finish().unwrap())
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::ActivationDeadlineExceeded { extensions },
            } if extensions == &vec![extension]
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![extension],
            })
        );
        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_task_panic_reaps_the_session_and_requests_runtime_recovery() {
        let extension = ExtensionId::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0007);
        let local_key = LocalContributionKey::from_u128(0x0a71_20a0_0000_0000_0000_0000_0000_0008);
        let mut builder = Extension::builder(
            extension,
            "managed-task-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(local_key)
            .unwrap()
            .bind(task::run(
                "managed Task panic",
                |_cancellation| async move {
                    panic!("managed Task future panic");
                },
            ))
            .unwrap();
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(commit.take_activation(extension).is_none());

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(app.poll_async_work().made_progress());

        assert_eq!(managed_task_counts(&app), (0, 0));
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskPanicked { .. })
        ));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn managed_activation_keeps_ordinary_dispatch_closed_until_every_recipe_finishes() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0001);
        let first = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0002);
        let second = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0003);
        let observations = Rc::new(Cell::new(0));
        let mut builder = Extension::builder(
            extension,
            "managed-activation-close-gate",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let mut senders = Vec::new();

        for local_key in [first, second] {
            let (sender, source) = byte_channel();
            senders.push(sender);
            builder
                .registrar
                .as_mut()
                .expect("an open builder retains its registrar")
                .declare_owned_capability(local_key, ExtensionContributionKind::Subscription)
                .unwrap();
            builder
                .activation
                .borrow_mut()
                .steps
                .push_back(Box::new(DispatchGateProbe {
                    local_key,
                    source: Some(source),
                    closed_observations: Rc::clone(&observations),
                }));
        }

        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();

        assert_eq!(observations.get(), 2);
        assert!(app.user_dispatch_open());
        assert!(commit.take_activation(extension).is_none());
        drop(senders);
    }

    #[test]
    fn managed_source_failure_crossing_deadline_preserves_runtime_disposition() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0006);
        let local_key = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0007);
        let mut builder = Extension::builder(
            extension,
            "managed-source-deadline-error",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let panic_on_drop = PanicOnDrop;
        builder
            .subscription(local_key)
            .unwrap()
            .bind(subscription::listen(
                "late managed failing source",
                LateFailingSource,
                move |_, _cx| {
                    let _ = &panic_on_drop;
                    Ok(())
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        app.set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.install_extension(builder.finish().unwrap())
        }));

        let rejected = result
            .expect("secondary callback cleanup panic must remain isolated")
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::ActivationDeadlineExceeded { extensions },
            } if extensions == &vec![extension]
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![extension],
            })
        );
    }

    #[test]
    fn managed_source_panic_crossing_deadline_preserves_runtime_disposition() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0008);
        let local_key = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0009);
        let mut builder = Extension::builder(
            extension,
            "managed-source-deadline-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .subscription(local_key)
            .unwrap()
            .bind(subscription::listen(
                "late managed panicking source",
                LatePanickingSource,
                |_, _cx| Ok(()),
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        app.set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.install_extension(builder.finish().unwrap());
        }));

        assert!(panic.is_err());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationDeadlineExceeded {
                extensions: vec![extension],
            })
        );
    }
}
