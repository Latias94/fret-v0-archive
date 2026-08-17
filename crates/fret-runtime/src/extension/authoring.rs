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
use crate::resource::{
    OwnedResourceDescriptor, Resource, ResourceError, ResourceId, ResourceMigration,
    ResourceMutation, ResourceProviderAuthority, ResourceRetention, ResourceSchema, ResourceScopes,
};
use crate::subscription::source::Source;
use crate::task::TaskCancellation;

use super::{
    ContributionMode, Extension, ExtensionActivationCx, ExtensionActivationError,
    ExtensionContributionKind, ExtensionDependency, ExtensionId, ExtensionManifest,
    ExtensionManifestError, ExtensionPoint, ExtensionRegistrar, ExtensionScopeTarget,
    ExtensionStageError, ExtensionVersion, ExtensionVersionReq, LocalContributionKey,
    ManagedScopeFactory, ManagedScopeResourceMutation, RejectedResourceContribution,
    ScopeFactoryCx, ScopeFactorySelector, ScopeResourceMutationDescriptor,
};

/// Capability marker for one root-session Subscription declaration.
pub enum SubscriptionSlot {}

/// Capability marker for one root-session Task declaration.
pub enum TaskSlot {}

/// Capability marker for one Application-targeted root-session Handler declaration.
pub enum HandlerSlot {}

/// Internal capability marker for one repeatable per-scope factory declaration.
pub(crate) enum ScopeFactorySlot {}

/// Capability marker for one typed Resource produced for every matching scope generation.
pub struct ScopeResourceSlot<T>(PhantomData<fn() -> T>);

/// Capability marker for one provider-defined operation on a typed scoped Resource factory.
pub struct ScopeResourceMutationSlot<T>(PhantomData<fn() -> T>);

/// Capability marker for one runtime-managed Task created for every matching scope generation.
pub enum ScopeTaskSlot {}

/// Capability marker for one runtime-managed Subscription created for every matching scope.
pub enum ScopeSubscriptionSlot {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScopeResourceAuthoringDescriptor {
    id: ResourceId,
    diagnostic_name: &'static str,
    schema: ResourceSchema,
    scopes: ResourceScopes,
    retention: ResourceRetention,
    provider: ResourceProviderAuthority,
}

impl ScopeResourceAuthoringDescriptor {
    const fn from_resource<T>(resource: Resource<T>) -> Self {
        Self {
            id: resource.id(),
            diagnostic_name: resource.diagnostic_name(),
            schema: resource.schema(),
            scopes: resource.scopes(),
            retention: resource.retention(),
            provider: resource.provider_authority(),
        }
    }

    const fn resource<T>(self) -> Resource<T> {
        let resource = Resource::new(
            self.id,
            self.diagnostic_name,
            self.schema,
            self.scopes,
            self.retention,
        );
        match self.provider {
            ResourceProviderAuthority::Runtime => resource,
            ResourceProviderAuthority::Extension(extension) => {
                resource.provided_by_extension(extension)
            }
        }
    }
}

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
            .update_resource_from_origin(self.origin, scope, resource, |value, _cx| update(value))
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
    #[error("Extension {extension} declared invalid dependency {dependency}")]
    InvalidDependency {
        extension: ExtensionId,
        dependency: ExtensionId,
    },
    #[error("Extension {extension} declared duplicate dependency {dependency}")]
    DuplicateDependency {
        extension: ExtensionId,
        dependency: ExtensionId,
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
        match error {
            ExtensionManifestError::InvalidDependency { dependency } => Self::InvalidDependency {
                extension,
                dependency,
            },
            ExtensionManifestError::DuplicateDependency { dependency } => {
                Self::DuplicateDependency {
                    extension,
                    dependency,
                }
            }
            error => Self::InvalidManifest {
                extension,
                message: error.to_string().into(),
            },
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

/// A rejected focused migratable Resource declaration with exact author-value custody.
pub struct RejectedExtensionMigratableResource<T> {
    local_key: LocalContributionKey,
    reason: ExtensionBuildError,
    value: T,
    migration: ResourceMigration<T>,
}

impl<T> RejectedExtensionMigratableResource<T> {
    fn new(
        local_key: LocalContributionKey,
        reason: ExtensionBuildError,
        value: T,
        migration: ResourceMigration<T>,
    ) -> Self {
        Self {
            local_key,
            reason,
            value,
            migration,
        }
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub fn reason(&self) -> &ExtensionBuildError {
        &self.reason
    }

    pub fn into_parts(self) -> (ExtensionBuildError, T, ResourceMigration<T>) {
        (self.reason, self.value, self.migration)
    }
}

impl<T> std::fmt::Debug for RejectedExtensionMigratableResource<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedExtensionMigratableResource")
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

/// Focused constructors for typed per-scope Resource factories.
pub mod scoped_resource {
    /// An inert factory recipe captured by an [`Extension`](super::Extension) builder.
    ///
    /// The callback receives no runtime context. It may only produce the value declared by the
    /// matching `each_workspace_resource` or `each_window_resource` slot. The runtime invokes it
    /// under exact child-session custody before a future scope becomes visible.
    pub struct Recipe<F> {
        pub(super) factory: F,
    }

    impl<F> std::fmt::Debug for Recipe<F> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("ScopedResourceRecipe")
                .field("factory_type", &std::any::type_name::<F>())
                .finish_non_exhaustive()
        }
    }

    pub fn provide<T, F>(factory: F) -> Recipe<F>
    where
        F: FnMut() -> Result<T, super::ExtensionFailure> + 'static,
    {
        Recipe { factory }
    }

    /// An inert provider-defined replacement operation for one scoped Resource.
    ///
    /// The callback receives the current value by shared reference and returns a complete
    /// replacement. An ordinary [`ExtensionFailure`](super::ExtensionFailure) leaves the old value
    /// and revision unchanged. The runtime stores the callback only in the exact provider's counted
    /// registry carrier and re-resolves the current child session for every invocation.
    pub struct MutationRecipe<C> {
        pub(super) callback: C,
    }

    impl<C> std::fmt::Debug for MutationRecipe<C> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("ScopedResourceMutationRecipe")
                .field("callback_type", &std::any::type_name::<C>())
                .finish_non_exhaustive()
        }
    }

    pub fn replace<T, C>(callback: C) -> MutationRecipe<C>
    where
        T: 'static,
        C: FnMut(&T) -> Result<T, super::ExtensionFailure> + 'static,
    {
        MutationRecipe { callback }
    }
}

/// Focused constructors for per-scope managed Task factories.
pub mod scoped_task {
    use std::future::Future;

    pub use crate::task::TaskCancellation;

    /// An inert repeatable Task recipe captured by an [`Extension`](super::Extension) builder.
    ///
    /// Each matching scope invocation must construct a fresh `FnOnce` Task factory. Executor
    /// admission and the exact child Task record are prepared while the scope is still private;
    /// the runtime does not submit the driver until the complete current cohort is active or the
    /// future scope has committed.
    pub struct Recipe<F> {
        pub(super) label: &'static str,
        pub(super) factory: F,
    }

    impl<F> std::fmt::Debug for Recipe<F> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("ScopedTaskRecipe")
                .field("label", &self.label)
                .field("factory_type", &std::any::type_name::<F>())
                .finish_non_exhaustive()
        }
    }

    pub fn run<F, T, Fut>(label: &'static str, factory: F) -> Recipe<F>
    where
        F: FnMut() -> Result<T, super::ExtensionFailure> + 'static,
        T: FnOnce(TaskCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        Recipe { label, factory }
    }
}

/// Focused constructors for per-scope managed Subscription factories.
pub mod scoped_subscription {
    use crate::subscription::source::Source;

    /// An inert repeatable Subscription recipe captured by an [`Extension`](super::Extension)
    /// builder.
    ///
    /// Each matching scope invocation constructs one fresh source and callback pair. Source
    /// registration remains private until the complete current cohort is active or the future
    /// scope has committed. The callback receives only the source event; richer scoped context is
    /// intentionally not part of this contract.
    pub struct Recipe<F> {
        pub(super) label: &'static str,
        pub(super) factory: F,
    }

    impl<F> std::fmt::Debug for Recipe<F> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("ScopedSubscriptionRecipe")
                .field("label", &self.label)
                .field("factory_type", &std::any::type_name::<F>())
                .finish_non_exhaustive()
        }
    }

    pub fn listen<F, S, C>(label: &'static str, factory: F) -> Recipe<F>
    where
        F: FnMut() -> Result<(S, C), super::ExtensionFailure> + 'static,
        S: Source,
        C: FnMut(S::Event) -> Result<(), super::ExtensionFailure> + 'static,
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

impl<T: 'static> DeclaredSlot<ScopeResourceSlot<T>> {
    /// Bind this declaration to one typed value factory for every matching scope generation.
    pub fn bind<F>(
        self,
        recipe: scoped_resource::Recipe<F>,
    ) -> Result<(), Box<RejectedActivation<scoped_resource::Recipe<F>>>>
    where
        F: FnMut() -> Result<T, ExtensionFailure> + 'static,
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
        let ManagedCapabilityDeclaration::ScopeResource {
            descriptor,
            authoring,
        } = self.declaration
        else {
            unreachable!("a scoped Resource slot carries one exact Resource declaration")
        };
        builder
            .steps
            .push_back(Box::new(ManagedScopeResourceFactoryStep {
                local_key: self.local_key,
                descriptor,
                resource: authoring.resource(),
                factory: Some(recipe.factory),
            }));
        Ok(())
    }
}

impl<T: 'static> DeclaredSlot<ScopeResourceMutationSlot<T>> {
    /// Bind this declaration to one synchronous provider-owned replacement callback.
    pub fn bind<C>(
        self,
        recipe: scoped_resource::MutationRecipe<C>,
    ) -> Result<(), Box<RejectedActivation<scoped_resource::MutationRecipe<C>>>>
    where
        C: FnMut(&T) -> Result<T, ExtensionFailure> + 'static,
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
        let ManagedCapabilityDeclaration::ScopeResourceMutation { descriptor } = self.declaration
        else {
            unreachable!("a scoped Resource mutation slot carries one exact declaration")
        };
        builder
            .steps
            .push_back(Box::new(ManagedScopeResourceMutationStep {
                local_key: self.local_key,
                descriptor,
                callback: Some(recipe.callback),
                _type: PhantomData,
            }));
        Ok(())
    }
}

impl DeclaredSlot<ScopeTaskSlot> {
    /// Bind this declaration to one fresh managed Task factory per matching scope generation.
    pub fn bind<F, T, Fut>(
        self,
        recipe: scoped_task::Recipe<F>,
    ) -> Result<(), Box<RejectedActivation<scoped_task::Recipe<F>>>>
    where
        F: FnMut() -> Result<T, ExtensionFailure> + 'static,
        T: FnOnce(TaskCancellation) -> Fut + Send + 'static,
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
        let ManagedCapabilityDeclaration::ScopeTask { descriptor } = self.declaration else {
            unreachable!("a scoped Task slot carries one exact Task declaration")
        };
        builder
            .steps
            .push_back(Box::new(ManagedScopeTaskFactoryStep::<F, T, Fut> {
                local_key: self.local_key,
                descriptor,
                label: recipe.label,
                factory: Some(recipe.factory),
                _task: PhantomData,
            }));
        Ok(())
    }
}

impl DeclaredSlot<ScopeSubscriptionSlot> {
    /// Bind this declaration to one fresh managed Subscription factory per matching scope.
    pub fn bind<F, S, C>(
        self,
        recipe: scoped_subscription::Recipe<F>,
    ) -> Result<(), Box<RejectedActivation<scoped_subscription::Recipe<F>>>>
    where
        F: FnMut() -> Result<(S, C), ExtensionFailure> + 'static,
        S: Source,
        C: FnMut(S::Event) -> Result<(), ExtensionFailure> + 'static,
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
        let ManagedCapabilityDeclaration::ScopeSubscription { descriptor } = self.declaration
        else {
            unreachable!("a scoped Subscription slot carries one exact Subscription declaration")
        };
        builder
            .steps
            .push_back(Box::new(ManagedScopeSubscriptionFactoryStep::<F, S, C> {
                local_key: self.local_key,
                descriptor,
                label: recipe.label,
                factory: Some(recipe.factory),
                _subscription: PhantomData,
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
/// `Migrate` is meaningful only when every Resource that must cross the replacement boundary has
/// an exact typed migration declaration. Missing codecs or routes are normal pre-close rejection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionBuilderReplacementPolicy {
    Reject,
    Reset,
    Migrate,
}

impl From<ExtensionBuilderReplacementPolicy> for super::ExtensionReplacementPolicy {
    fn from(policy: ExtensionBuilderReplacementPolicy) -> Self {
        match policy {
            ExtensionBuilderReplacementPolicy::Reject => Self::Reject,
            ExtensionBuilderReplacementPolicy::Reset => Self::Reset,
            ExtensionBuilderReplacementPolicy::Migrate => Self::Migrate,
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
    /// explicitly opts into a destructive `Reset` or declares exact typed routes and selects
    /// `Migrate`.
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

    /// Require another Extension at any version before this definition can enter the graph.
    pub fn required_dependency(
        &mut self,
        extension: ExtensionId,
    ) -> Result<(), ExtensionBuildError> {
        self.required_dependency_version(extension, ExtensionVersionReq::Any)
    }

    /// Require another Extension under one explicit code-free version requirement.
    pub fn required_dependency_version(
        &mut self,
        extension: ExtensionId,
        requirement: ExtensionVersionReq,
    ) -> Result<(), ExtensionBuildError> {
        self.declare_dependency(ExtensionDependency::required(extension, requirement))
    }

    /// Declare an optional graph edge without making the provider's absence an error.
    ///
    /// This edge affects topology only. It does not grant Resource, contribution, or execution
    /// authority over the provider.
    pub fn optional_dependency(
        &mut self,
        extension: ExtensionId,
    ) -> Result<(), ExtensionBuildError> {
        self.optional_dependency_version(extension, ExtensionVersionReq::Any)
    }

    /// Declare an optional graph edge with one explicit code-free version requirement.
    ///
    /// A present provider must satisfy the requirement. An absent provider is accepted, and the
    /// edge still grants no Resource, contribution, or execution authority.
    pub fn optional_dependency_version(
        &mut self,
        extension: ExtensionId,
        requirement: ExtensionVersionReq,
    ) -> Result<(), ExtensionBuildError> {
        self.declare_dependency(ExtensionDependency::optional(extension, requirement))
    }

    fn declare_dependency(
        &mut self,
        dependency: ExtensionDependency,
    ) -> Result<(), ExtensionBuildError> {
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_dependency(dependency)
            .map_err(|error| ExtensionBuildError::manifest(self.extension, error))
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

    /// Provide one App-scoped Resource together with exact typed migration routes.
    ///
    /// Construction remains inert: the codec is not registered and no live Resource is read until
    /// a replacement transaction admits the complete incoming Extension generation. Rejection
    /// returns both the original value and the move-only migration artifact.
    pub fn provide_migratable_app_resource<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        resource: Resource<T>,
        value: T,
        migration: ResourceMigration<T>,
    ) -> Result<(), Box<RejectedExtensionMigratableResource<T>>> {
        let Some(registrar) = self.registrar.as_mut() else {
            return Err(Box::new(RejectedExtensionMigratableResource::new(
                local_key,
                ExtensionBuildError::BuilderFinished {
                    extension: self.extension,
                },
                value,
                migration,
            )));
        };
        registrar
            .provide_migratable_resource(
                local_key,
                ExtensionScopeTarget::App,
                resource,
                value,
                migration.into_codec(),
            )
            .map_err(
                |rejected: Box<super::registrar::RejectedMigratableResourceContribution<T>>| {
                    let (local_key, reason, value, migration) = rejected.into_parts();
                    Box::new(RejectedExtensionMigratableResource::new(
                        local_key,
                        ExtensionBuildError::stage(self.extension, local_key, reason),
                        value,
                        ResourceMigration::from_codec(migration),
                    ))
                },
            )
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

    /// Declare one transient Extension-owned Resource for every Workspace generation.
    pub fn each_workspace_resource<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        resource: Resource<T>,
    ) -> Result<DeclaredSlot<ScopeResourceSlot<T>>, ExtensionBuildError> {
        self.scope_resource(local_key, ScopeFactorySelector::EachWorkspace, resource)
    }

    /// Declare one transient Extension-owned Resource for every Window generation.
    pub fn each_window_resource<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        resource: Resource<T>,
    ) -> Result<DeclaredSlot<ScopeResourceSlot<T>>, ExtensionBuildError> {
        self.scope_resource(local_key, ScopeFactorySelector::EachWindow, resource)
    }

    /// Declare one provider-defined replacement operation for an existing scoped Resource factory.
    pub fn resource_mutation<T: 'static>(
        &mut self,
        mutation: ResourceMutation<T>,
    ) -> Result<DeclaredSlot<ScopeResourceMutationSlot<T>>, ExtensionBuildError> {
        let local_key = mutation.local_key();
        let factory_local_key = mutation.factory_local_key();
        let resource = mutation.resource();
        resource
            .validate()
            .map_err(|error| ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: error.to_string().into(),
            })?;
        resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.extension))
            .map_err(|error| ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: error.to_string().into(),
            })?;
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        let Some(factory) = registrar
            .scope_factory_descriptor(factory_local_key)
            .cloned()
        else {
            return Err(ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: format!(
                    "scoped Resource mutation requires declared factory {factory_local_key}"
                )
                .into(),
            });
        };
        let expected = OwnedResourceDescriptor::from_resource(resource);
        if factory.resource_output() != Some(&expected) {
            return Err(ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: format!(
                    "scoped Resource mutation does not match factory {factory_local_key}"
                )
                .into(),
            });
        }
        let descriptor = ScopeResourceMutationDescriptor::replace_v1(factory_local_key, factory);
        registrar
            .declare_scope_resource_mutation(local_key, descriptor.clone())
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::ScopeResourceMutation { descriptor };
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration.clone());
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    /// Declare one managed Task for every Workspace generation.
    pub fn each_workspace_task(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Result<DeclaredSlot<ScopeTaskSlot>, ExtensionBuildError> {
        self.scope_task(local_key, ScopeFactorySelector::EachWorkspace)
    }

    /// Declare one managed Task for every Window generation.
    pub fn each_window_task(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Result<DeclaredSlot<ScopeTaskSlot>, ExtensionBuildError> {
        self.scope_task(local_key, ScopeFactorySelector::EachWindow)
    }

    /// Declare one managed Subscription for every Workspace generation.
    pub fn each_workspace_subscription(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Result<DeclaredSlot<ScopeSubscriptionSlot>, ExtensionBuildError> {
        self.scope_subscription(local_key, ScopeFactorySelector::EachWorkspace)
    }

    /// Declare one managed Subscription for every Window generation.
    pub fn each_window_subscription(
        &mut self,
        local_key: LocalContributionKey,
    ) -> Result<DeclaredSlot<ScopeSubscriptionSlot>, ExtensionBuildError> {
        self.scope_subscription(local_key, ScopeFactorySelector::EachWindow)
    }

    fn scope_task(
        &mut self,
        local_key: LocalContributionKey,
        selector: ScopeFactorySelector,
    ) -> Result<DeclaredSlot<ScopeTaskSlot>, ExtensionBuildError> {
        let descriptor = super::ScopeFactoryDescriptor::task(selector);
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_scope_factory(local_key, descriptor.clone())
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::ScopeTask { descriptor };
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration.clone());
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    fn scope_subscription(
        &mut self,
        local_key: LocalContributionKey,
        selector: ScopeFactorySelector,
    ) -> Result<DeclaredSlot<ScopeSubscriptionSlot>, ExtensionBuildError> {
        let descriptor = super::ScopeFactoryDescriptor::subscription(selector);
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_scope_factory(local_key, descriptor.clone())
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::ScopeSubscription { descriptor };
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration.clone());
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration,
            builder: Rc::downgrade(&self.activation),
            _kind: PhantomData,
        })
    }

    fn scope_resource<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        selector: ScopeFactorySelector,
        resource: Resource<T>,
    ) -> Result<DeclaredSlot<ScopeResourceSlot<T>>, ExtensionBuildError> {
        resource
            .validate()
            .map_err(|error| ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: error.to_string().into(),
            })?;
        resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.extension))
            .map_err(|error| ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: error.to_string().into(),
            })?;
        if resource.retention() != ResourceRetention::Transient {
            return Err(ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: "per-scope Resource factories currently require transient retention"
                    .into(),
            });
        }
        if !resource.scopes().allows(selector.scope_kind()) {
            return Err(ExtensionBuildError::InvalidContribution {
                extension: self.extension,
                local_key,
                message: format!(
                    "Resource {:?} does not allow {:?} scope providers",
                    resource.id(),
                    selector.scope_kind()
                )
                .into(),
            });
        }
        let descriptor = super::ScopeFactoryDescriptor::resource(selector, resource);
        let authoring = ScopeResourceAuthoringDescriptor::from_resource(resource);
        let registrar = self
            .registrar
            .as_mut()
            .ok_or(ExtensionBuildError::BuilderFinished {
                extension: self.extension,
            })?;
        registrar
            .declare_scope_factory(local_key, descriptor.clone())
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::ScopeResource {
            descriptor,
            authoring,
        };
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration.clone());
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
            declaration,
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
            .insert(local_key, declaration.clone());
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
            .declare_scope_factory(local_key, super::ScopeFactoryDescriptor::new(selector))
            .map_err(|error| ExtensionBuildError::stage(self.extension, local_key, error))?;
        let declaration = ManagedCapabilityDeclaration::ScopeFactory(selector);
        self.activation
            .borrow_mut()
            .pending
            .insert(local_key, declaration.clone());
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
        activation
            .steps
            .make_contiguous()
            .sort_by_key(|step| step.activation_phase());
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

#[derive(Debug, Clone, PartialEq, Eq)]
enum ManagedCapabilityDeclaration {
    Handler(HandlerCategory),
    Task,
    Subscription,
    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    ScopeFactory(ScopeFactorySelector),
    ScopeResource {
        descriptor: super::ScopeFactoryDescriptor,
        authoring: ScopeResourceAuthoringDescriptor,
    },
    ScopeResourceMutation {
        descriptor: ScopeResourceMutationDescriptor,
    },
    ScopeTask {
        descriptor: super::ScopeFactoryDescriptor,
    },
    ScopeSubscription {
        descriptor: super::ScopeFactoryDescriptor,
    },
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

#[derive(Debug, Clone)]
pub(crate) struct ScopeResourceFactoryPreflight {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) descriptor: super::ScopeFactoryDescriptor,
    pub(crate) type_id: std::any::TypeId,
}

impl ManagedActivationProgram {
    pub(crate) fn extension(&self) -> ExtensionId {
        self.extension
    }

    pub(crate) fn step_count(&self) -> usize {
        self.steps.len()
    }

    pub(crate) fn scope_resource_preflights(&self) -> Vec<ScopeResourceFactoryPreflight> {
        self.steps
            .iter()
            .filter_map(|step| step.scope_resource_preflight())
            .collect()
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

    fn scope_resource_preflight(&self) -> Option<ScopeResourceFactoryPreflight> {
        None
    }

    fn activation_phase(&self) -> ManagedActivationPhase {
        ManagedActivationPhase::Primary
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ManagedActivationPhase {
    Primary,
    ResourceMutation,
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

struct ManagedScopeResourceFactoryStep<T, F> {
    local_key: LocalContributionKey,
    descriptor: super::ScopeFactoryDescriptor,
    resource: Resource<T>,
    factory: Option<F>,
}

struct ManagedScopeResourceMutationStep<T, C> {
    local_key: LocalContributionKey,
    descriptor: ScopeResourceMutationDescriptor,
    callback: Option<C>,
    _type: PhantomData<fn() -> T>,
}

struct ManagedScopeTaskFactoryStep<F, T, Fut> {
    local_key: LocalContributionKey,
    descriptor: super::ScopeFactoryDescriptor,
    label: &'static str,
    factory: Option<F>,
    _task: PhantomData<fn() -> (T, Fut)>,
}

struct ManagedScopeSubscriptionFactoryStep<F, S, C> {
    local_key: LocalContributionKey,
    descriptor: super::ScopeFactoryDescriptor,
    label: &'static str,
    factory: Option<F>,
    _subscription: PhantomData<fn() -> (S, C)>,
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
        let prepared = cx.prepare_scope_factory_slot(
            slot,
            super::ScopeFactoryDescriptor::new(self.selector),
            None,
        )?;
        let factory = self
            .factory
            .take()
            .expect("a managed scope factory transfers once");
        cx.start_prepared_scope_factory_slot(prepared, ManagedScopeFactory::new(factory))
    }
}

impl<T, F> ManagedActivationStep for ManagedScopeResourceFactoryStep<T, F>
where
    T: 'static,
    F: FnMut() -> Result<T, ExtensionFailure> + 'static,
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
        let prepared = cx.prepare_scope_factory_slot(
            slot,
            self.descriptor.clone(),
            Some(std::any::TypeId::of::<T>()),
        )?;
        let resource = self.resource;
        let mut factory = self
            .factory
            .take()
            .expect("a managed scoped Resource factory transfers once");
        cx.start_prepared_scope_factory_slot(
            prepared,
            ManagedScopeFactory::new(move |cx| {
                let value = factory()?;
                cx.provide_resource(resource, value);
                Ok(())
            }),
        )
    }

    fn scope_resource_preflight(&self) -> Option<ScopeResourceFactoryPreflight> {
        Some(ScopeResourceFactoryPreflight {
            local_key: self.local_key,
            descriptor: self.descriptor.clone(),
            type_id: std::any::TypeId::of::<T>(),
        })
    }
}

impl<T, C> ManagedActivationStep for ManagedScopeResourceMutationStep<T, C>
where
    T: 'static,
    C: FnMut(&T) -> Result<T, ExtensionFailure> + 'static,
{
    fn activate(
        &mut self,
        extension: ExtensionId,
        revision: u64,
        origin: CodeOrigin,
        cx: &mut ExtensionActivationCx<'_>,
    ) -> Result<(), ExtensionActivationError> {
        let slot = ActivationSlot::<ScopeResourceMutationSlot<T>>::new(
            extension,
            self.local_key,
            revision,
            origin,
        );
        let prepared = cx.prepare_scope_resource_mutation_slot(
            slot,
            self.descriptor.clone(),
            std::any::TypeId::of::<T>(),
        )?;
        let callback = self
            .callback
            .take()
            .expect("a managed scoped Resource mutation transfers once");
        cx.start_prepared_scope_resource_mutation_slot(
            prepared,
            ManagedScopeResourceMutation::new::<T, _>(callback),
        )
    }

    fn activation_phase(&self) -> ManagedActivationPhase {
        ManagedActivationPhase::ResourceMutation
    }
}

impl<F, T, Fut> ManagedActivationStep for ManagedScopeTaskFactoryStep<F, T, Fut>
where
    F: FnMut() -> Result<T, ExtensionFailure> + 'static,
    T: FnOnce(TaskCancellation) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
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
        let prepared = cx.prepare_scope_factory_slot(slot, self.descriptor.clone(), None)?;
        let label = self.label;
        let mut factory = self
            .factory
            .take()
            .expect("a managed scoped Task factory transfers once");
        cx.start_prepared_scope_factory_slot(
            prepared,
            ManagedScopeFactory::new(move |cx| {
                let admission = cx.prepare_task(label)?;
                let task = factory()?;
                cx.provide_task(admission, ManagedTaskRecipe::new(task))
            }),
        )
    }
}

impl<F, S, C> ManagedActivationStep for ManagedScopeSubscriptionFactoryStep<F, S, C>
where
    F: FnMut() -> Result<(S, C), ExtensionFailure> + 'static,
    S: Source,
    C: FnMut(S::Event) -> Result<(), ExtensionFailure> + 'static,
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
        let prepared = cx.prepare_scope_factory_slot(slot, self.descriptor.clone(), None)?;
        let label = self.label;
        let mut factory = self
            .factory
            .take()
            .expect("a managed scoped Subscription factory transfers once");
        cx.start_prepared_scope_factory_slot(
            prepared,
            ManagedScopeFactory::new(move |cx| {
                let (source, mut callback) = factory()?;
                let recipe = ManagedSubscriptionRecipe::new(
                    source,
                    move |event, _: &mut ExtensionSessionCx<'_>| callback(event),
                );
                let admission = cx.prepare_subscription(label, recipe.source())?;
                cx.provide_subscription(admission, recipe)
            }),
        )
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

    pub(crate) fn scope_resource_preflights(&self) -> Vec<ScopeResourceFactoryPreflight> {
        match self {
            Self::Unadmitted(program) => program.scope_resource_preflights(),
            Self::Admitted(carrier) => carrier.value_ref().scope_resource_preflights(),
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
    use crate::extension::{ExtensionError, ExtensionRestartReason};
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

    struct ScopedDropValue {
        value: u64,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for ScopedDropValue {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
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

    fn managed_subscription_counts(app: &Application) -> (usize, usize) {
        let state = app
            .try_lifecycle_runtime_shutdown_state(
                &super::super::LifecycleExtensionShutdownReceipt::empty(),
            )
            .expect("managed Subscription tests observe an uncontended runtime state");
        (state.subscriptions, state.extension_child_sessions)
    }

    struct ScopedStagingSource {
        source: ByteChannelSource,
        staged: Rc<Cell<usize>>,
        expected_staged: usize,
        activations: Rc<Cell<usize>>,
    }

    impl SourceCodec for ScopedStagingSource {
        type Event = Arc<[u8]>;
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0301);
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(payload)
        }
    }

    // SAFETY: this test adapter delegates source installation and unregister acknowledgement to
    // the runtime-owned byte channel source after checking the current-cohort staging boundary.
    unsafe impl Source for ScopedStagingSource {
        fn driver_kind(&self) -> SourceDriverKind {
            self.source.driver_kind()
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            self.source.canonical_config()
        }

        fn activate(
            self,
            activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            assert_eq!(
                self.staged.get(),
                self.expected_staged,
                "every current scoped Subscription must stage before source activation"
            );
            self.activations.set(self.activations.get() + 1);
            self.source.activate(activation)
        }
    }

    struct FailingScopedSource;

    impl SourceCodec for FailingScopedSource {
        type Event = ();
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0302);
        const SCHEMA: u32 = 1;

        fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(())
        }
    }

    // SAFETY: the test source has a fixed codec/config identity and deliberately rejects before
    // publishing a receiver or unregister driver.
    unsafe impl Source for FailingScopedSource {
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
            Err(SourceActivationError::new(
                "scoped Subscription source activation failed",
            ))
        }
    }

    struct DescriptorPanickingScopedSource {
        drops: Rc<Cell<usize>>,
    }

    impl Drop for DescriptorPanickingScopedSource {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic!("scoped Subscription source drop panic");
        }
    }

    impl SourceCodec for DescriptorPanickingScopedSource {
        type Event = ();
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0303);
        const SCHEMA: u32 = 1;

        fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(())
        }
    }

    // SAFETY: this test adapter never reaches activation. Its descriptor construction panics so
    // the scoped recipe must retain and isolate both author-owned values during unwinding.
    unsafe impl Source for DescriptorPanickingScopedSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            panic!("scoped Subscription descriptor panic");
        }

        fn activate(
            self,
            _activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            unreachable!("descriptor panic prevents scoped source activation")
        }
    }

    struct PanickingScopedCallbackDrop(Rc<Cell<usize>>);

    impl Drop for PanickingScopedCallbackDrop {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("scoped Subscription callback drop panic");
        }
    }

    struct FailingScopedSourceWithTailDrop {
        panic_on_drop: bool,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for FailingScopedSourceWithTailDrop {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            if self.panic_on_drop {
                panic!("unactivated scoped Subscription source drop panic");
            }
        }
    }

    impl SourceCodec for FailingScopedSourceWithTailDrop {
        type Event = ();
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0304);
        const SCHEMA: u32 = 1;

        fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(())
        }
    }

    // SAFETY: the test source has a stable descriptor and rejects before publishing any driver.
    unsafe impl Source for FailingScopedSourceWithTailDrop {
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
            Err(SourceActivationError::new(
                "the first scoped Subscription source rejected activation",
            ))
        }
    }

    struct LateDroppingScopedSource {
        source: ByteChannelSource,
    }

    impl SourceCodec for LateDroppingScopedSource {
        type Event = Arc<[u8]>;
        const KIND: SourceKindId =
            SourceKindId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0305);
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            Ok(payload)
        }
    }

    // SAFETY: the test adapter delegates to the runtime-owned byte channel source after crossing
    // the activation deadline. The configured executor then drops the admitted unregister driver.
    unsafe impl Source for LateDroppingScopedSource {
        fn driver_kind(&self) -> SourceDriverKind {
            self.source.driver_kind()
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            self.source.canonical_config()
        }

        fn activate(
            self,
            activation: SourceActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.source.activate(activation)
        }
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

        let mut migrate_builder = Extension::builder(
            extension,
            "managed-migrate-replacement-policy",
            ExtensionVersion::new(1, 2, 0),
        )
        .unwrap();
        migrate_builder
            .replacement_policy(ExtensionBuilderReplacementPolicy::Migrate)
            .unwrap();
        assert_eq!(
            migrate_builder
                .finish()
                .unwrap()
                .manifest
                .replacement_policy_value(),
            crate::extension::ExtensionReplacementPolicy::Migrate
        );
    }

    #[test]
    fn managed_builder_freezes_typed_app_resource_migration_routes() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006a);
        let local_key = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006b);
        let resource = Resource::<u64>::snapshot_bytes(
            ResourceId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006c),
            "managed migratable state",
            2,
            ResourceScopes::APP,
        )
        .provided_by_extension(extension);
        let source = ResourceSchema::new("managed migratable state", 1);
        let migration = ResourceMigration::new(
            [source],
            |value: &u64| Ok(value.to_le_bytes().to_vec()),
            |_, payload| {
                let bytes: [u8; 8] = payload.try_into().map_err(|_| {
                    crate::resource::ResourceCodecError::new("expected eight Resource bytes")
                })?;
                Ok(u64::from_le_bytes(bytes))
            },
        );
        let mut builder = Extension::builder(
            extension,
            "managed-migratable-resource",
            ExtensionVersion::new(2, 0, 0),
        )
        .unwrap();
        builder
            .replacement_policy(ExtensionBuilderReplacementPolicy::Migrate)
            .unwrap();
        builder
            .provide_migratable_app_resource(local_key, resource, 9, migration)
            .unwrap();

        let extension = builder.finish().unwrap();
        assert_eq!(
            extension.manifest.replacement_policy_value(),
            crate::extension::ExtensionReplacementPolicy::Migrate
        );
        let migration = extension
            .contributions
            .iter()
            .find_map(|contribution| match contribution {
                super::super::registrar::StagedContribution::Resource(resource) => {
                    resource.migration_descriptor()
                }
                _ => None,
            })
            .expect("the focused migratable Resource retains one code-free route descriptor");
        assert_eq!(migration.resource(), resource.id());
        assert_eq!(migration.target_schema().version(), 2);
        assert_eq!(migration.accepted_sources().len(), 1);
        assert_eq!(migration.accepted_sources()[0].name(), source.name());
        assert_eq!(migration.accepted_sources()[0].version(), source.version());
    }

    #[test]
    fn rejected_focused_migration_returns_value_and_codec_for_exact_retry() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006d);
        let local_key = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006e);
        let resource_id = ResourceId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006f);
        let invalid =
            Resource::<u64>::transient(resource_id, "managed migration retry", ResourceScopes::APP)
                .provided_by_extension(extension);
        let valid = Resource::<u64>::snapshot_bytes(
            resource_id,
            "managed migration retry",
            2,
            ResourceScopes::APP,
        )
        .provided_by_extension(extension);
        let migration = ResourceMigration::new(
            [ResourceSchema::new("managed migration retry", 1)],
            |value: &u64| Ok(value.to_le_bytes().to_vec()),
            |_, payload| {
                let bytes: [u8; 8] = payload.try_into().map_err(|_| {
                    crate::resource::ResourceCodecError::new("expected eight Resource bytes")
                })?;
                Ok(u64::from_le_bytes(bytes))
            },
        );
        let mut builder = Extension::builder(
            extension,
            "managed-migration-retry",
            ExtensionVersion::new(2, 0, 0),
        )
        .unwrap();

        let rejected = builder
            .provide_migratable_app_resource(local_key, invalid, 41, migration)
            .unwrap_err();
        assert_eq!(rejected.local_key(), local_key);
        assert!(matches!(
            rejected.reason(),
            ExtensionBuildError::InvalidContribution {
                extension: actual_extension,
                local_key: actual_key,
                ..
            } if *actual_extension == extension && *actual_key == local_key
        ));
        let (_reason, value, migration) = rejected.into_parts();
        builder
            .provide_migratable_app_resource(local_key, valid, value, migration)
            .unwrap();
        let _ = builder.finish().unwrap();

        let late_migration = ResourceMigration::new(
            [ResourceSchema::new("managed migration retry", 1)],
            |value: &u64| Ok(value.to_le_bytes().to_vec()),
            |_, payload| {
                let bytes: [u8; 8] = payload.try_into().map_err(|_| {
                    crate::resource::ResourceCodecError::new("expected eight Resource bytes")
                })?;
                Ok(u64::from_le_bytes(bytes))
            },
        );
        let rejected = builder
            .provide_migratable_app_resource(local_key, valid, 42, late_migration)
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            ExtensionBuildError::BuilderFinished {
                extension: actual,
            } if *actual == extension
        ));
        let (_reason, value, _migration) = rejected.into_parts();
        assert_eq!(value, 42);
    }

    #[test]
    fn focused_builder_migrate_reconstructs_the_old_app_resource_value() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0070);
        let local_key = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0071);
        let resource_id = ResourceId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0072);
        let source = Resource::<u64>::snapshot_bytes(
            resource_id,
            "focused migrated state",
            1,
            ResourceScopes::APP,
        )
        .provided_by_extension(extension);
        let target = Resource::<u64>::snapshot_bytes(
            resource_id,
            "focused migrated state",
            2,
            ResourceScopes::APP,
        )
        .provided_by_extension(extension);
        let codec = |accepted: ResourceSchema, add: u64| {
            ResourceMigration::new(
                [accepted],
                |value: &u64| Ok(value.to_le_bytes().to_vec()),
                move |_, payload| {
                    let bytes: [u8; 8] = payload.try_into().map_err(|_| {
                        crate::resource::ResourceCodecError::new("expected eight Resource bytes")
                    })?;
                    Ok(u64::from_le_bytes(bytes) + add)
                },
            )
        };

        let mut installed = Extension::builder(
            extension,
            "focused-migration-installed",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        installed
            .provide_migratable_app_resource(local_key, source, 17, codec(source.schema(), 0))
            .unwrap();

        let mut incoming = Extension::builder(
            extension,
            "focused-migration-incoming",
            ExtensionVersion::new(2, 0, 0),
        )
        .unwrap();
        incoming
            .replacement_policy(ExtensionBuilderReplacementPolicy::Migrate)
            .unwrap();
        incoming
            .provide_migratable_app_resource(local_key, target, 999, codec(source.schema(), 100))
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(installed.finish().unwrap()).unwrap();
        let mut transaction = app
            .begin_replace_extension(incoming.finish().unwrap())
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(
            app.read_resource(app.app_scope(), target, |value| *value)
                .unwrap(),
            117,
            "Migrate must decode old bytes instead of publishing the staged default"
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn focused_builder_missing_migration_route_is_a_clean_preclose_rejection() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0073);
        let local_key = LocalContributionKey::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0074);
        let resource_id = ResourceId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0075);
        let source = Resource::<u64>::snapshot_bytes(
            resource_id,
            "focused missing migration route",
            1,
            ResourceScopes::APP,
        )
        .provided_by_extension(extension);
        let target = Resource::<u64>::snapshot_bytes(
            resource_id,
            "focused missing migration route",
            2,
            ResourceScopes::APP,
        )
        .provided_by_extension(extension);
        let codec = |accepted: ResourceSchema| {
            ResourceMigration::new(
                [accepted],
                |value: &u64| Ok(value.to_le_bytes().to_vec()),
                |_, payload| {
                    let bytes: [u8; 8] = payload.try_into().map_err(|_| {
                        crate::resource::ResourceCodecError::new("expected eight Resource bytes")
                    })?;
                    Ok(u64::from_le_bytes(bytes))
                },
            )
        };

        let mut installed = Extension::builder(
            extension,
            "focused-missing-route-installed",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        installed
            .provide_migratable_app_resource(local_key, source, 23, codec(source.schema()))
            .unwrap();

        let mut incoming = Extension::builder(
            extension,
            "focused-missing-route-incoming",
            ExtensionVersion::new(2, 0, 0),
        )
        .unwrap();
        incoming
            .replacement_policy(ExtensionBuilderReplacementPolicy::Migrate)
            .unwrap();
        incoming
            .provide_migratable_app_resource(
                local_key,
                target,
                999,
                codec(ResourceSchema::new("unrelated focused schema", 1)),
            )
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(installed.finish().unwrap()).unwrap();
        let owner = app.runtime().extensions.borrow().owner(extension).unwrap();
        let revision = app.extension_graph_revision();
        let fingerprint = app.extension_graph_fingerprint();
        let rejected = app
            .begin_replace_extension(incoming.finish().unwrap())
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::Migration(error)
                if matches!(
                    error.as_ref(),
                    crate::resource::ResourceMigrationError::RouteMissing {
                        resource,
                        source_version: 1,
                        target_version: 2,
                        ..
                    } if *resource == resource_id
                )
        ));
        assert_eq!(rejected.extensions().len(), 1);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.extension_graph_fingerprint(), fingerprint);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        assert_eq!(
            app.read_resource(app.app_scope(), source, |value| *value)
                .unwrap(),
            23
        );
        assert!(app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn managed_builder_freezes_focused_dependencies_in_canonical_order() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0060);
        let required = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0061);
        let optional = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0062);
        let mut builder = Extension::builder(
            extension,
            "managed-focused-dependencies",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .optional_dependency_version(
                optional,
                ExtensionVersionReq::AtLeast(ExtensionVersion::new(3, 0, 0)),
            )
            .unwrap();
        builder
            .required_dependency_version(
                required,
                ExtensionVersionReq::Compatible(ExtensionVersion::new(2, 1, 0)),
            )
            .unwrap();

        let extension = builder.finish().unwrap();
        assert_eq!(
            extension.manifest.dependencies(),
            &[
                ExtensionDependency::required(
                    required,
                    ExtensionVersionReq::Compatible(ExtensionVersion::new(2, 1, 0)),
                ),
                ExtensionDependency::optional(
                    optional,
                    ExtensionVersionReq::AtLeast(ExtensionVersion::new(3, 0, 0)),
                ),
            ]
        );
    }

    #[test]
    fn managed_builder_rejects_invalid_dependencies_without_poisoning_the_definition() {
        let extension = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0063);
        let dependency = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0064);
        let mut builder = Extension::builder(
            extension,
            "managed-invalid-dependencies",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let task = builder
            .task(LocalContributionKey::from_u128(
                0x0a71_10a0_0000_0000_0000_0000_0000_0065,
            ))
            .unwrap();

        assert!(matches!(
            builder.required_dependency(ExtensionId::from_u128(0)),
            Err(ExtensionBuildError::InvalidDependency {
                extension: actual,
                dependency: invalid,
            }) if actual == extension && invalid == ExtensionId::from_u128(0)
        ));
        assert!(matches!(
            builder.optional_dependency(extension),
            Err(ExtensionBuildError::InvalidDependency {
                extension: actual,
                dependency: invalid,
            }) if actual == extension && invalid == extension
        ));
        builder.required_dependency(dependency).unwrap();
        assert!(matches!(
            builder.optional_dependency(dependency),
            Err(ExtensionBuildError::DuplicateDependency {
                extension: actual,
                dependency: duplicate,
            }) if actual == extension && duplicate == dependency
        ));
        task.bind(task::run("dependency rejection survivor", |_cancel| {
            std::future::ready(())
        }))
        .unwrap();

        let artifact = builder.finish().unwrap();
        assert_eq!(
            artifact.manifest.dependencies(),
            &[ExtensionDependency::required(
                dependency,
                ExtensionVersionReq::Any,
            )]
        );
        assert!(matches!(
            builder.required_dependency(dependency),
            Err(ExtensionBuildError::BuilderFinished { extension: actual })
                if actual == extension
        ));
    }

    #[test]
    fn managed_builder_dependencies_enter_atomic_graph_validation() {
        let provider = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0066);
        let dependent = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0067);
        let dependent_artifact = || {
            let mut builder = Extension::builder(
                dependent,
                "managed-dependent",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .required_dependency_version(
                    provider,
                    ExtensionVersionReq::AtLeast(ExtensionVersion::new(2, 0, 0)),
                )
                .unwrap();
            builder.finish().unwrap()
        };
        let provider_artifact = |version| {
            let mut builder = Extension::builder(provider, "managed-provider", version).unwrap();
            builder.finish().unwrap()
        };
        let mut app = Application::new();
        let fingerprint = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();

        let rejected = app.install_extension(dependent_artifact()).unwrap_err();
        assert_eq!(
            rejected.reason(),
            &crate::extension::ExtensionError::MissingDependency {
                extension: dependent,
                dependency: provider,
            }
        );
        assert_eq!(rejected.into_extensions()[0].id(), dependent);
        assert_eq!(app.extension_graph_fingerprint(), fingerprint);
        assert_eq!(app.extension_graph_revision(), revision);

        let rejected = app
            .install_extensions(vec![
                dependent_artifact(),
                provider_artifact(ExtensionVersion::new(1, 9, 0)),
            ])
            .unwrap_err();
        assert_eq!(
            rejected.reason(),
            &crate::extension::ExtensionError::DependencyVersionMismatch {
                extension: dependent,
                dependency: provider,
            }
        );
        assert_eq!(rejected.into_extensions().len(), 2);
        assert_eq!(app.extension_graph_fingerprint(), fingerprint);
        assert_eq!(app.extension_graph_revision(), revision);

        let _ = app
            .install_extensions(vec![
                dependent_artifact(),
                provider_artifact(ExtensionVersion::new(2, 0, 0)),
            ])
            .unwrap();
        assert_eq!(app.extension_graph_revision(), revision + 1);
        assert_ne!(app.extension_graph_fingerprint(), fingerprint);
    }

    #[test]
    fn managed_builder_optional_dependency_allows_absence_but_validates_a_present_provider() {
        let provider = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0068);
        let consumer = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_0069);
        let consumer_artifact = || {
            let mut builder = Extension::builder(
                consumer,
                "managed-optional-consumer",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .optional_dependency_version(
                    provider,
                    ExtensionVersionReq::AtLeast(ExtensionVersion::new(2, 0, 0)),
                )
                .unwrap();
            builder.finish().unwrap()
        };
        let provider_artifact = |version| {
            let mut builder =
                Extension::builder(provider, "managed-optional-provider", version).unwrap();
            builder.finish().unwrap()
        };

        let mut absent = Application::new();
        let _ = absent.install_extension(consumer_artifact()).unwrap();

        let mut incompatible = Application::new();
        let fingerprint = incompatible.extension_graph_fingerprint();
        let revision = incompatible.extension_graph_revision();
        let rejected = incompatible
            .install_extensions(vec![
                consumer_artifact(),
                provider_artifact(ExtensionVersion::new(1, 9, 0)),
            ])
            .unwrap_err();
        assert_eq!(
            rejected.reason(),
            &crate::extension::ExtensionError::DependencyVersionMismatch {
                extension: consumer,
                dependency: provider,
            }
        );
        assert_eq!(rejected.into_extensions().len(), 2);
        assert_eq!(incompatible.extension_graph_fingerprint(), fingerprint);
        assert_eq!(incompatible.extension_graph_revision(), revision);

        let mut compatible = Application::new();
        let _ = compatible
            .install_extensions(vec![
                consumer_artifact(),
                provider_artifact(ExtensionVersion::new(2, 0, 0)),
            ])
            .unwrap();
    }

    #[test]
    fn managed_builder_dependency_descriptor_is_canonical_graph_identity() {
        let provider_a = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006a);
        let provider_b = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006b);
        let consumer = ExtensionId::from_u128(0x0a71_10a0_0000_0000_0000_0000_0000_006c);
        let fingerprint = |dependencies: &[(ExtensionId, bool, ExtensionVersionReq)]| {
            let mut consumer_builder = Extension::builder(
                consumer,
                "managed-dependency-fingerprint-consumer",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            for (provider, optional, requirement) in dependencies.iter().copied() {
                if optional {
                    consumer_builder
                        .optional_dependency_version(provider, requirement)
                        .unwrap();
                } else {
                    consumer_builder
                        .required_dependency_version(provider, requirement)
                        .unwrap();
                }
            }
            let consumer_artifact = consumer_builder.finish().unwrap();
            let provider_artifact = |extension, name| {
                let mut builder =
                    Extension::builder(extension, name, ExtensionVersion::new(2, 0, 0)).unwrap();
                builder.finish().unwrap()
            };
            let mut app = Application::new();
            let _ = app
                .install_extensions(vec![
                    consumer_artifact,
                    provider_artifact(provider_a, "managed-dependency-provider-a"),
                    provider_artifact(provider_b, "managed-dependency-provider-b"),
                ])
                .unwrap();
            app.extension_graph_fingerprint()
        };
        let first_order = fingerprint(&[
            (
                provider_b,
                false,
                ExtensionVersionReq::Exact(ExtensionVersion::new(2, 0, 0)),
            ),
            (provider_a, true, ExtensionVersionReq::Any),
        ]);
        let second_order = fingerprint(&[
            (provider_a, true, ExtensionVersionReq::Any),
            (
                provider_b,
                false,
                ExtensionVersionReq::Exact(ExtensionVersion::new(2, 0, 0)),
            ),
        ]);

        assert_eq!(first_order, second_order);
        assert_ne!(
            fingerprint(&[(provider_a, false, ExtensionVersionReq::Any)]),
            fingerprint(&[(provider_a, true, ExtensionVersionReq::Any)])
        );
        assert_ne!(
            fingerprint(&[(provider_a, true, ExtensionVersionReq::Any)]),
            fingerprint(&[(
                provider_a,
                true,
                ExtensionVersionReq::AtLeast(ExtensionVersion::new(2, 0, 0)),
            )])
        );
        assert_ne!(
            fingerprint(&[(provider_a, true, ExtensionVersionReq::Any)]),
            fingerprint(&[(provider_b, true, ExtensionVersionReq::Any)])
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
    fn scoped_resource_descriptor_changes_the_graph_fingerprint_but_factory_capture_does_not() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0103);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0104);
        let fingerprint = |resource_id: ResourceId, window: bool, captured: u64| {
            let scopes = if window {
                ResourceScopes::WINDOW
            } else {
                ResourceScopes::WORKSPACE
            };
            let resource = Resource::<u64>::transient(resource_id, "scoped fingerprint", scopes)
                .provided_by_extension(extension);
            let mut builder = Extension::builder(
                extension,
                "managed-scoped-resource-fingerprint",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            let slot = if window {
                builder.each_window_resource(local_key, resource).unwrap()
            } else {
                builder
                    .each_workspace_resource(local_key, resource)
                    .unwrap()
            };
            slot.bind(scoped_resource::provide(move || Ok(captured)))
                .unwrap();
            let mut app = Application::new();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
            app.extension_graph_fingerprint()
        };
        let first = ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0105);
        let second = ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0106);

        assert_eq!(fingerprint(first, false, 1), fingerprint(first, false, 2));
        assert_ne!(fingerprint(first, false, 1), fingerprint(second, false, 1));
        assert_ne!(fingerprint(first, false, 1), fingerprint(first, true, 1));
    }

    #[test]
    fn scoped_task_selector_changes_the_graph_fingerprint_but_recipe_code_does_not() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0107);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0108);
        let fingerprint = |window: bool, label: &'static str, captured: u64| {
            let mut builder = Extension::builder(
                extension,
                "managed-scoped-task-fingerprint",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            let slot = if window {
                builder.each_window_task(local_key).unwrap()
            } else {
                builder.each_workspace_task(local_key).unwrap()
            };
            slot.bind(scoped_task::run(label, move || {
                let _ = captured;
                Ok(|_cancel| std::future::ready(()))
            }))
            .unwrap();
            let mut app = Application::new();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
            app.extension_graph_fingerprint()
        };

        assert_eq!(
            fingerprint(false, "first scoped Task recipe", 1),
            fingerprint(false, "second scoped Task recipe", 2)
        );
        assert_ne!(
            fingerprint(false, "first scoped Task recipe", 1),
            fingerprint(true, "first scoped Task recipe", 1)
        );
    }

    #[test]
    fn scoped_subscription_selector_changes_the_graph_fingerprint_but_recipe_code_does_not() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0303);
        let local_key = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0304);
        let fingerprint = |window: bool, label: &'static str, captured: u64| {
            let mut builder = Extension::builder(
                extension,
                "managed-scoped-subscription-fingerprint",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            let slot = if window {
                builder.each_window_subscription(local_key).unwrap()
            } else {
                builder.each_workspace_subscription(local_key).unwrap()
            };
            slot.bind(scoped_subscription::listen(label, move || {
                let _ = captured;
                let (_sender, source) = byte_channel();
                Ok((source, |_event| Ok(())))
            }))
            .unwrap();
            let mut app = Application::new();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
            app.extension_graph_fingerprint()
        };

        assert_eq!(
            fingerprint(false, "first scoped Subscription recipe", 1),
            fingerprint(false, "second scoped Subscription recipe", 2)
        );
        assert_ne!(
            fingerprint(false, "first scoped Subscription recipe", 1),
            fingerprint(true, "first scoped Subscription recipe", 1)
        );
    }

    #[test]
    fn scoped_resource_builder_rejects_invalid_provider_retention_and_scope() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_010c);
        let other = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_010d);
        let wrong_provider =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_010e);
        let snapshot = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_010f);
        let wrong_scope =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0110);
        let mut builder = Extension::builder(
            extension,
            "invalid-managed-scoped-resources",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();

        let error = builder
            .each_workspace_resource(
                wrong_provider,
                Resource::<u64>::transient(
                    ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0111),
                    "wrong scoped Resource provider",
                    ResourceScopes::WORKSPACE,
                )
                .provided_by_extension(other),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ExtensionBuildError::InvalidContribution {
                extension: failed_extension,
                local_key,
                ..
            } if failed_extension == extension && local_key == wrong_provider
        ));

        let error = builder
            .each_workspace_resource(
                snapshot,
                Resource::<u64>::snapshot_bytes(
                    ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0112),
                    "snapshot scoped Resource",
                    1,
                    ResourceScopes::WORKSPACE,
                )
                .provided_by_extension(extension),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ExtensionBuildError::InvalidContribution {
                extension: failed_extension,
                local_key,
                ref message,
            } if failed_extension == extension
                && local_key == snapshot
                && message.contains("transient retention")
        ));

        let error = builder
            .each_window_resource(
                wrong_scope,
                Resource::<u64>::transient(
                    ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0113),
                    "wrong scoped Resource kind",
                    ResourceScopes::APP,
                )
                .provided_by_extension(extension),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ExtensionBuildError::InvalidContribution {
                extension: failed_extension,
                local_key,
                ref message,
            } if failed_extension == extension
                && local_key == wrong_scope
                && message.contains("does not allow")
        ));
    }

    #[test]
    fn scoped_resource_conflicts_reject_before_any_matching_scope_exists() {
        let first = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0114);
        let second = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0115);
        let resource_id = ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0116);
        let build = |extension: ExtensionId, local_key: u128, value: u64| {
            let resource = Resource::<u64>::transient(
                resource_id,
                "exclusive future Workspace Resource",
                ResourceScopes::WORKSPACE,
            )
            .provided_by_extension(extension);
            let mut builder = Extension::builder(
                extension,
                "conflicting-managed-scoped-resource",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .each_workspace_resource(LocalContributionKey::from_u128(local_key), resource)
                .unwrap()
                .bind(scoped_resource::provide(move || Ok(value)))
                .unwrap();
            builder.finish().unwrap()
        };

        let mut batch_app = Application::new();
        let rejected = batch_app
            .install_extensions(vec![build(first, 0x1140, 1), build(second, 0x1150, 2)])
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            ExtensionError::ScopeFactoryResourceConflict { kind, resource }
                if *kind == crate::resource::ScopeKind::Workspace && *resource == resource_id
        ));
        assert_eq!(rejected.extensions().len(), 2);
        assert_eq!(batch_app.extension_graph_revision(), 0);
        assert_eq!(batch_app.extension_restart_reason(), None);

        let mut live_app = Application::new();
        let _ = live_app.install_extension(build(first, 0x1160, 1)).unwrap();
        let revision = live_app.extension_graph_revision();
        let rejected = live_app
            .install_extension(build(second, 0x1170, 2))
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            ExtensionError::ScopeFactoryResourceConflict { kind, resource }
                if *kind == crate::resource::ScopeKind::Workspace && *resource == resource_id
        ));
        assert_eq!(rejected.extensions().len(), 1);
        assert_eq!(live_app.extension_graph_revision(), revision);
        assert!(live_app.user_dispatch_open());
        assert_eq!(live_app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_and_ordinary_resource_declarations_conflict_before_any_scope_exists() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0183);
        let resource_id = ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0184);
        let ordinary_key =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0185);
        let factory_key =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0186);
        let mut builder = Extension::builder(
            extension,
            "conflicting-ordinary-and-scoped-resource",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .provide_app_resource(
                ordinary_key,
                Resource::<u64>::transient(resource_id, "ordinary App state", ResourceScopes::APP)
                    .provided_by_extension(extension),
                1,
            )
            .unwrap();
        builder
            .each_workspace_resource(
                factory_key,
                Resource::<u64>::transient(
                    resource_id,
                    "scoped Workspace state",
                    ResourceScopes::WORKSPACE,
                )
                .provided_by_extension(extension),
            )
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(2)))
            .unwrap();

        let mut batch_app = Application::new();
        let rejected = batch_app
            .install_extension(builder.finish().unwrap())
            .unwrap_err();
        assert_eq!(
            rejected.reason(),
            &ExtensionError::Resource(ResourceError::DeclarationConflict {
                resource: resource_id,
            })
        );
        assert_eq!(batch_app.extension_graph_revision(), 0);
        assert!(batch_app.user_dispatch_open());
        assert_eq!(batch_app.extension_restart_reason(), None);

        let scoped_extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0187);
        let mut scoped_builder = Extension::builder(
            scoped_extension,
            "live-zero-scope-resource-factory",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        scoped_builder
            .each_workspace_resource(
                LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0188),
                Resource::<u64>::transient(
                    resource_id,
                    "live scoped Workspace state",
                    ResourceScopes::WORKSPACE,
                )
                .provided_by_extension(scoped_extension),
            )
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(3)))
            .unwrap();
        let mut live_app = Application::new();
        let _ = live_app
            .install_extension(scoped_builder.finish().unwrap())
            .unwrap();
        let revision = live_app.extension_graph_revision();

        let ordinary_extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0189);
        let mut ordinary_builder = Extension::builder(
            ordinary_extension,
            "late-conflicting-ordinary-resource",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        ordinary_builder
            .provide_app_resource(
                LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_018a),
                Resource::<u64>::transient(
                    resource_id,
                    "late ordinary App state",
                    ResourceScopes::APP,
                )
                .provided_by_extension(ordinary_extension),
                4,
            )
            .unwrap();
        let rejected = live_app
            .install_extension(ordinary_builder.finish().unwrap())
            .unwrap_err();
        assert_eq!(
            rejected.reason(),
            &ExtensionError::Resource(ResourceError::DeclarationConflict {
                resource: resource_id,
            })
        );
        assert_eq!(live_app.extension_graph_revision(), revision);
        assert!(live_app.user_dispatch_open());
        assert_eq!(live_app.extension_restart_reason(), None);
    }

    #[test]
    fn matching_scoped_resource_can_shadow_an_app_resource_for_future_scopes() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_018b);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_018c),
            "shared App and Workspace state",
            ResourceScopes::new(true, true, false),
        )
        .provided_by_extension(extension);
        let mut builder = Extension::builder(
            extension,
            "matching-ordinary-and-scoped-resource",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .provide_app_resource(
                LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_018d),
                resource,
                7,
            )
            .unwrap();
        builder
            .each_workspace_resource(
                LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_018e),
                resource,
            )
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(11)))
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        assert_eq!(
            app.read_resource(app.app_scope(), resource, |value| *value),
            Ok(7)
        );

        let workspace = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_018f),
                "future matching Workspace",
            )
            .unwrap();
        assert_eq!(
            app.read_resource(workspace, resource, |value| *value),
            Ok(11)
        );
        assert!(app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_resources_install_for_the_complete_current_scope_cohort() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0107);
        let workspace_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0108);
        let window_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0109);
        let workspace_resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_010a),
            "current Workspace state",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let window_resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_010b),
            "current Window state",
            ResourceScopes::WINDOW,
        )
        .provided_by_extension(extension);
        let mut app = Application::new();
        let workspace_low = app
            .create_workspace_scope(crate::resource::ScopeKey::from_u128(0x1070), "low")
            .unwrap();
        let workspace_high = app
            .create_workspace_scope(crate::resource::ScopeKey::from_u128(0x1080), "high")
            .unwrap();
        let window_low = app
            .create_window_scope(
                crate::resource::ScopeKey::from_u128(0x1090),
                "low window",
                Some(workspace_low),
            )
            .unwrap();
        let window_high = app
            .create_window_scope(
                crate::resource::ScopeKey::from_u128(0x10a0),
                "high window",
                Some(workspace_high),
            )
            .unwrap();
        let workspace_sequence = Rc::new(Cell::new(0));
        let window_sequence = Rc::new(Cell::new(10));
        let workspace_values = Rc::clone(&workspace_sequence);
        let window_values = Rc::clone(&window_sequence);
        let mut builder = Extension::builder(
            extension,
            "managed-current-scoped-resources",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_resource(workspace_factory, workspace_resource)
            .unwrap()
            .bind(scoped_resource::provide(move || {
                let next = workspace_values.get() + 1;
                workspace_values.set(next);
                Ok(next)
            }))
            .unwrap();
        builder
            .each_window_resource(window_factory, window_resource)
            .unwrap()
            .bind(scoped_resource::provide(move || {
                let next = window_values.get() + 1;
                window_values.set(next);
                Ok(next)
            }))
            .unwrap();

        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        assert_eq!(
            app.read_resource(workspace_low, workspace_resource, |value| *value),
            Ok(1)
        );
        assert_eq!(
            app.read_resource(workspace_high, workspace_resource, |value| *value),
            Ok(2)
        );
        assert_eq!(
            app.read_resource(window_low, window_resource, |value| *value),
            Ok(11)
        );
        assert_eq!(
            app.read_resource(window_high, window_resource, |value| *value),
            Ok(12)
        );
        assert_eq!(app.take_resource_changes().len(), 4);
        for scope in [workspace_low, workspace_high, window_low, window_high] {
            let child = app
                .runtime()
                .extensions
                .borrow()
                .child_session_owners_for_scope(scope)
                .unwrap()[0];
            let origin = app.owner_origin(child).unwrap();
            assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 1);
        }
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_resource_mutation_preserves_exact_execution_origin() {
        let provider = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0177);
        let foreign = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0178);
        let app_resource_key =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0179);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017a);
        let operation = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017d);
        let app_resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017b),
            "provider root state",
            ResourceScopes::APP,
        )
        .provided_by_extension(provider);
        let scoped_resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017c),
            "provider child state",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(provider);
        let mutation = ResourceMutation::new(operation, factory, scoped_resource);
        let mut app = Application::new();
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1770),
                "first provider Workspace",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1780),
                "second provider Workspace",
            )
            .unwrap();
        let mut provider_builder = Extension::builder(
            provider,
            "scoped-resource-mutation-provider",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        provider_builder
            .provide_app_resource(app_resource_key, app_resource, 1)
            .unwrap();
        provider_builder
            .each_workspace_resource(factory, scoped_resource)
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(10)))
            .unwrap();
        provider_builder
            .resource_mutation(mutation)
            .unwrap()
            .bind(scoped_resource::replace(|value: &u64| Ok(value + 1)))
            .unwrap();
        let _ = app
            .install_extension(provider_builder.finish().unwrap())
            .unwrap_or_else(|error| panic!("provider install failed: {error:?}"));
        let foreign_extension = Extension::builder(
            foreign,
            "foreign-resource-mutator",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap()
        .finish()
        .unwrap();
        let _ = app.install_extension(foreign_extension).unwrap();

        let (provider_origin, foreign_origin, first_child_origin, second_child_origin) = {
            let ledger = app.runtime().extensions.borrow();
            let provider_origin = app.owner_origin(ledger.owner(provider).unwrap()).unwrap();
            let foreign_origin = app.owner_origin(ledger.owner(foreign).unwrap()).unwrap();
            let first_child = ledger.child_session_owners_for_scope(first).unwrap()[0];
            let second_child = ledger.child_session_owners_for_scope(second).unwrap()[0];
            (
                provider_origin,
                foreign_origin,
                app.owner_origin(first_child).unwrap(),
                app.owner_origin(second_child).unwrap(),
            )
        };

        let direct_callback_ran = Rc::new(Cell::new(false));
        let callback_probe = Rc::clone(&direct_callback_ran);
        let direct_result = app.update_resource(first, scoped_resource, move |_, _cx| {
            callback_probe.set(true);
        });
        assert!(matches!(
            direct_result,
            Err(ResourceError::ProviderAuthorityMismatch {
                resource,
                expected: ResourceProviderAuthority::Extension(expected),
                actual: ResourceProviderAuthority::Runtime,
            }) if resource == scoped_resource.id() && expected == provider
        ));
        assert!(!direct_callback_ran.get());

        app.update_resource_from_origin(
            provider_origin,
            app.app_scope(),
            app_resource,
            |root, cx| {
                *root += 1;
                cx.update_resource(first, scoped_resource, |child, _cx| *child += 1)
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            app.read_resource(first, scoped_resource, |value| *value),
            Ok(11)
        );

        let entity = app.new_entity(()).unwrap();
        let foreign_result = app
            .update_entity_by_id_from_origin(
                entity.id(),
                foreign_origin,
                first,
                "foreign scoped Resource mutation",
                |_: &mut (), cx| {
                    cx.update_resource(scoped_resource, |_| {
                        panic!("a foreign mutation callback must not execute")
                    })
                },
            )
            .unwrap();
        assert!(matches!(
            foreign_result,
            Err(ResourceError::ProviderAuthorityMismatch {
                resource,
                expected: ResourceProviderAuthority::Extension(expected),
                actual: ResourceProviderAuthority::Extension(actual),
            }) if resource == scoped_resource.id() && expected == provider && actual == foreign
        ));

        let foreign_operation = app.invoke_scope_resource_mutation(foreign_origin, first, mutation);
        assert!(matches!(
            foreign_operation,
            Err(crate::resource::ResourceMutationError::Resource(
                ResourceError::MutationExecutionOriginMismatch { .. }
            ))
        ));

        let sibling_result = app.update_resource_from_origin(
            first_child_origin,
            second,
            scoped_resource,
            |_, _cx| panic!("a sibling child mutation callback must not execute"),
        );
        assert!(matches!(
            sibling_result,
            Err(ResourceError::MutationExecutionOriginMismatch {
                resource,
                provider: owner,
                execution,
            }) if resource == scoped_resource.id()
                && owner == second_child_origin.owner()
                && execution == first_child_origin.owner()
        ));
        assert_eq!(
            app.read_resource(second, scoped_resource, |value| *value),
            Ok(10)
        );
        let sibling_operation =
            app.invoke_scope_resource_mutation(first_child_origin, second, mutation);
        assert!(matches!(
            sibling_operation,
            Err(crate::resource::ResourceMutationError::Resource(
                ResourceError::MutationExecutionOriginMismatch { .. }
            ))
        ));
        assert_eq!(
            app.census()
                .count(foreign_origin, CodeCarrierKind::ActiveExecution),
            0
        );

        let mut uninstall = app.begin_uninstall_extension(foreign).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(
            app.read_resource(first, scoped_resource, |value| *value),
            Ok(11)
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn provider_defined_scoped_resource_mutation_resolves_the_current_child_generation() {
        let provider = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0190);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0191);
        let operation = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0192);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0193),
            "provider operation state",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(provider);
        let mutation = ResourceMutation::new(operation, factory, resource);
        let mut app = Application::new();
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1930),
                "provider operation first",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1940),
                "provider operation second",
            )
            .unwrap();
        let callback_count = Rc::new(Cell::new(0));
        let callback_count_for_recipe = Rc::clone(&callback_count);
        let mut builder = Extension::builder(
            provider,
            "provider-defined-scoped-resource-mutation",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_resource(factory, resource)
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(10)))
            .unwrap();
        builder
            .resource_mutation(mutation)
            .unwrap()
            .bind(scoped_resource::replace(move |value: &u64| {
                callback_count_for_recipe.set(callback_count_for_recipe.get() + 1);
                Ok(value + 1)
            }))
            .unwrap();
        let before = app.extension_graph_fingerprint();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        assert_ne!(app.extension_graph_fingerprint(), before);

        let entity = app.new_entity(()).unwrap();
        let provider_origin = {
            let ledger = app.runtime().extensions.borrow();
            app.owner_origin(ledger.owner(provider).unwrap()).unwrap()
        };
        app.update_entity_by_id_from_origin(
            entity.id(),
            provider_origin,
            first,
            "provider-defined scoped Resource mutation",
            |_: &mut (), cx| cx.mutate_resource(mutation),
        )
        .unwrap()
        .unwrap();
        assert_eq!(callback_count.get(), 1);
        assert_eq!(app.read_resource(first, resource, |value| *value), Ok(11));
        assert_eq!(app.read_resource(second, resource, |value| *value), Ok(10));

        let direct_callback_ran = Rc::new(Cell::new(false));
        let direct_callback_probe = Rc::clone(&direct_callback_ran);
        let direct = app.update_resource(first, resource, move |value, _| {
            direct_callback_probe.set(true);
            *value += 100;
        });
        assert!(matches!(
            direct,
            Err(ResourceError::ProviderAuthorityMismatch { .. })
        ));
        assert!(!direct_callback_ran.get());

        app.update_entity_by_id_from_origin(
            entity.id(),
            provider_origin,
            second,
            "provider-defined scoped Resource mutation",
            |_: &mut (), cx| cx.mutate_resource(mutation),
        )
        .unwrap()
        .unwrap();
        assert_eq!(callback_count.get(), 2);
        assert_eq!(app.read_resource(second, resource, |value| *value), Ok(11));
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn provider_defined_scoped_resource_mutation_rebinds_after_replacement() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a0);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a1);
        let operation = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a2);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a3),
            "replaceable provider operation",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let mutation = ResourceMutation::new(operation, factory, resource);
        let build = |version: u16, delta: u64| {
            let mut builder = Extension::builder(
                extension,
                "replaceable-provider-operation",
                ExtensionVersion::new(1, version, 0),
            )
            .unwrap();
            builder
                .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
                .unwrap();
            builder
                .each_workspace_resource(factory, resource)
                .unwrap()
                .bind(scoped_resource::provide(|| Ok(10)))
                .unwrap();
            builder
                .resource_mutation(mutation)
                .unwrap()
                .bind(scoped_resource::replace(move |value: &u64| {
                    Ok(value.saturating_add(delta))
                }))
                .unwrap();
            builder.finish().unwrap()
        };

        let mut app = Application::new();
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1a30),
                "replaceable provider operation Workspace",
            )
            .unwrap();
        let _ = app.install_extension(build(0, 1)).unwrap();
        app.invoke_scope_resource_mutation(app.origin(), scope, mutation)
            .unwrap();
        assert_eq!(app.read_resource(scope, resource, |value| *value), Ok(11));

        let mut replacement = app.begin_replace_extension(build(1, 10)).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut replacement),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(app.read_resource(scope, resource, |value| *value), Ok(10));

        app.invoke_scope_resource_mutation(app.origin(), scope, mutation)
            .unwrap();
        assert_eq!(app.read_resource(scope, resource, |value| *value), Ok(20));
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_resource_mutation_descriptor_is_part_of_the_graph_fingerprint() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0194);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0195);
        let operation = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0196);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0197),
            "fingerprinted provider operation",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);

        let build = |with_operation: bool, captured: u64| {
            let mut builder = Extension::builder(
                extension,
                "scoped-resource-mutation-fingerprint",
                ExtensionVersion::new(1, 0, 0),
            )
            .unwrap();
            builder
                .each_workspace_resource(factory, resource)
                .unwrap()
                .bind(scoped_resource::provide(|| Ok(1)))
                .unwrap();
            if with_operation {
                builder
                    .resource_mutation(ResourceMutation::new(operation, factory, resource))
                    .unwrap()
                    .bind(scoped_resource::replace(move |value: &u64| {
                        Ok(value.saturating_add(captured))
                    }))
                    .unwrap();
            }
            let mut app = Application::new();
            let scope = app
                .create_workspace_scope(
                    crate::resource::ScopeKey::from_u128(0x1970),
                    "fingerprint Workspace",
                )
                .unwrap();
            let _ = app.install_extension(builder.finish().unwrap()).unwrap();
            let fingerprint = app.extension_graph_fingerprint();
            (app, scope, fingerprint)
        };

        let (_, _, without) = build(false, 1);
        let (_, _, with_one) = build(true, 1);
        let (_, _, with_two) = build(true, 2);
        assert_ne!(without, with_one);
        assert_eq!(with_one, with_two);
    }

    #[test]
    fn provider_defined_scoped_resource_mutation_rejection_preserves_value_and_revision() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0198);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0199);
        let operation = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_019a);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_019b),
            "rejected provider operation",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let mutation = ResourceMutation::new(operation, factory, resource);
        let mut app = Application::new();
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x19b0),
                "rejected provider operation Workspace",
            )
            .unwrap();
        let mut builder = Extension::builder(
            extension,
            "rejected-provider-operation",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_resource(factory, resource)
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(7)))
            .unwrap();
        builder
            .resource_mutation(mutation)
            .unwrap()
            .bind(scoped_resource::replace(|_: &u64| {
                Err(ExtensionFailure::new(
                    "provider-rejected",
                    "provider intentionally rejected this operation",
                ))
            }))
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let entity = app.new_entity(()).unwrap();
        let origin = {
            let ledger = app.runtime().extensions.borrow();
            app.owner_origin(ledger.owner(extension).unwrap()).unwrap()
        };
        let before = app.observe_resource(scope, resource).unwrap().revision();
        app.take_resource_changes();
        let result = app
            .update_entity_by_id_from_origin(
                entity.id(),
                origin,
                scope,
                "rejected provider operation",
                |_: &mut (), cx| cx.mutate_resource(mutation),
            )
            .unwrap();
        assert!(matches!(
            result,
            Err(crate::resource::ResourceMutationError::Provider(failure))
                if failure.code() == "provider-rejected"
        ));
        assert_eq!(app.read_resource(scope, resource, |value| *value), Ok(7));
        assert_eq!(
            app.observe_resource(scope, resource).unwrap().revision(),
            before
        );
        assert!(app.take_resource_changes().is_empty());
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn provider_defined_scoped_resource_mutation_panic_is_fenced_with_exact_reason() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a4);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a5);
        let operation = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a6);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_01a7),
            "panicking provider operation",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let mutation = ResourceMutation::new(operation, factory, resource);
        let mut builder = Extension::builder(
            extension,
            "panicking-provider-operation",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_resource(factory, resource)
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(10)))
            .unwrap();
        builder
            .resource_mutation(mutation)
            .unwrap()
            .bind(scoped_resource::replace(
                |_: &u64| -> Result<u64, ExtensionFailure> {
                    panic!("provider-defined Resource mutation panic")
                },
            ))
            .unwrap();
        let mut app = Application::new();
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1a70),
                "panicking provider operation Workspace",
            )
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.invoke_scope_resource_mutation(app.origin(), scope, mutation);
        }));
        assert!(panic.is_err());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ScopeResourceMutationPanicked {
                extension,
                local_key: operation,
                scope,
            })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn scoped_resource_replacement_requires_one_stable_contract() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017d);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017e);
        let resource_id = ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_017f);
        let scopes = ResourceScopes::new(false, true, true);
        let build =
            |version: u16, selector: ScopeFactorySelector, schema_version: u32, captured: u64| {
                let resource = Resource::<u64>::new(
                    resource_id,
                    "stable scoped replacement state",
                    crate::resource::ResourceSchema::new(
                        "stable scoped replacement state",
                        schema_version,
                    ),
                    scopes,
                    ResourceRetention::Transient,
                )
                .provided_by_extension(extension);
                let mut builder = Extension::builder(
                    extension,
                    "stable-scoped-resource-replacement",
                    ExtensionVersion::new(1, version, 0),
                )
                .unwrap();
                if version > 0 {
                    builder
                        .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
                        .unwrap();
                }
                let slot = match selector {
                    ScopeFactorySelector::EachWorkspace => {
                        builder.each_workspace_resource(factory, resource).unwrap()
                    }
                    ScopeFactorySelector::EachWindow => {
                        builder.each_window_resource(factory, resource).unwrap()
                    }
                };
                slot.bind(scoped_resource::provide(move || Ok(captured)))
                    .unwrap();
                builder.finish().unwrap()
            };

        let mut app = Application::new();
        let _ = app
            .install_extension(build(0, ScopeFactorySelector::EachWorkspace, 1, 1))
            .unwrap();
        let revision = app.extension_graph_revision();
        let fingerprint = app.extension_graph_fingerprint();

        for incompatible in [
            build(1, ScopeFactorySelector::EachWorkspace, 2, 2),
            build(1, ScopeFactorySelector::EachWindow, 1, 2),
        ] {
            let rejected = app.begin_replace_extension(incompatible).unwrap_err();
            assert_eq!(
                rejected.reason(),
                &ExtensionError::Resource(ResourceError::DeclarationConflict {
                    resource: resource_id,
                })
            );
            assert_eq!(rejected.into_extensions().len(), 1);
            assert_eq!(app.extension_graph_revision(), revision);
            assert_eq!(app.extension_graph_fingerprint(), fingerprint);
            assert!(app.user_dispatch_open());
            assert_eq!(app.extension_restart_reason(), None);
        }

        let mut replacement = app
            .begin_replace_extension(build(1, ScopeFactorySelector::EachWorkspace, 1, 99))
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut replacement),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(app.extension_graph_revision(), revision + 1);
        assert!(app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_resource_replacement_and_uninstall_retire_exact_child_values() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0180);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0181);
        let resource = Resource::<ScopedDropValue>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0182),
            "replaceable Workspace state",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let build = |version: u16, start: u64, drops: Rc<Cell<usize>>| {
            let sequence = Rc::new(Cell::new(start));
            let values = Rc::clone(&sequence);
            let mut builder = Extension::builder(
                extension,
                "replaceable-scoped-resource",
                ExtensionVersion::new(1, version, 0),
            )
            .unwrap();
            builder
                .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
                .unwrap();
            builder
                .each_workspace_resource(factory, resource)
                .unwrap()
                .bind(scoped_resource::provide(move || {
                    let value = values.get() + 1;
                    values.set(value);
                    Ok(ScopedDropValue {
                        value,
                        drops: Rc::clone(&drops),
                    })
                }))
                .unwrap();
            builder.finish().unwrap()
        };
        let first_drops = Rc::new(Cell::new(0));
        let second_drops = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1800),
                "first replaceable Workspace",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1810),
                "second replaceable Workspace",
            )
            .unwrap();
        let _ = app
            .install_extension(build(0, 10, Rc::clone(&first_drops)))
            .unwrap();
        app.take_resource_changes();

        let mut replacement = app
            .begin_replace_extension(build(1, 20, Rc::clone(&second_drops)))
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut replacement),
            Poll::Ready(Ok(_))
        ));

        assert_eq!(first_drops.get(), 2);
        assert_eq!(second_drops.get(), 0);
        assert_eq!(
            app.read_resource(first, resource, |value| value.value),
            Ok(21)
        );
        assert_eq!(
            app.read_resource(second, resource, |value| value.value),
            Ok(22)
        );
        assert_eq!(app.take_resource_changes().len(), 4);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            2
        );

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(second_drops.get(), 2);
        assert!(matches!(
            app.read_resource(first, resource, |_| ()),
            Err(ResourceError::Missing { .. })
        ));
        assert!(matches!(
            app.read_resource(second, resource, |_| ()),
            Err(ResourceError::Missing { .. })
        ));
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(
            app.scope_kind(first),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert_eq!(
            app.scope_kind(second),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn current_scoped_resource_schedules_a_previously_missing_window_interest() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0171);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0172);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0173),
            "late current Window Resource",
            ResourceScopes::WINDOW,
        )
        .provided_by_extension(extension);
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                crate::resource::ScopeKey::from_u128(0x1710),
                "Window observing a missing scoped Resource",
                None,
            )
            .unwrap();
        let entity = app.new_entity(()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let initial = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&initial, entity.id()).unwrap();
        let attempt = app.begin_view_render(&initial, placement).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, initial, vec![attempt.seal()])
            .unwrap();
        // SAFETY: this runtime-only test retains no sibling UI product.
        drop(unsafe { prepared.publish_code_free_for_test() });

        let replacement = app.begin_window_publication(&authority, window).unwrap();
        let mut attempt = app.begin_view_render(&replacement, placement).unwrap();
        assert!(attempt.read_resource(resource, |value| *value).is_err());
        drop(attempt);
        drop(replacement);
        assert!(app.take_invalidated_view_placements().is_empty());

        let mut builder = Extension::builder(
            extension,
            "managed-current-missing-resource",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_window_resource(factory, resource)
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(17)))
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let invalidated = app.take_invalidated_view_placements();
        assert_eq!(invalidated.len(), 1);
        assert_eq!(invalidated[0].window_scope(), window);
        assert_eq!(invalidated[0].placement_id(), placement);
        assert_eq!(app.read_resource(window, resource, |value| *value), Ok(17));
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn published_future_scope_recovery_finishes_forward_instead_of_rolling_back() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0174);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0175);
        let resource = Resource::<u64>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0176),
            "published future Workspace Resource",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let key = crate::resource::ScopeKey::from_u128(0x1740);
        let mut builder = Extension::builder(
            extension,
            "managed-published-future-resource",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_resource(factory, resource)
            .unwrap()
            .bind(scoped_resource::provide(|| Ok(23)))
            .unwrap();
        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let runtime = Rc::clone(app.runtime());

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _dependencies = runtime.resource_dependencies.borrow_mut();
            let _ = app.create_workspace_scope(key, "published future Workspace");
        }));
        assert!(panic.is_err());
        let scope = app
            .pending_future_scope_open()
            .expect("the published scope remains durably pending after invalidation panics");
        assert_eq!(
            app.scope_kind(scope),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert!(
            runtime
                .resources
                .borrow()
                .resolve(&[scope], resource)
                .unwrap()
                .is_some()
        );

        app.settle_pending_future_scope_open().unwrap();

        assert_eq!(app.pending_future_scope_open(), None);
        assert_eq!(
            app.scope_kind(scope),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert_eq!(app.take_resource_changes().len(), 1);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ScopeFactoryCohortUnavailable { scope })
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

    fn assert_pending_workspace_close_rejects_policy_replacement(
        active: crate::resource::WorkspaceClosePolicy,
        requested: crate::resource::WorkspaceClosePolicy,
    ) {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0138);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0139);
        let mut builder = Extension::builder(
            extension,
            "managed-workspace-close-policy",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .scope_factory(factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(|_| Ok(()))
            .unwrap();

        let mut app = Application::new();
        let workspace = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x1380),
                "policy Workspace",
            )
            .unwrap();
        let window = app
            .create_window_scope(
                crate::resource::ScopeKey::from_u128(0x1381),
                "policy Window",
                Some(workspace),
            )
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(workspace)
            .unwrap()[0];
        let blocker = app.runtime().register_code_carrier(
            app.owner_origin(child).unwrap(),
            CodeCarrierKind::CodeRegistry,
            "workspace-close policy blocker",
        );
        let pending_scope = match active {
            crate::resource::WorkspaceClosePolicy::CloseWindows => window,
            crate::resource::WorkspaceClosePolicy::DetachWindows => workspace,
        };

        assert!(matches!(
            app.close_workspace_scope(workspace, active),
            Err(crate::resource::ResourceError::Owner(
                crate::owner::OwnerError::ActiveCarriers { owner },
            )) if owner == child
        ));
        assert_eq!(
            app.pending_extension_scope_close_scope(),
            Some(pending_scope)
        );
        assert_eq!(
            app.owner_state(child),
            Ok(crate::owner::OwnerState::Closing)
        );

        assert!(matches!(
            app.close_workspace_scope(workspace, requested),
            Err(crate::resource::ResourceError::Scope(
                crate::resource::ScopeError::WorkspaceClosePolicyMismatch {
                    workspace: actual,
                    active: actual_active,
                    requested: actual_requested,
                },
            )) if actual == workspace
                && actual_active == active
                && actual_requested == requested
        ));
        assert_eq!(
            app.pending_extension_scope_close_scope(),
            Some(pending_scope)
        );
        assert_eq!(
            app.owner_state(child),
            Ok(crate::owner::OwnerState::Closing)
        );
        match active {
            crate::resource::WorkspaceClosePolicy::CloseWindows => {
                assert_eq!(app.window_workspace(window).unwrap(), Some(workspace));
            }
            crate::resource::WorkspaceClosePolicy::DetachWindows => {
                assert_eq!(app.window_workspace(window).unwrap(), None);
            }
        }
        assert_eq!(app.extension_restart_reason(), None);

        drop(blocker);
        app.close_workspace_scope(workspace, active).unwrap();
        assert_eq!(app.pending_extension_scope_close_scope(), None);
        assert!(matches!(
            app.scope_kind(workspace),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == workspace
        ));
        match active {
            crate::resource::WorkspaceClosePolicy::CloseWindows => {
                assert!(matches!(
                    app.scope_kind(window),
                    Err(crate::resource::ScopeError::Stale { scope }) if scope == window
                ));
            }
            crate::resource::WorkspaceClosePolicy::DetachWindows => {
                assert_eq!(
                    app.scope_kind(window),
                    Ok(crate::resource::ScopeKind::Window)
                );
                assert_eq!(app.window_workspace(window).unwrap(), None);
                app.close_window_scope(window).unwrap();
            }
        }
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn pending_close_windows_rejects_a_detach_windows_retry() {
        assert_pending_workspace_close_rejects_policy_replacement(
            crate::resource::WorkspaceClosePolicy::CloseWindows,
            crate::resource::WorkspaceClosePolicy::DetachWindows,
        );
    }

    #[test]
    fn pending_detach_windows_rejects_a_close_windows_retry() {
        assert_pending_workspace_close_rejects_policy_replacement(
            crate::resource::WorkspaceClosePolicy::DetachWindows,
            crate::resource::WorkspaceClosePolicy::CloseWindows,
        );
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
    fn detach_overflow_rejects_before_closing_the_workspace_subscription_child() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0138);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0139);
        let workspace_key = crate::resource::ScopeKey::from_u128(0x1380);
        let window_key = crate::resource::ScopeKey::from_u128(0x1390);
        let sender = Rc::new(RefCell::new(None));
        let sender_by_factory = Rc::clone(&sender);
        let callbacks = Rc::new(Cell::new(0));
        let callbacks_by_factory = Rc::clone(&callbacks);
        let spawner = RetainedSpawner::default();
        let mut builder = Extension::builder(
            extension,
            "managed-detach-overflow-subscription",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "detach-overflow scoped Subscription",
                move || {
                    let (created_sender, source) = byte_channel();
                    *sender_by_factory.borrow_mut() = Some(created_sender);
                    let callbacks = Rc::clone(&callbacks_by_factory);
                    Ok((source, move |_event| {
                        callbacks.set(callbacks.get() + 1);
                        Ok(())
                    }))
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let workspace = app
            .create_workspace_scope(workspace_key, "overflow Workspace")
            .unwrap();
        let window = app
            .create_window_scope(window_key, "attached Window", Some(workspace))
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(workspace)
            .unwrap()[0];
        app.runtime()
            .resource_scopes
            .borrow_mut()
            .set_window_resolution_stamp_for_test(window, u64::MAX)
            .unwrap();

        assert!(matches!(
            app.close_workspace_scope(
                workspace,
                crate::resource::WorkspaceClosePolicy::DetachWindows,
            ),
            Err(crate::resource::ResourceError::Scope(
                crate::resource::ScopeError::ResolutionStampOverflow { scope },
            )) if scope == window
        ));
        assert_eq!(app.pending_extension_scope_close_scope(), None);
        assert_eq!(app.owner_state(child), Ok(crate::owner::OwnerState::Open));
        assert_eq!(app.window_workspace(window).unwrap(), Some(workspace));
        assert_eq!(managed_subscription_counts(&app), (1, 1));
        sender
            .borrow()
            .as_ref()
            .expect("the scoped Subscription source remains installed")
            .try_send(vec![1])
            .unwrap();
        let _ = app.poll_async_work();
        assert_eq!(callbacks.get(), 1);
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());

        app.runtime()
            .resource_scopes
            .borrow_mut()
            .set_window_resolution_stamp_for_test(window, 0)
            .unwrap();
        assert!(
            app.close_workspace_scope(
                workspace,
                crate::resource::WorkspaceClosePolicy::DetachWindows,
            )
            .is_err()
        );
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let _ = app.poll_async_work();
        app.close_workspace_scope(
            workspace,
            crate::resource::WorkspaceClosePolicy::DetachWindows,
        )
        .unwrap();
        assert_eq!(app.window_workspace(window).unwrap(), None);
        assert_eq!(managed_subscription_counts(&app), (0, 0));
        app.close_window_scope(window).unwrap();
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
    fn future_scoped_resource_rollback_suppresses_changes_and_preserves_exact_retry() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0143);
        let resource_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0144);
        let rejecting_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0145);
        let resource = Resource::<ScopedDropValue>::transient(
            ResourceId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0146),
            "future Workspace state",
            ResourceScopes::WORKSPACE,
        )
        .provided_by_extension(extension);
        let key = crate::resource::ScopeKey::from_u128(0x1430);
        let drops = Rc::new(Cell::new(0));
        let factory_drops = Rc::clone(&drops);
        let sequence = Rc::new(Cell::new(0));
        let factory_sequence = Rc::clone(&sequence);
        let fail_next = Rc::new(Cell::new(true));
        let fail_by_factory = Rc::clone(&fail_next);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-resource-rollback",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_resource(resource_factory, resource)
            .unwrap()
            .bind(scoped_resource::provide(move || {
                let next = factory_sequence.get() + 1;
                factory_sequence.set(next);
                Ok(ScopedDropValue {
                    value: next,
                    drops: Rc::clone(&factory_drops),
                })
            }))
            .unwrap();
        builder
            .scope_factory(rejecting_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |_| {
                if fail_by_factory.replace(false) {
                    Err(ExtensionFailure::new(
                        "future-scope-rejected-after-resource",
                        "the later factory rejected the provisional scope",
                    ))
                } else {
                    Ok(())
                }
            })
            .unwrap();

        let mut app = Application::new();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        assert!(app.take_resource_changes().is_empty());
        let rejected_scope = match app
            .create_workspace_scope(key, "rejected scoped Resource")
            .unwrap_err()
        {
            crate::resource::ScopeError::ExtensionFactoryRejected { scope, .. } => scope,
            other => panic!("unexpected scoped Resource rejection: {other:?}"),
        };

        assert_eq!(drops.get(), 1);
        assert!(app.take_resource_changes().is_empty());
        assert!(matches!(
            app.scope_kind(rejected_scope),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == rejected_scope
        ));
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );

        let retried = app
            .create_workspace_scope(key, "retried scoped Resource")
            .unwrap();
        assert_ne!(retried, rejected_scope);
        assert_eq!(
            app.read_resource(retried, resource, |value| value.value),
            Ok(2)
        );
        assert_eq!(app.take_resource_changes().len(), 1);
        let resource_origins = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(retried)
            .unwrap()
            .into_iter()
            .map(|owner| app.owner_origin(owner).unwrap())
            .filter(|origin| app.census().count(*origin, CodeCarrierKind::TypedState) != 0)
            .collect::<Vec<_>>();
        assert_eq!(
            resource_origins
                .iter()
                .map(|origin| app.census().count(*origin, CodeCarrierKind::TypedState))
                .collect::<Vec<_>>(),
            [1]
        );

        app.close_workspace_scope(retried, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(drops.get(), 2);
        assert_eq!(app.take_resource_changes().len(), 1);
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
    fn managed_scoped_task_current_cohort_stages_every_driver_before_submission() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0201);
        let task_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0202);
        let rejecting_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0203);
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2010),
                "first current scoped Task",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2020),
                "second current scoped Task",
            )
            .unwrap();
        let mut builder = Extension::builder(
            extension,
            "managed-current-scoped-task-staging",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(task_factory)
            .unwrap()
            .bind(scoped_task::run("current scoped Task", || {
                Ok(|_cancel| std::future::pending::<()>())
            }))
            .unwrap();
        builder
            .scope_factory(rejecting_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |cx| {
                if cx.scope_for_test() == second {
                    Err(ExtensionFailure::new(
                        "later-current-factory-rejected",
                        "the complete current cohort must fail before Task submission",
                    ))
                } else {
                    Ok(())
                }
            })
            .unwrap();

        let rejected = app
            .install_extension(builder.finish().unwrap())
            .unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::ScopeFactoryActivationFailed {
                extension: failed,
                local_key,
                scope,
                ..
            } if *failed == extension && *local_key == rejecting_factory && *scope == second
        ));
        assert_eq!(spawner.driver_count(), 0);
        assert_eq!(managed_task_counts(&app).0, 0);
        assert_eq!(app.extension_graph_fingerprint().extension_count(), 1);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .child_session_owners_for_scope(first)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn future_scoped_task_author_rejection_is_invisible_and_exactly_retryable() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0211);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0212);
        let key = crate::resource::ScopeKey::from_u128(0x2110);
        let fail_next = Rc::new(Cell::new(true));
        let fail_by_factory = Rc::clone(&fail_next);
        let spawner = RetainedSpawner::default();
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-task-retry",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(factory)
            .unwrap()
            .bind(scoped_task::run("future scoped Task", move || {
                if fail_by_factory.replace(false) {
                    return Err(ExtensionFailure::new(
                        "future-task-rejected",
                        "the Task recipe rejected the provisional Workspace",
                    ));
                }
                Ok(|cancel: TaskCancellation| async move {
                    poll_fn(|_| {
                        cancel
                            .is_cancelled()
                            .then_some(())
                            .map_or(Poll::Pending, Poll::Ready)
                    })
                    .await;
                })
            }))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let rejected_scope = match app
            .create_workspace_scope(key, "rejected future scoped Task")
            .unwrap_err()
        {
            crate::resource::ScopeError::ExtensionFactoryRejected {
                extension: failed,
                local_key,
                scope,
                failure,
            } => {
                assert_eq!(failed, extension);
                assert_eq!(local_key, factory);
                assert_eq!(failure.code(), "future-task-rejected");
                scope
            }
            other => panic!("unexpected scoped Task rejection: {other:?}"),
        };
        assert_eq!(spawner.driver_count(), 0);
        assert!(matches!(
            app.scope_kind(rejected_scope),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == rejected_scope
        ));
        assert_eq!(app.lifecycle_extension_owner_count(), 1);
        assert_eq!(app.extension_restart_reason(), None);

        let scope = app
            .create_workspace_scope(key, "retried future scoped Task")
            .unwrap();
        assert_ne!(scope, rejected_scope);
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(
            app.scope_kind(scope),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert!(
            app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let _ = app.poll_async_work();
        app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn future_scoped_task_staged_before_later_rejection_rolls_back_cleanly() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0221);
        let task_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0222);
        let rejecting_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0223);
        let key = crate::resource::ScopeKey::from_u128(0x2210);
        let fail_next = Rc::new(Cell::new(true));
        let reject_once = Rc::clone(&fail_next);
        let spawner = RetainedSpawner::default();
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-task-later-rejection",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(task_factory)
            .unwrap()
            .bind(scoped_task::run("staged future scoped Task", || {
                Ok(|cancel: TaskCancellation| async move {
                    poll_fn(|_| {
                        cancel
                            .is_cancelled()
                            .then_some(())
                            .map_or(Poll::Pending, Poll::Ready)
                    })
                    .await;
                })
            }))
            .unwrap();
        builder
            .scope_factory(rejecting_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |_cx| {
                if reject_once.replace(false) {
                    Err(ExtensionFailure::new(
                        "later-factory-rejected",
                        "a later factory rejected after the scoped Task was staged",
                    ))
                } else {
                    Ok(())
                }
            })
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let rejected_scope = match app
            .create_workspace_scope(key, "later rejected scoped Task")
            .unwrap_err()
        {
            crate::resource::ScopeError::ExtensionFactoryRejected {
                extension: failed,
                local_key,
                scope,
                failure,
            } => {
                assert_eq!(failed, extension);
                assert_eq!(local_key, rejecting_factory);
                assert_eq!(failure.code(), "later-factory-rejected");
                scope
            }
            other => panic!("unexpected later factory rejection: {other:?}"),
        };
        assert_eq!(spawner.driver_count(), 0);
        assert_eq!(managed_task_counts(&app).0, 0);
        assert!(matches!(
            app.scope_kind(rejected_scope),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == rejected_scope
        ));
        assert_eq!(app.lifecycle_extension_owner_count(), 1);
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .lifecycle_shutdown_state()
                .child_sessions,
            0
        );
        assert_eq!(app.extension_restart_reason(), None);

        let scope = app
            .create_workspace_scope(key, "retried later rejected scoped Task")
            .unwrap();
        assert_ne!(scope, rejected_scope);
        assert_eq!(spawner.driver_count(), 1);
        assert!(
            app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let _ = app.poll_async_work();
        app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn future_scoped_task_driver_failure_names_the_exact_child_owner() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0213);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0214);
        let key = crate::resource::ScopeKey::from_u128(0x2130);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-task-driver-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(factory)
            .unwrap()
            .bind(scoped_task::run("dropped future scoped Task", || {
                Ok(|_cancel| std::future::pending::<()>())
            }))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(DroppingSpawner),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let error = app
            .create_workspace_scope(key, "driver-failed future scoped Task")
            .unwrap_err();
        let scope = app
            .runtime()
            .resource_scopes
            .borrow()
            .open_scopes_of_kind(crate::resource::ScopeKind::Workspace)
            .into_iter()
            .find_map(|(candidate, scope)| (candidate == key).then_some(scope))
            .expect("post-commit Task failure preserves the published Workspace");
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];

        assert!(matches!(
            error,
            crate::resource::ScopeError::Runtime(crate::RuntimeEntryError::RestartPending {
                reason: crate::RuntimeRestartReason::TaskDriverFailed { owner, .. }
            }) if owner == child
        ));
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskDriverFailed { owner, .. }) if owner == child
        ));
        assert_eq!(
            app.scope_kind(scope),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn current_scoped_task_panic_names_the_exact_child_owner() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0215);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0216);
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(InlinePollingSpawner),
        );
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2150),
                "panicking current scoped Task",
            )
            .unwrap();
        let mut builder = Extension::builder(
            extension,
            "managed-current-scoped-task-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(factory)
            .unwrap()
            .bind(scoped_task::run("panicking current scoped Task", || {
                Ok(|_cancel| async move {
                    panic!("current scoped Task panicked");
                })
            }))
            .unwrap();

        assert!(app.install_extension(builder.finish().unwrap()).is_err());
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];

        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::TaskPanicked { owner, .. }) if owner == child
        ));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn closing_one_scope_cancels_only_its_scoped_task() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0221);
        let root_task = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0222);
        let scoped_task =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0223);
        let spawner = RetainedSpawner::default();
        let mut builder = Extension::builder(
            extension,
            "managed-exact-scope-task-close",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .task(root_task)
            .unwrap()
            .bind(task::run("root Task", |cancel| async move {
                poll_fn(|_| {
                    cancel
                        .is_cancelled()
                        .then_some(())
                        .map_or(Poll::Pending, Poll::Ready)
                })
                .await;
            }))
            .unwrap();
        builder
            .each_workspace_task(scoped_task)
            .unwrap()
            .bind(scoped_task::run("scoped Task", || {
                Ok(|cancel: TaskCancellation| async move {
                    poll_fn(|_| {
                        cancel
                            .is_cancelled()
                            .then_some(())
                            .map_or(Poll::Pending, Poll::Ready)
                    })
                    .await;
                })
            }))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2210),
                "first scoped Task",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2220),
                "second scoped Task",
            )
            .unwrap();
        assert_eq!(spawner.driver_count(), 3);

        assert!(
            app.close_workspace_scope(first, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        let outcomes = spawner.poll_drivers();
        assert_eq!(
            outcomes.iter().filter(|outcome| outcome.is_ready()).count(),
            1
        );
        let _ = app.poll_async_work();
        app.close_workspace_scope(first, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(spawner.driver_count(), 2);
        assert_eq!(
            app.scope_kind(second),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert_eq!(app.extension_restart_reason(), None);

        assert!(
            app.close_workspace_scope(second, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        let outcomes = spawner.poll_drivers();
        assert_eq!(
            outcomes.iter().filter(|outcome| outcome.is_ready()).count(),
            1
        );
        let _ = app.poll_async_work();
        app.close_workspace_scope(second, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(spawner.driver_count(), 1);
        assert!(app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn naturally_completed_scoped_task_releases_child_retention_without_cancellation() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0231);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0232);
        let spawner = RetainedSpawner::default();
        let mut builder = Extension::builder(
            extension,
            "managed-natural-scoped-task",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(factory)
            .unwrap()
            .bind(scoped_task::run("naturally completed scoped Task", || {
                Ok(|_cancel| std::future::ready(()))
            }))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2310),
                "natural scoped Task",
            )
            .unwrap();

        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let _ = app.poll_async_work();
        app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();

        assert_eq!(spawner.driver_count(), 0);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
    }

    #[test]
    fn scoped_task_uninstall_waits_for_every_child_driver_acknowledgement() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0241);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0242);
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2410),
                "first uninstall-scoped Task",
            )
            .unwrap();
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2420),
                "second uninstall-scoped Task",
            )
            .unwrap();
        let mut builder = Extension::builder(
            extension,
            "managed-scoped-task-uninstall",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_task(factory)
            .unwrap()
            .bind(scoped_task::run("uninstall-scoped Task", || {
                Ok(|cancel: TaskCancellation| async move {
                    poll_fn(|_| {
                        cancel
                            .is_cancelled()
                            .then_some(())
                            .map_or(Poll::Pending, Poll::Ready)
                    })
                    .await;
                })
            }))
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        assert_eq!(spawner.driver_count(), 2);

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Pending
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(()), Poll::Ready(())]);
        assert!(app.poll_async_work().made_progress());
        let removed = match app.poll_extension_transaction(&mut uninstall) {
            Poll::Ready(Ok(commit)) => commit,
            _ => panic!("scoped Task uninstall did not complete after both acknowledgements"),
        };

        assert_eq!(removed.removed(), [extension]);
        assert_eq!(spawner.driver_count(), 0);
        let shutdown = app.runtime().extensions.borrow().lifecycle_shutdown_state();
        assert_eq!(shutdown.child_sessions, 0);
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 0);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
    }

    #[test]
    fn scoped_task_replacement_retires_the_old_child_before_submitting_the_new_generation() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0251);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0252);
        let build = |version: u16| {
            let mut builder = Extension::builder(
                extension,
                "managed-scoped-task-replacement",
                ExtensionVersion::new(1, version, 0),
            )
            .unwrap();
            builder
                .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
                .unwrap();
            builder
                .each_workspace_task(factory)
                .unwrap()
                .bind(scoped_task::run("replaceable scoped Task", || {
                    Ok(|cancel: TaskCancellation| async move {
                        poll_fn(|_| {
                            cancel
                                .is_cancelled()
                                .then_some(())
                                .map_or(Poll::Pending, Poll::Ready)
                        })
                        .await;
                    })
                }))
                .unwrap();
            builder.finish().unwrap()
        };
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x2510),
                "replaceable scoped Task",
            )
            .unwrap();
        let _ = app.install_extension(build(0)).unwrap();
        let old_child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];
        assert_eq!(spawner.driver_count(), 1);

        let mut replacement = app.begin_replace_extension(build(1)).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut replacement),
            Poll::Pending
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(app.poll_async_work().made_progress());
        let change = match app.poll_extension_transaction(&mut replacement) {
            Poll::Ready(Ok(change)) => change,
            _ => {
                panic!("scoped Task replacement did not continue after old-driver acknowledgement")
            }
        };
        let new_child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];

        assert_eq!(change.replaced(), [extension]);
        assert_ne!(new_child, old_child);
        assert!(matches!(
            app.owner_state(old_child),
            Err(crate::owner::OwnerError::Stale { owner }) if owner == old_child
        ));
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
    }

    #[test]
    fn managed_scoped_subscription_current_cohort_stages_every_source_before_activation() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0311);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0312);
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3110),
                "first current scoped Subscription",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3120),
                "second current scoped Subscription",
            )
            .unwrap();
        let staged = Rc::new(Cell::new(0));
        let activations = Rc::new(Cell::new(0));
        let senders = Rc::new(RefCell::new(Vec::new()));
        let staged_by_factory = Rc::clone(&staged);
        let activations_by_factory = Rc::clone(&activations);
        let senders_by_factory = Rc::clone(&senders);
        let mut builder = Extension::builder(
            extension,
            "managed-current-scoped-subscription-staging",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "current scoped Subscription",
                move || {
                    let (sender, source) = byte_channel();
                    senders_by_factory.borrow_mut().push(sender);
                    staged_by_factory.set(staged_by_factory.get() + 1);
                    Ok((
                        ScopedStagingSource {
                            source,
                            staged: Rc::clone(&staged_by_factory),
                            expected_staged: 2,
                            activations: Rc::clone(&activations_by_factory),
                        },
                        |_event| Ok(()),
                    ))
                },
            ))
            .unwrap();

        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        assert_eq!(staged.get(), 2);
        assert_eq!(activations.get(), 2);
        assert_eq!(spawner.driver_count(), 2);
        assert_eq!(managed_subscription_counts(&app), (2, 2));
        for sender in senders.borrow().iter() {
            sender.try_send(vec![1]).unwrap();
        }
        let _ = app.poll_async_work();

        for scope in [first, second] {
            assert!(
                app.close_workspace_scope(
                    scope,
                    crate::resource::WorkspaceClosePolicy::CloseWindows,
                )
                .is_err()
            );
            assert_eq!(
                spawner
                    .poll_drivers()
                    .into_iter()
                    .filter(Poll::is_ready)
                    .count(),
                1
            );
            let _ = app.poll_async_work();
            app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .unwrap();
        }
        assert_eq!(managed_subscription_counts(&app), (0, 0));
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_subscription_recipe_isolates_hostile_drops_during_descriptor_panic() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0313);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0314);
        let source_drops = Rc::new(Cell::new(0));
        let callback_drops = Rc::new(Cell::new(0));
        let source_drops_by_factory = Rc::clone(&source_drops);
        let callback_drops_by_factory = Rc::clone(&callback_drops);
        let mut builder = Extension::builder(
            extension,
            "managed-scoped-subscription-descriptor-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "descriptor-panicking scoped Subscription",
                move || {
                    let callback_drop =
                        PanickingScopedCallbackDrop(Rc::clone(&callback_drops_by_factory));
                    Ok((
                        DescriptorPanickingScopedSource {
                            drops: Rc::clone(&source_drops_by_factory),
                        },
                        move |_event| {
                            let _ = &callback_drop;
                            Ok(())
                        },
                    ))
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3140),
                "descriptor-panicking scoped Subscription",
            )
            .unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.install_extension(builder.finish().unwrap());
        }));

        assert!(panic.is_err());
        assert_eq!(source_drops.get(), 1);
        assert_eq!(callback_drops.get(), 1);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationPanic { extension })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn scoped_subscription_activation_failure_precedes_unactivated_source_drop_panic() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0315);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0316);
        let factory_calls = Rc::new(Cell::new(0));
        let source_drops = Rc::new(Cell::new(0));
        let factory_calls_by_factory = Rc::clone(&factory_calls);
        let source_drops_by_factory = Rc::clone(&source_drops);
        let mut builder = Extension::builder(
            extension,
            "managed-scoped-subscription-primary-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "failing current scoped Subscription",
                move || {
                    let invocation = factory_calls_by_factory.get();
                    factory_calls_by_factory.set(invocation + 1);
                    Ok((
                        FailingScopedSourceWithTailDrop {
                            panic_on_drop: invocation == 1,
                            drops: Rc::clone(&source_drops_by_factory),
                        },
                        |_event| Ok(()),
                    ))
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3150),
                "first failing scoped Subscription",
            )
            .unwrap();
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3160),
                "second unactivated scoped Subscription",
            )
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.install_extension(builder.finish().unwrap())
        }))
        .expect("the unactivated sibling source Drop panic remains secondary");
        let rejected = match result {
            Ok(_) => panic!("the first scoped Subscription activation failure must reject install"),
            Err(rejected) => rejected,
        };

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::ActivationFailed { extension: failed },
            } if *failed == extension
        ));
        assert_eq!(factory_calls.get(), 2);
        assert_eq!(source_drops.get(), 2);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn current_scope_factory_rejection_precedes_staged_subscription_drop_panic() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0317);
        let subscription_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0318);
        let rejecting_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0319);
        let source_drops = Rc::new(Cell::new(0));
        let source_drops_by_factory = Rc::clone(&source_drops);
        let mut builder = Extension::builder(
            extension,
            "managed-current-scope-primary-rejection",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(subscription_factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "staged current scoped Subscription",
                move || {
                    Ok((
                        FailingScopedSourceWithTailDrop {
                            panic_on_drop: true,
                            drops: Rc::clone(&source_drops_by_factory),
                        },
                        |_event| Ok(()),
                    ))
                },
            ))
            .unwrap();
        builder
            .scope_factory(rejecting_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(|_cx| {
                Err(ExtensionFailure::new(
                    "later-current-factory-rejected",
                    "a later current-scope factory rejected after Subscription staging",
                ))
            })
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3190),
                "current scope with a later rejecting factory",
            )
            .unwrap();

        let result = catch_unwind(AssertUnwindSafe(|| {
            app.install_extension(builder.finish().unwrap())
        }))
        .expect("the staged Subscription Drop panic remains secondary");
        let rejected = match result {
            Ok(_) => panic!("the later current-scope factory rejection must reject install"),
            Err(rejected) => rejected,
        };

        assert!(matches!(
            rejected.reason(),
            super::super::ExtensionError::ScopeFactoryActivationFailed {
                extension: failed,
                local_key,
                scope: failed_scope,
                failure,
            } if *failed == extension
                && *local_key == rejecting_factory
                && *failed_scope == scope
                && failure.code() == "later-current-factory-rejected"
        ));
        assert_eq!(source_drops.get(), 1);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ActivationFailed { extension })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn future_scoped_subscription_staged_before_later_rejection_rolls_back_cleanly() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0321);
        let subscription_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0322);
        let rejecting_factory =
            LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0323);
        let key = crate::resource::ScopeKey::from_u128(0x3210);
        let fail_next = Rc::new(Cell::new(true));
        let reject_once = Rc::clone(&fail_next);
        let senders = Rc::new(RefCell::new(Vec::new()));
        let senders_by_factory = Rc::clone(&senders);
        let spawner = RetainedSpawner::default();
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-subscription-later-rejection",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(subscription_factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "staged future scoped Subscription",
                move || {
                    let (sender, source) = byte_channel();
                    senders_by_factory.borrow_mut().push(sender);
                    Ok((source, |_event| Ok(())))
                },
            ))
            .unwrap();
        builder
            .scope_factory(rejecting_factory, ScopeFactorySelector::EachWorkspace)
            .unwrap()
            .bind(move |_cx| {
                if reject_once.replace(false) {
                    Err(ExtensionFailure::new(
                        "later-factory-rejected",
                        "a later factory rejected after the scoped Subscription was staged",
                    ))
                } else {
                    Ok(())
                }
            })
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let rejected_scope = match app
            .create_workspace_scope(key, "later rejected scoped Subscription")
            .unwrap_err()
        {
            crate::resource::ScopeError::ExtensionFactoryRejected {
                extension: failed,
                local_key,
                scope,
                failure,
            } => {
                assert_eq!(failed, extension);
                assert_eq!(local_key, rejecting_factory);
                assert_eq!(failure.code(), "later-factory-rejected");
                scope
            }
            other => panic!("unexpected later factory rejection: {other:?}"),
        };
        assert_eq!(spawner.driver_count(), 0);
        assert_eq!(managed_subscription_counts(&app), (0, 0));
        assert_eq!(
            senders.borrow()[0].try_send(vec![1]).unwrap_err().kind(),
            crate::subscription::source::SourceSubmitErrorKind::Closed
        );
        assert!(matches!(
            app.scope_kind(rejected_scope),
            Err(crate::resource::ScopeError::Stale { scope }) if scope == rejected_scope
        ));
        assert_eq!(app.extension_restart_reason(), None);

        let scope = app
            .create_workspace_scope(key, "retried later rejected scoped Subscription")
            .unwrap();
        assert_ne!(scope, rejected_scope);
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(managed_subscription_counts(&app), (1, 2));
        senders.borrow()[1].try_send(vec![2]).unwrap();
        let _ = app.poll_async_work();
        assert!(
            app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let _ = app.poll_async_work();
        app.close_workspace_scope(scope, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(managed_subscription_counts(&app), (0, 0));
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn future_scoped_subscription_activation_failure_names_the_exact_child_owner() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0331);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0332);
        let key = crate::resource::ScopeKey::from_u128(0x3310);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-subscription-activation-failure",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "failing future scoped Subscription",
                || Ok((FailingScopedSource, |_event| Ok(()))),
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(RetainedSpawner::default()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let error = app
            .create_workspace_scope(key, "activation-failed scoped Subscription")
            .unwrap_err();
        let scope = app
            .runtime()
            .resource_scopes
            .borrow()
            .open_scopes_of_kind(crate::resource::ScopeKind::Workspace)
            .into_iter()
            .find_map(|(candidate, scope)| (candidate == key).then_some(scope))
            .expect("post-commit source failure preserves the published Workspace");
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];
        let diagnostics = app.source_failure_diagnostics();
        let diagnostic = diagnostics
            .recent()
            .last()
            .expect("the failed scoped source retains one bounded diagnostic");

        assert!(matches!(
            error,
            crate::resource::ScopeError::Runtime(crate::RuntimeEntryError::RestartPending {
                reason: crate::RuntimeRestartReason::Extension(
                    ExtensionRestartReason::ScopeFactoryOpenFailed {
                        extension: failed,
                        local_key,
                        scope: failed_scope,
                    }
                )
            }) if failed == extension && local_key == factory && failed_scope == scope
        ));
        assert_eq!(diagnostic.origin().owner(), child);
        assert!(matches!(
            diagnostic.target(),
            crate::subscription::source::SourceFailureTarget::Extension {
                extension: failed,
                local_key,
                scope: Some(failed_scope),
                ..
            } if *failed == extension && *local_key == factory && *failed_scope == scope
        ));
        assert_eq!(managed_subscription_counts(&app), (0, 1));
        assert_eq!(
            app.scope_kind(scope),
            Ok(crate::resource::ScopeKind::Workspace)
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn future_scoped_subscription_driver_drop_preserves_exact_scope_failure() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0333);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0334);
        let key = crate::resource::ScopeKey::from_u128(0x3340);
        let mut builder = Extension::builder(
            extension,
            "managed-future-scoped-subscription-driver-drop",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "driver-dropped future scoped Subscription",
                || {
                    let (_sender, source) = byte_channel();
                    Ok((source, |_event| Ok(())))
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(DroppingSpawner),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();

        let error = app
            .create_workspace_scope(key, "driver-dropped scoped Subscription")
            .unwrap_err();
        let scope = app
            .runtime()
            .resource_scopes
            .borrow()
            .open_scopes_of_kind(crate::resource::ScopeKind::Workspace)
            .into_iter()
            .find_map(|(candidate, scope)| (candidate == key).then_some(scope))
            .expect("post-commit source failure preserves the published Workspace");

        assert!(matches!(
            error,
            crate::resource::ScopeError::Runtime(crate::RuntimeEntryError::RestartPending {
                reason: crate::RuntimeRestartReason::Extension(
                    ExtensionRestartReason::ScopeFactoryOpenFailed {
                        extension: failed,
                        local_key,
                        scope: failed_scope,
                    }
                )
            }) if failed == extension && local_key == factory && failed_scope == scope
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::ScopeFactoryOpenFailed {
                extension,
                local_key: factory,
                scope,
            })
        );
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn current_scoped_subscription_driver_drop_after_deadline_preserves_deadline() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0335);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0336);
        let mut builder = Extension::builder(
            extension,
            "managed-current-scoped-subscription-driver-drop-deadline",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "late driver-dropped current scoped Subscription",
                || {
                    let (_sender, source) = byte_channel();
                    Ok((LateDroppingScopedSource { source }, |_event| Ok(())))
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(DroppingSpawner),
        );
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3360),
                "late driver-dropped scoped Subscription",
            )
            .unwrap();
        app.set_extension_activation_timeout_for_test(std::time::Duration::from_millis(1));

        let rejected = match app.install_extension(builder.finish().unwrap()) {
            Ok(_) => panic!("the late driver drop must reject managed activation"),
            Err(rejected) => rejected,
        };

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
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn closing_one_scope_cancels_only_its_scoped_subscription() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0341);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0342);
        let spawner = RetainedSpawner::default();
        let senders = Rc::new(RefCell::new(Vec::new()));
        let senders_by_factory = Rc::clone(&senders);
        let callback_counts = Rc::new(RefCell::new(Vec::<Rc<Cell<usize>>>::new()));
        let callback_counts_by_factory = Rc::clone(&callback_counts);
        let mut builder = Extension::builder(
            extension,
            "managed-exact-scope-subscription-close",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "scoped Subscription",
                move || {
                    let (sender, source) = byte_channel();
                    let calls = Rc::new(Cell::new(0));
                    senders_by_factory.borrow_mut().push(sender);
                    callback_counts_by_factory
                        .borrow_mut()
                        .push(Rc::clone(&calls));
                    Ok((source, move |_event| {
                        calls.set(calls.get() + 1);
                        Ok(())
                    }))
                },
            ))
            .unwrap();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let first = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3410),
                "first scoped Subscription",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3420),
                "second scoped Subscription",
            )
            .unwrap();
        assert_eq!(spawner.driver_count(), 2);
        senders.borrow()[0].try_send(vec![1]).unwrap();
        senders.borrow()[1].try_send(vec![2]).unwrap();
        let _ = app.poll_async_work();
        assert_eq!(callback_counts.borrow()[0].get(), 1);
        assert_eq!(callback_counts.borrow()[1].get(), 1);

        senders.borrow()[0].try_send(vec![3]).unwrap();

        assert!(
            app.close_workspace_scope(first, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        let outcomes = spawner.poll_drivers();
        assert_eq!(
            outcomes.iter().filter(|outcome| outcome.is_ready()).count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| outcome.is_pending())
                .count(),
            1
        );
        let _ = app.poll_async_work();
        assert_eq!(callback_counts.borrow()[0].get(), 1);
        app.close_workspace_scope(first, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(managed_subscription_counts(&app), (1, 1));
        assert_eq!(
            senders.borrow()[0].try_send(vec![4]).unwrap_err().kind(),
            crate::subscription::source::SourceSubmitErrorKind::Closed
        );
        senders.borrow()[1].try_send(vec![5]).unwrap();
        let _ = app.poll_async_work();
        assert_eq!(callback_counts.borrow()[0].get(), 1);
        assert_eq!(callback_counts.borrow()[1].get(), 2);
        assert_eq!(
            app.scope_kind(second),
            Ok(crate::resource::ScopeKind::Workspace)
        );

        assert!(
            app.close_workspace_scope(second, crate::resource::WorkspaceClosePolicy::CloseWindows)
                .is_err()
        );
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        let _ = app.poll_async_work();
        app.close_workspace_scope(second, crate::resource::WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(managed_subscription_counts(&app), (0, 0));
        assert_eq!(app.extension_restart_reason(), None);
    }

    #[test]
    fn scoped_subscription_callback_panic_names_the_exact_child_and_scope() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0343);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0344);
        let sender = Rc::new(RefCell::new(None));
        let sender_by_factory = Rc::clone(&sender);
        let mut builder = Extension::builder(
            extension,
            "managed-scoped-subscription-callback-panic",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "panicking scoped Subscription",
                move || {
                    let (created_sender, source) = byte_channel();
                    *sender_by_factory.borrow_mut() = Some(created_sender);
                    Ok((source, |_event| -> Result<(), ExtensionFailure> {
                        panic!("scoped Subscription callback panic")
                    }))
                },
            ))
            .unwrap();
        let spawner = RetainedSpawner::default();
        let mut app =
            Application::new_with_execution_ports(Arc::new(TestDispatcher), Arc::new(spawner));
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3430),
                "panicking scoped Subscription",
            )
            .unwrap();
        let child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];
        sender
            .borrow()
            .as_ref()
            .expect("the scoped source activates after publication")
            .try_send(vec![1])
            .unwrap();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.poll_async_work();
        }));
        let diagnostics = app.source_failure_diagnostics();
        let diagnostic = diagnostics
            .live()
            .last()
            .expect("the panicking scoped callback remains fenced with one diagnostic");

        assert!(panic.is_err());
        assert!(matches!(
            app.restart_reason(),
            Some(crate::RuntimeRestartReason::SubscriptionCallbackPanicked {
                owner,
                ..
            }) if owner == child
        ));
        assert_eq!(diagnostic.origin().owner(), child);
        assert_eq!(
            diagnostic.failure().phase(),
            crate::subscription::source::SourceFailurePhase::Callback
        );
        assert!(matches!(
            diagnostic.target(),
            crate::subscription::source::SourceFailureTarget::Extension {
                extension: failed,
                local_key,
                scope: Some(failed_scope),
                ..
            } if *failed == extension && *local_key == factory && *failed_scope == scope
        ));
        assert!(!app.user_dispatch_open());
    }

    #[test]
    fn scoped_subscription_uninstall_waits_for_every_child_unregister_acknowledgement() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0351);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0352);
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3510),
                "first uninstall-scoped Subscription",
            )
            .unwrap();
        let _ = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3520),
                "second uninstall-scoped Subscription",
            )
            .unwrap();
        let mut builder = Extension::builder(
            extension,
            "managed-scoped-subscription-uninstall",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        builder
            .each_workspace_subscription(factory)
            .unwrap()
            .bind(scoped_subscription::listen(
                "uninstall-scoped Subscription",
                || {
                    let (_sender, source) = byte_channel();
                    Ok((source, |_event| Ok(())))
                },
            ))
            .unwrap();
        let _ = app.install_extension(builder.finish().unwrap()).unwrap();
        assert_eq!(spawner.driver_count(), 2);
        assert_eq!(managed_subscription_counts(&app), (2, 2));

        let mut uninstall = app.begin_uninstall_extension(extension).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut uninstall),
            Poll::Pending
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(()), Poll::Ready(())]);
        assert!(app.poll_async_work().made_progress());
        let removed = match app.poll_extension_transaction(&mut uninstall) {
            Poll::Ready(Ok(commit)) => commit,
            _ => {
                panic!("scoped Subscription uninstall did not complete after both acknowledgements")
            }
        };

        assert_eq!(removed.removed(), [extension]);
        assert_eq!(spawner.driver_count(), 0);
        assert_eq!(managed_subscription_counts(&app), (0, 0));
        assert_eq!(app.runtime().scope_factories.borrow().entry_count(), 0);
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
    }

    #[test]
    fn scoped_subscription_replacement_retires_old_children_before_activating_the_new_generation() {
        let extension = ExtensionId::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0361);
        let factory = LocalContributionKey::from_u128(0x0a71_30a0_0000_0000_0000_0000_0000_0362);
        let build = |version: u16| {
            let mut builder = Extension::builder(
                extension,
                "managed-scoped-subscription-replacement",
                ExtensionVersion::new(1, version, 0),
            )
            .unwrap();
            builder
                .replacement_policy(ExtensionBuilderReplacementPolicy::Reset)
                .unwrap();
            builder
                .each_workspace_subscription(factory)
                .unwrap()
                .bind(scoped_subscription::listen(
                    "replaceable scoped Subscription",
                    || {
                        let (_sender, source) = byte_channel();
                        Ok((source, |_event| Ok(())))
                    },
                ))
                .unwrap();
            builder.finish().unwrap()
        };
        let spawner = RetainedSpawner::default();
        let mut app = Application::new_with_execution_ports(
            Arc::new(TestDispatcher),
            Arc::new(spawner.clone()),
        );
        let scope = app
            .create_workspace_scope(
                crate::resource::ScopeKey::from_u128(0x3610),
                "replaceable scoped Subscription",
            )
            .unwrap();
        let _ = app.install_extension(build(0)).unwrap();
        let old_child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];
        assert_eq!(spawner.driver_count(), 1);

        let mut replacement = app.begin_replace_extension(build(1)).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut replacement),
            Poll::Pending
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert!(app.poll_async_work().made_progress());
        let change = match app.poll_extension_transaction(&mut replacement) {
            Poll::Ready(Ok(change)) => change,
            _ => panic!(
                "scoped Subscription replacement did not continue after old unregister acknowledgement"
            ),
        };
        let new_child = app
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)
            .unwrap()[0];

        assert_eq!(change.replaced(), [extension]);
        assert_ne!(new_child, old_child);
        assert!(matches!(
            app.owner_state(old_child),
            Err(crate::owner::OwnerError::Stale { owner }) if owner == old_child
        ));
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(managed_subscription_counts(&app), (1, 1));
        assert_eq!(app.extension_restart_reason(), None);
        assert!(app.user_dispatch_open());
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
