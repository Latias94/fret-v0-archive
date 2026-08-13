use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::application::{Application, PanicPayload};
use crate::census::TransferableCodeCarrier;
use crate::owner::CodeOrigin;
use crate::resource::{Resource, ResourceError, ResourceProviderAuthority};
use crate::subscription::source::Source;

use super::{
    Extension, ExtensionActivationCx, ExtensionActivationError, ExtensionContributionKind,
    ExtensionId, ExtensionManifest, ExtensionManifestError, ExtensionRegistrar,
    ExtensionScopeTarget, ExtensionStageError, ExtensionVersion, LocalContributionKey,
    RejectedResourceContribution,
};

/// Capability marker for one root-session Subscription declaration.
pub enum SubscriptionSlot {}

/// A move-only declaration receipt bound to one exact Extension builder.
///
/// The receipt carries no live runtime authority. Activating it only stores an inert recipe in the
/// originating builder; the runtime creates and consumes an exact-generation activation proof only
/// after commit.
#[must_use = "bind the declared Extension capability to one activation recipe"]
pub struct DeclaredSlot<K> {
    extension: ExtensionId,
    local_key: LocalContributionKey,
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
/// This first authoring slice permits only provider-bound App Resource access. Task, Handler,
/// child-scope, ExtensionPoint, host, and publication capabilities remain unavailable until their
/// own typed session contracts land.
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
            Some(ExtensionContributionKind::Subscription) => {}
            Some(kind) => {
                builder.pending.insert(self.local_key, kind);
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
            .insert(local_key, ExtensionContributionKind::Subscription);
        Ok(DeclaredSlot {
            extension: self.extension,
            local_key,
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
    pending: BTreeMap<LocalContributionKey, ExtensionContributionKind>,
    steps: VecDeque<Box<dyn ManagedActivationStep>>,
    finished: bool,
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
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Arc, Mutex};

    use fret_core::AppWindowId;

    use crate::ExecCapabilities;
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

    struct LateFailingSource;

    struct LatePanickingSource;

    struct PanicOnDrop;

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("managed activation callback drop panic");
        }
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
