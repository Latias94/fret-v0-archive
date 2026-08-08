use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::RuntimeInner;
use crate::entity::{Entity, EntityId, EntityRenderPin, ViewRenderEntityReadAdmission};
use crate::resource::{Resource, ResourceDependency, ResourceError, ScopeId};
use crate::task::dispose_panic_payload;

use super::transaction::{WindowPublicationAdmission, WindowPublicationCleanupBarrier};
use super::{RenderAttemptId, WindowPublicationError, WindowPublicationId};

/// One in-progress placement render. Observations remain private until sealing.
#[doc(hidden)]
pub struct ViewRenderAttempt {
    pub(super) runtime: Weak<RuntimeInner>,
    pub(super) publication: WindowPublicationId,
    pub(super) window: ScopeId,
    pub(super) id: RenderAttemptId,
    pub(super) owner: EntityId,
    pub(super) owner_revision: u64,
    pub(super) scope_stamp: u64,
    pub(super) resource_dependencies: Vec<ResourceDependency>,
    pub(super) entity_dependencies: Vec<(EntityId, u64)>,
    pub(super) pins: RenderPinBatch,
    pub(super) handler_site_sequence: Rc<Cell<u32>>,
    pub(super) admission: WindowPublicationAdmission,
    pub(super) cleanup_barrier: WindowPublicationCleanupBarrier,
}

impl ViewRenderAttempt {
    pub const fn id(&self) -> RenderAttemptId {
        self.id
    }

    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, WindowPublicationError> {
        let runtime = self.runtime()?;
        match runtime.read_resource_for_view(
            &self.admission,
            self.publication,
            self.id,
            self.window,
            resource,
            read,
        ) {
            Ok((dependency, value)) => {
                runtime.clear_unsatisfied_resource_interest(
                    self.publication,
                    self.id,
                    resource.id(),
                );
                self.track_resource_dependency(dependency);
                Ok(value)
            }
            Err(WindowPublicationError::Resource(error @ ResourceError::Missing { .. })) => {
                runtime.record_unsatisfied_resource_interest(
                    self.publication,
                    self.id,
                    self.window,
                    resource.id(),
                    self.scope_stamp,
                );
                Err(error.into())
            }
            Err(error) => Err(error),
        }
    }

    pub fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, WindowPublicationError> {
        let runtime = self.runtime()?;
        let (dependency, value) = runtime.read_optional_resource_for_view(
            &self.admission,
            self.publication,
            self.id,
            self.window,
            resource,
            read,
        )?;
        runtime.clear_unsatisfied_resource_interest(self.publication, self.id, resource.id());
        self.track_resource_dependency(dependency);
        Ok(value)
    }

    pub fn read_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, WindowPublicationError> {
        let runtime = self.runtime()?;
        entity.validate_runtime_affinity(&runtime)?;
        if entity.id() == self.owner {
            return Err(WindowPublicationError::SelfDependency {
                placement: self.id.placement,
            });
        }
        self.cleanup_barrier.require_open(self.publication)?;
        runtime.validate_view_render_attempt_admission(
            &self.admission,
            self.window,
            self.publication,
            self.id,
        )?;
        let revision = runtime.entity_revision(entity.id())?;
        let existing = self
            .entity_dependencies
            .iter()
            .position(|(current, _)| *current == entity.id());
        if existing.is_none() {
            self.entity_dependencies.reserve(1);
            self.pins.reserve_sources(1);
            let pin = runtime.pin_entity_for_render(entity.id())?;
            self.pins.push_source(pin);
        }
        let result = runtime.read_entity_for_view_render(
            ViewRenderEntityReadAdmission::new(
                &self.admission,
                self.window,
                self.publication,
                self.id,
            ),
            entity.id(),
            "View render Entity read",
            read,
        )?;
        if let Some(index) = existing {
            self.entity_dependencies[index].1 = revision;
        } else {
            self.entity_dependencies.push((entity.id(), revision));
        }
        Ok(result)
    }

    /// Create a one-shot reader for the Entity that owns this render attempt.
    ///
    /// The reader carries the exact publication admission so the UI layer can invoke `View::render`
    /// while ordinary user dispatch is closed for Extension reconstruction. It is distinct from
    /// `read_entity`: the owner revision and render pin were recorded when the attempt began, so the
    /// owner must not also become a source dependency.
    #[doc(hidden)]
    pub fn owner_reader(&self) -> ViewRenderOwnerReader {
        ViewRenderOwnerReader {
            runtime: self.runtime.clone(),
            publication: self.publication,
            window: self.window,
            attempt: self.id,
            owner: self.owner,
            admission: self.admission.clone(),
            cleanup_barrier: self.cleanup_barrier.clone(),
        }
    }

    pub fn seal(self) -> SealedViewRenderAttempt {
        SealedViewRenderAttempt {
            publication: self.publication,
            window: self.window,
            id: self.id,
            owner: self.owner,
            owner_revision: self.owner_revision,
            scope_stamp: self.scope_stamp,
            resource_dependencies: self.resource_dependencies,
            entity_dependencies: self.entity_dependencies,
            pins: self.pins,
            admission: self.admission,
            cleanup_barrier: self.cleanup_barrier,
        }
    }

    fn runtime(&self) -> Result<Rc<RuntimeInner>, WindowPublicationError> {
        self.runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.publication,
            })
    }

    fn track_resource_dependency(&mut self, dependency: ResourceDependency) {
        self.resource_dependencies.retain(|current| {
            current.request_scope() != dependency.request_scope()
                || current.resource_id() != dependency.resource_id()
        });
        self.resource_dependencies.push(dependency);
    }
}

/// One-shot exact admission for reading the Entity that owns a View render attempt.
#[doc(hidden)]
#[must_use = "read the render owner or discard the exact admission"]
pub struct ViewRenderOwnerReader {
    runtime: Weak<RuntimeInner>,
    publication: WindowPublicationId,
    window: ScopeId,
    attempt: RenderAttemptId,
    owner: EntityId,
    admission: WindowPublicationAdmission,
    cleanup_barrier: WindowPublicationCleanupBarrier,
}

impl ViewRenderOwnerReader {
    #[doc(hidden)]
    pub fn read<T: 'static, R>(
        self,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, WindowPublicationError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(WindowPublicationError::StalePublication {
                publication: self.publication,
            })?;
        self.cleanup_barrier.require_open(self.publication)?;
        runtime.read_entity_for_view_render(
            ViewRenderEntityReadAdmission::new(
                &self.admission,
                self.window,
                self.publication,
                self.attempt,
            ),
            self.owner,
            "View render owner Entity read",
            read,
        )
    }
}

impl std::fmt::Debug for ViewRenderOwnerReader {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ViewRenderOwnerReader")
            .field("publication", &self.publication)
            .field("attempt", &self.attempt)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ViewRenderAttempt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ViewRenderAttempt")
            .field("publication", &self.publication)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A code-free observation product ready for publication validation.
#[derive(Debug)]
#[doc(hidden)]
pub struct SealedViewRenderAttempt {
    pub(super) publication: WindowPublicationId,
    pub(super) window: ScopeId,
    pub(super) id: RenderAttemptId,
    pub(super) owner: EntityId,
    pub(super) owner_revision: u64,
    pub(super) scope_stamp: u64,
    pub(super) resource_dependencies: Vec<ResourceDependency>,
    pub(super) entity_dependencies: Vec<(EntityId, u64)>,
    pub(super) pins: RenderPinBatch,
    pub(super) admission: WindowPublicationAdmission,
    pub(super) cleanup_barrier: WindowPublicationCleanupBarrier,
}

pub(super) struct RenderPinBatch {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    owner: Option<EntityRenderPin>,
    sources: Vec<EntityRenderPin>,
}

impl RenderPinBatch {
    pub(super) fn new(
        runtime: Weak<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        owner: EntityRenderPin,
    ) -> Self {
        Self {
            runtime,
            window,
            publication,
            owner: Some(owner),
            sources: Vec::new(),
        }
    }

    pub(super) fn reserve_sources(&mut self, additional: usize) {
        self.sources.reserve(additional);
    }

    pub(super) fn push_source(&mut self, source: EntityRenderPin) {
        self.sources.push(source);
    }
}

impl std::fmt::Debug for RenderPinBatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RenderPinBatch")
            .field("window", &self.window)
            .field("publication", &self.publication)
            .field("source_count", &self.sources.len())
            .finish_non_exhaustive()
    }
}

impl Drop for RenderPinBatch {
    fn drop(&mut self) {
        let mut panicked = false;
        while let Some(source) = self.sources.pop() {
            panicked |= release_render_pin(source);
        }
        if let Some(owner) = self.owner.take() {
            panicked |= release_render_pin(owner);
        }
        if panicked && let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationPinReleasePanicked {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
    }
}

type PreparedAttemptPins = Vec<RenderPinBatch>;

pub(super) struct PreparedPinBatch {
    _pins: PreparedAttemptPins,
}

impl PreparedPinBatch {
    pub(super) fn new(pins: PreparedAttemptPins) -> Self {
        Self { _pins: pins }
    }
}

fn release_render_pin(pin: EntityRenderPin) -> bool {
    match catch_unwind(AssertUnwindSafe(|| drop(pin))) {
        Ok(()) => false,
        Err(panic) => {
            let _ = dispose_panic_payload(panic);
            true
        }
    }
}
