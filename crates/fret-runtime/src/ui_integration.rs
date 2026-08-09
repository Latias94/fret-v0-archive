//! Internal sibling runtime/UI integration hooks.
//!
//! Rust visibility ends at a crate boundary. This module is deliberately hidden from normal
//! rustdoc and never re-exported by a facade or prelude. These hooks let `fret-ui` complete counted
//! frame carriers and construct transitional handler contexts without widening the ordinary
//! authoring surface.

use std::any::Any;
use std::marker::PhantomData;

use crate::Application;
use crate::TimerToken;
use crate::census::FrameCodeCarrier;
use crate::entity::{Entity, EntityError, UpdateCx};
use crate::handler::HandlerCx;
use crate::owner::CodeOrigin;
use crate::resource::{ScopeId, ScopeKind};
use fret_core::AppWindowId;

/// Opaque scope authority retained while a Window-root handler invokes a stateless component.
///
/// The token is intentionally not constructible outside the runtime. It lets sibling UI code
/// route an Entity update through the admitted Window or Workspace scope without exposing a raw
/// scope identifier to ordinary authors.
#[doc(hidden)]
#[derive(Debug, PartialEq, Eq)]
pub struct HandlerInvocationScope<'a> {
    scope: ScopeId,
    origin: CodeOrigin,
    _invocation: PhantomData<&'a mut ()>,
}

impl HandlerInvocationScope<'_> {
    fn new(scope: ScopeId, origin: CodeOrigin) -> Self {
        Self {
            scope,
            origin,
            _invocation: PhantomData,
        }
    }
}

/// One code-free mutation requested by a UI action handler against its admitted Window product.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerActionStateMutation {
    RecordTimerTarget {
        window: AppWindowId,
        token: TimerToken,
        target: u64,
    },
    ClearTimerTarget {
        window: AppWindowId,
        token: TimerToken,
    },
    RecordTransientEvent {
        window: AppWindowId,
        target: u64,
        key: u64,
    },
}

/// Stack-borrowed port supplied by the UI product that admitted a Window handler invocation.
#[doc(hidden)]
pub struct HandlerActionPort<'a> {
    apply: &'a mut dyn FnMut(&mut Application, HandlerActionStateMutation),
}

impl<'a> HandlerActionPort<'a> {
    pub fn new(apply: &'a mut dyn FnMut(&mut Application, HandlerActionStateMutation)) -> Self {
        Self { apply }
    }

    pub fn reborrow(&mut self) -> HandlerActionPort<'_> {
        HandlerActionPort {
            apply: &mut *self.apply,
        }
    }

    pub fn apply(&mut self, app: &mut Application, mutation: HandlerActionStateMutation) {
        (self.apply)(app, mutation);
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

/// Updates an Entity using the exact scope admitted for a stateless Window handler.
#[doc(hidden)]
pub fn update_entity_in_handler_scope<T: Any, R>(
    app: &mut Application,
    scope: &HandlerInvocationScope<'_>,
    entity: &Entity<T>,
    update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
) -> Result<R, EntityError> {
    if app.scope_kind(scope.scope) != Ok(ScopeKind::Window)
        || app.ensure_scope_open(scope.scope).is_err()
        || app.validate_origin_for_activation(scope.origin).is_err()
    {
        return Err(EntityError::InvalidInvocationScope);
    }
    entity.runtime_for(app)?;
    app.update_entity_by_id_from_origin(
        entity.id(),
        scope.origin,
        scope.scope,
        "stateless handler entity update",
        update,
    )
}

/// Runs sibling-UI action context construction with the exact admitted Window-product port.
#[doc(hidden)]
pub fn with_handler_application_and_action_port<'a, R>(
    cx: &'a mut HandlerCx<'_>,
    callback: impl FnOnce(&'a mut Application, HandlerActionPort<'a>, HandlerInvocationScope<'a>) -> R,
) -> R {
    let scope = HandlerInvocationScope::new(cx.invocation_scope(), cx.invocation_origin());
    let action_port = cx
        .action_port
        .as_mut()
        .expect("a Window-root action handler must be invoked with an admitted action port")
        .reborrow();
    callback(&mut *cx.app, action_port, scope)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use crate::owner::OwnerKind;
    use crate::resource::ScopeKey;

    use super::*;

    #[test]
    fn handler_scope_rejects_a_foreign_application_before_entity_update() {
        let mut first = Application::new();
        let first_scope = first
            .create_window_scope(ScopeKey::from_u128(0x3410_0001), "first", None)
            .unwrap();
        let scope = HandlerInvocationScope::new(first_scope, first.origin());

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
        let scope = HandlerInvocationScope::new(window, extension_origin);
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
}
