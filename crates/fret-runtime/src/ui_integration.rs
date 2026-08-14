//! Internal sibling runtime/UI integration hooks.
//!
//! Rust visibility ends at a crate boundary. This module is deliberately hidden from normal
//! rustdoc and never re-exported by a facade or prelude. These hooks let `fret-ui` complete counted
//! frame carriers and construct transitional handler contexts without widening the ordinary
//! authoring surface.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::rc::{Rc, Weak};

use crate::Application;
use crate::application::RuntimeInner;
use crate::census::FrameCodeCarrier;
use crate::entity::{Entity, EntityError, UpdateCx};
use crate::handler::HandlerCx;
use crate::owner::CodeOrigin;
use crate::resource::{Resource, ResourceError, ScopeError, ScopeId, ScopeKind};
use crate::restart::RuntimeRestartReason;
use crate::subscription::SubscriptionError;
use crate::task::TaskError;
use crate::window_publication::{
    WindowHandlerBinding, WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
};

#[derive(Debug)]
struct HandlerInvocationScope<'a> {
    scope: ScopeId,
    origin: CodeOrigin,
    recovery: Option<HandlerRuntimeFailureReporter>,
    _invocation: PhantomData<&'a mut ()>,
}

/// Opaque narrow authority for one admitted stateless Window handler invocation.
///
/// The runtime constructs this context from an executing [`HandlerCx`]. It deliberately exposes
/// only captured-Entity reads/updates and admitted scoped-Resource reads; sibling UI code cannot
/// recover the underlying [`Application`], raw scope, origin, dispatcher, or registration APIs.
#[doc(hidden)]
pub struct HandlerInvocationContext<'a> {
    app: &'a mut Application,
    scope: HandlerInvocationScope<'a>,
}

/// Opaque proof that one typed UI request batch still belongs to a current Window handler.
#[doc(hidden)]
pub struct HandlerRequestAdmission {
    recovery: Rc<HandlerRuntimeFailureState>,
}

/// Recovery-grade failure recorded by an actual operation in one admitted handler invocation.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandlerRuntimeFailure {
    Entity(EntityError),
    Resource(ResourceError),
    Task(TaskError),
    Subscription(SubscriptionError),
}

struct HandlerRuntimeFailureState {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    binding: WindowHandlerBinding,
    invocation_claimed: Cell<bool>,
    failure: RefCell<Option<HandlerRuntimeFailure>>,
}

/// Opaque authority to record a recovery-grade failure against one admitted Window handler.
///
/// The runtime issues this value only after validating the exact current binding. Sibling UI code
/// may carry it through one callback, but cannot construct or retarget its Window/publication
/// coordinates.
#[derive(Clone)]
pub(crate) struct HandlerRuntimeFailureReporter {
    recovery: Rc<HandlerRuntimeFailureState>,
}

impl HandlerRequestAdmission {
    pub fn publication_id(&self) -> WindowPublicationId {
        self.recovery.publication
    }

    pub fn runtime_failure(&self) -> Option<HandlerRuntimeFailure> {
        self.recovery.failure.borrow().clone()
    }

    pub(crate) fn claim_reporter_for(
        &mut self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        binding: WindowHandlerBinding,
    ) -> Option<HandlerRuntimeFailureReporter> {
        let admitted_runtime = self.recovery.runtime.upgrade()?;
        if !Rc::ptr_eq(&admitted_runtime, runtime)
            || self.recovery.window != window
            || self.recovery.binding != binding
            || self.recovery.invocation_claimed.replace(true)
        {
            return None;
        }
        Some(HandlerRuntimeFailureReporter {
            recovery: Rc::clone(&self.recovery),
        })
    }
}

impl std::fmt::Debug for HandlerRuntimeFailureReporter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HandlerRuntimeFailureReporter")
            .field("window", &self.recovery.window)
            .field("publication", &self.recovery.publication)
            .finish_non_exhaustive()
    }
}

impl HandlerRuntimeFailureReporter {
    pub(crate) fn report_entity_error(&self, error: &EntityError) {
        if entity_error_requires_runtime_recovery(error) {
            self.record(HandlerRuntimeFailure::Entity(error.clone()));
        }
    }

    pub(crate) fn report_resource_error(&self, error: &ResourceError) {
        if resource_error_requires_runtime_recovery(error) {
            self.record(HandlerRuntimeFailure::Resource(error.clone()));
        }
    }

    pub(crate) fn report_task_error(&self, error: &TaskError, recovery_started: bool) {
        if recovery_started || task_error_requires_runtime_recovery(error) {
            self.record(HandlerRuntimeFailure::Task(error.clone()));
        }
    }

    pub(crate) fn report_subscription_error(
        &self,
        error: &SubscriptionError,
        recovery_started: bool,
    ) {
        if recovery_started || subscription_error_requires_runtime_recovery(error) {
            self.record(HandlerRuntimeFailure::Subscription(error.clone()));
        }
    }

    fn record(&self, failure: HandlerRuntimeFailure) {
        let is_first = {
            let mut recorded = self.recovery.failure.borrow_mut();
            if recorded.is_some() {
                false
            } else {
                *recorded = Some(failure);
                true
            }
        };
        if !is_first {
            return;
        }
        if let Some(runtime) = self.recovery.runtime.upgrade() {
            runtime.request_restart(RuntimeRestartReason::UiActionRuntimeFailed {
                window: self.recovery.window,
                publication: self.recovery.publication,
            });
        }
    }
}

impl HandlerInvocationScope<'_> {
    fn new(
        scope: ScopeId,
        origin: CodeOrigin,
        recovery: Option<HandlerRuntimeFailureReporter>,
    ) -> Self {
        Self {
            scope,
            origin,
            recovery,
            _invocation: PhantomData,
        }
    }

    fn report_entity_error(&self, error: &EntityError) {
        if let Some(recovery) = &self.recovery {
            recovery.report_entity_error(error);
        }
    }

    fn report_resource_error(&self, error: &ResourceError) {
        if let Some(recovery) = &self.recovery {
            recovery.report_resource_error(error);
        }
    }
}

impl HandlerInvocationContext<'_> {
    /// Read one explicitly captured Entity through the admitted handler invocation.
    pub fn read_entity<T: Any, R>(
        &self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        read_entity_in_handler_scope(self.app, &self.scope, entity, read)
    }

    /// Update one explicitly captured Entity through the admitted handler invocation.
    pub fn update_entity<T: Any, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        update_entity_in_handler_scope(self.app, &self.scope, entity, update)
    }

    /// Read one required Resource through the admitted Window scope chain.
    pub fn read_resource<T: 'static, R>(
        &self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        read_resource_in_handler_scope(self.app, &self.scope, resource, read)
    }

    /// Read one optional Resource through the admitted Window scope chain.
    pub fn read_optional_resource<T: 'static, R>(
        &self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ResourceError> {
        read_optional_resource_in_handler_scope(self.app, &self.scope, resource, read)
    }
}

fn entity_error_requires_runtime_recovery(error: &EntityError) -> bool {
    matches!(
        error,
        EntityError::Runtime(_)
            | EntityError::RevisionOverflow { .. }
            | EntityError::RenderPinOverflow { .. }
            | EntityError::InvalidInvocationScope
            | EntityError::Owner(_)
    )
}

fn resource_error_requires_runtime_recovery(error: &ResourceError) -> bool {
    matches!(
        error,
        ResourceError::Runtime(_)
            | ResourceError::Scope(
                ScopeError::Runtime(_)
                    | ScopeError::Owner(_)
                    | ScopeError::Foreign { .. }
                    | ScopeError::Stale { .. }
                    | ScopeError::Closing { .. }
                    | ScopeError::KindMismatch { .. }
                    | ScopeError::ResolutionStampOverflow { .. }
                    | ScopeError::WindowAttachmentChanged { .. }
            )
            | ResourceError::Owner(_)
            | ResourceError::PoisonedSlot { .. }
            | ResourceError::RevisionOverflow { .. }
    )
}

fn task_error_requires_runtime_recovery(error: &TaskError) -> bool {
    match error {
        TaskError::Runtime(_)
        | TaskError::Owner(_)
        | TaskError::Panicked { .. }
        | TaskError::DriverFailed { .. } => true,
        TaskError::Entity(error) => entity_error_requires_runtime_recovery(error),
        TaskError::WrongApplication
        | TaskError::Stale { .. }
        | TaskError::TypeMismatch { .. }
        | TaskError::NotReady { .. }
        | TaskError::Cancelled { .. }
        | TaskError::MissingOutput { .. }
        | TaskError::ManagedCompletion { .. }
        | TaskError::UnmanagedCompletion { .. }
        | TaskError::ExecutionUnavailable
        | TaskError::CompletionCapacity { .. }
        | TaskError::ExecutionRejected { .. }
        | TaskError::ExtensionCapabilityRequired => false,
    }
}

fn subscription_error_requires_runtime_recovery(error: &SubscriptionError) -> bool {
    match error {
        SubscriptionError::Runtime(_) | SubscriptionError::Owner(_) => true,
        SubscriptionError::Entity(error) => entity_error_requires_runtime_recovery(error),
        SubscriptionError::ExecutionUnavailable
        | SubscriptionError::ExecutionRejected { .. }
        | SubscriptionError::SourceCapacity { .. }
        | SubscriptionError::Activation(_)
        | SubscriptionError::WrongApplication
        | SubscriptionError::Stale { .. }
        | SubscriptionError::ExtensionCapabilityRequired
        | SubscriptionError::ManagedCapabilityRequired => false,
    }
}

fn validate_handler_scope(
    app: &Application,
    scope: &HandlerInvocationScope<'_>,
) -> Result<(), EntityError> {
    if app.scope_kind(scope.scope) != Ok(ScopeKind::Window)
        || app.ensure_scope_open(scope.scope).is_err()
        || app.validate_origin_for_activation(scope.origin).is_err()
    {
        Err(EntityError::InvalidInvocationScope)
    } else {
        Ok(())
    }
}

/// Destroys a sibling-UI frame carrier under runtime accounting.
#[doc(hidden)]
pub fn finish_frame_carrier<T>(carrier: FrameCodeCarrier<T>) {
    let _ = carrier.finish();
}

/// Destroys a sibling-UI frame carrier without entering the owner reaper.
///
/// A caller uses this only after recording a caught primary panic. The next explicit safe
/// boundary, outer frame scope, or runtime shutdown owns the deferred reaper checkpoint.
#[doc(hidden)]
pub fn finish_frame_carrier_without_reap<T>(carrier: FrameCodeCarrier<T>) {
    let _ = carrier.finish_without_reap();
}

/// Records the primary fault for a caught placement-local UI panic before cleanup begins.
#[doc(hidden)]
pub fn request_ui_placement_work_restart(app: &Application) {
    app.request_ui_placement_work_restart();
}

/// Reads an Entity using the exact scope admitted for a stateless Window handler.
fn read_entity_in_handler_scope<T: Any, R>(
    app: &Application,
    scope: &HandlerInvocationScope<'_>,
    entity: &Entity<T>,
    read: impl FnOnce(&T) -> R,
) -> Result<R, EntityError> {
    let result = (|| {
        validate_handler_scope(app, scope)?;
        entity.read(app, read)
    })();
    if let Err(error) = &result {
        scope.report_entity_error(error);
    }
    result
}

/// Updates an Entity using the exact scope admitted for a stateless Window handler.
fn update_entity_in_handler_scope<T: Any, R>(
    app: &mut Application,
    scope: &HandlerInvocationScope<'_>,
    entity: &Entity<T>,
    update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
) -> Result<R, EntityError> {
    let result = (|| {
        validate_handler_scope(app, scope)?;
        entity.runtime_for(app)?;
        app.update_entity_by_id_from_origin_with_recovery(
            entity.id(),
            scope.origin,
            scope.scope,
            scope.recovery.clone(),
            "stateless handler entity update",
            update,
        )
    })();
    if let Err(error) = &result {
        scope.report_entity_error(error);
    }
    result
}

/// Reads one scoped Resource through the exact Window admission of a stateless handler.
fn read_resource_in_handler_scope<T: 'static, R>(
    app: &Application,
    scope: &HandlerInvocationScope<'_>,
    resource: Resource<T>,
    read: impl FnOnce(&T) -> R,
) -> Result<R, ResourceError> {
    let result = (|| {
        validate_handler_resource_scope(app, scope)?;
        app.read_resource(scope.scope, resource, read)
    })();
    if let Err(error) = &result {
        scope.report_resource_error(error);
    }
    result
}

/// Reads one optional scoped Resource through the exact Window admission of a stateless handler.
fn read_optional_resource_in_handler_scope<T: 'static, R>(
    app: &Application,
    scope: &HandlerInvocationScope<'_>,
    resource: Resource<T>,
    read: impl FnOnce(&T) -> R,
) -> Result<Option<R>, ResourceError> {
    let result = (|| {
        validate_handler_resource_scope(app, scope)?;
        app.read_optional_resource(scope.scope, resource, read)
    })();
    if let Err(error) = &result {
        scope.report_resource_error(error);
    }
    result
}

fn validate_handler_resource_scope(
    app: &Application,
    scope: &HandlerInvocationScope<'_>,
) -> Result<(), ResourceError> {
    let actual = app.scope_kind(scope.scope)?;
    if actual != ScopeKind::Window {
        return Err(ScopeError::KindMismatch {
            scope: scope.scope,
            expected: ScopeKind::Window,
            actual,
        }
        .into());
    }
    app.ensure_scope_open(scope.scope)?;
    app.validate_origin_for_activation(scope.origin)?;
    Ok(())
}

/// Runs sibling-UI stateless context construction with narrow exact-invocation authority.
#[doc(hidden)]
pub fn with_handler_invocation_context<'a, R>(
    cx: &'a mut HandlerCx<'_>,
    callback: impl FnOnce(HandlerInvocationContext<'a>) -> R,
) -> R {
    let scope = HandlerInvocationScope::new(
        cx.invocation_scope(),
        cx.invocation_origin(),
        cx.invocation_recovery_reporter(),
    );
    callback(HandlerInvocationContext {
        app: &mut *cx.app,
        scope,
    })
}

/// Admits one typed UI invocation and its pending request batch against the current handler.
#[doc(hidden)]
pub fn validate_handler_request_admission(
    app: &Application,
    binding: WindowHandlerBinding,
    expected_kind: WindowHandlerKindId,
) -> Result<HandlerRequestAdmission, WindowPublicationError> {
    let window = app.validate_current_window_handler_for_ui_requests(binding, expected_kind)?;
    Ok(HandlerRequestAdmission {
        recovery: Rc::new(HandlerRuntimeFailureState {
            runtime: Rc::downgrade(app.runtime()),
            window,
            publication: binding.publication_id(),
            binding,
            invocation_claimed: Cell::new(false),
            failure: RefCell::new(None),
        }),
    })
}

/// Records the exact recovery reason when an accepted semantic request batch cannot finish.
#[doc(hidden)]
pub fn request_handler_request_drain_restart(
    app: &Application,
    admission: &HandlerRequestAdmission,
) {
    app.runtime()
        .request_restart(RuntimeRestartReason::UiActionRequestDrainFailed {
            window: admission.recovery.window,
            publication: admission.recovery.publication,
        });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use crate::handler::{HandlerCategory, HandlerProtocolId};
    use crate::owner::OwnerKind;
    use crate::resource::ScopeKey;

    use super::*;

    #[test]
    fn handler_scope_rejects_a_foreign_application_before_entity_update() {
        let mut first = Application::new();
        let first_scope = first
            .create_window_scope(ScopeKey::from_u128(0x3410_0001), "first", None)
            .unwrap();
        let scope = HandlerInvocationScope::new(first_scope, first.origin(), None);

        let mut second = Application::new();
        let entity = second.new_entity(0_u32).unwrap();
        let invoked = Cell::new(false);

        let error = update_entity_in_handler_scope(&mut second, &scope, &entity, |value, _| {
            invoked.set(true);
            *value += 1;
        })
        .unwrap_err();

        assert_eq!(error, EntityError::InvalidInvocationScope);
        assert!(!invoked.get());
        assert_eq!(entity.read(&second, |value| *value).unwrap(), 0);
    }

    #[test]
    fn handler_scope_preserves_the_executing_extension_lifetime_domain() {
        let mut app = Application::new();
        let root = app.owner();
        let extension = app
            .create_owner_internal(OwnerKind::Extension, Some(root))
            .unwrap();
        let extension_origin = app.owner_origin(extension).unwrap();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x3410_0002), "window", None)
            .unwrap();
        let scope = HandlerInvocationScope::new(window, extension_origin, None);
        let target = app.new_entity(()).unwrap();

        let child = update_entity_in_handler_scope(&mut app, &scope, &target, |_, cx| {
            cx.try_new_entity(7_u32)
        })
        .unwrap()
        .unwrap();
        let child_origin = app.entity_origin(child.id()).unwrap();

        assert_eq!(
            app.runtime()
                .nearest_extension_ancestor(child_origin.owner()),
            Ok(Some(extension))
        );
    }

    #[test]
    fn handler_recovery_reporter_is_runtime_bound_and_one_shot() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3410_0003),
                "handler recovery reporter",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let entity = app.new_entity(()).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let kind = WindowHandlerKindId::from_u128(0x3410_0004);
        let protocol = HandlerProtocolId::from_u128(0x3410_0005);
        let first = attempt.listener(|_: &mut (), _: (), _| ()).bind(
            kind,
            HandlerCategory::Event,
            protocol,
        );
        let second = attempt.listener(|_: &mut (), _: (), _| ()).bind(
            kind,
            HandlerCategory::Event,
            protocol,
        );
        let (first, second) = {
            let prepared = app
                .prepare_window_publication_with_handlers(
                    &authority,
                    draft,
                    vec![attempt.seal()],
                    vec![first, second],
                )
                .unwrap();
            (
                prepared.handler_bindings()[0].binding(),
                prepared.handler_bindings()[1].binding(),
            )
        };
        let publication = first.publication_id();
        let mut admission = HandlerRequestAdmission {
            recovery: Rc::new(HandlerRuntimeFailureState {
                runtime: Rc::downgrade(app.runtime()),
                window,
                publication,
                binding: first,
                invocation_claimed: Cell::new(false),
                failure: RefCell::new(None),
            }),
        };
        let foreign = Application::new();

        assert!(
            admission
                .claim_reporter_for(foreign.runtime(), window, first)
                .is_none()
        );
        assert!(
            admission
                .claim_reporter_for(app.runtime(), window, second)
                .is_none()
        );
        let reporter = admission
            .claim_reporter_for(app.runtime(), window, first)
            .expect("the exact binding may claim the invocation reporter once");
        assert!(
            admission
                .claim_reporter_for(app.runtime(), window, first)
                .is_none()
        );

        reporter.report_task_error(&TaskError::ExecutionUnavailable, false);
        assert_eq!(admission.runtime_failure(), None);
        assert_eq!(app.restart_reason(), None);

        reporter.report_subscription_error(&SubscriptionError::ExecutionUnavailable, true);
        assert_eq!(
            admission.runtime_failure(),
            Some(HandlerRuntimeFailure::Subscription(
                SubscriptionError::ExecutionUnavailable,
            ))
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiActionRuntimeFailed {
                window,
                publication,
            })
        );
    }
}
