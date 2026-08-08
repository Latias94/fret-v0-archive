use fret_core::{AppWindowId, CursorIcon, Point, PointerId, Rect};
use fret_runtime::entity::{EntityError, WeakEntity};
use fret_runtime::resource::{ResourceError, ScopeId};
use fret_runtime::{
    ActionId, Application, CommandId, DragKindId, DragSession, Effect, Entity, Model, ModelId,
    ModelUpdateError, Resource, TimerToken, UpdateCx, WeakModel,
};
use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

mod command;
mod input_hooks;
mod interaction_hooks;
mod payload;
mod roving;
mod text_input;

pub use command::{CommandAvailabilityActionCx, OnCommand, OnCommandAvailability, OnTimer};
pub use input_hooks::{
    OnKeyDown, OnPinchGesture, OnPointerCancel, OnPointerDown, OnPointerMove, OnPointerUp, OnWheel,
};
pub use interaction_hooks::{
    OnAccessibilityNumericStep, OnAccessibilitySetNumericValue, OnActivate, OnActivateFocus,
    OnCloseFocusHandoff, OnExternalDrag, OnHoverChange, OnInternalDrag,
    OnLayerInteractionPointerMove, OnLayerInteractionRequest, OnOpenFocusHandoff,
    OnPressableClipboardWriteCompleted, OnPressablePointerDown, OnPressablePointerMove,
    OnPressablePointerUp, OnSelectableTextActivateSpan, SelectableTextSpanActivation,
};
pub use payload::{
    FocusHandoffRequestCx, InternalDragCx, KeyDownCx, LayerInteractionReason,
    LayerInteractionRequestCx, OutsidePressCx, PinchGestureCx, PointerCancelCx, PointerDownCx,
    PointerMoveCx, PointerUpCx, PressablePointerDownResult, PressablePointerUpResult, WheelCx,
};
pub use roving::{
    OnRovingActiveChange, OnRovingNavigate, OnRovingTypeahead, RovingNavigateCx,
    RovingNavigateResult, RovingTypeaheadCx,
};
pub use text_input::{
    OnTextInputRegionClipboardReadFailed, OnTextInputRegionClipboardReadText, OnTextInputRegionIme,
    OnTextInputRegionPlatformTextInputQuery,
    OnTextInputRegionPlatformTextInputReplaceAndMarkTextInRangeUtf16,
    OnTextInputRegionPlatformTextInputReplaceTextInRangeUtf16, OnTextInputRegionSetSelection,
    OnTextInputRegionTextInput, TextInputEditCx, TextInputQueryCx,
};

pub(crate) use command::{
    ActionRouteHooks, CommandActionHooks, CommandAvailabilityActionHooks,
    CommandAvailabilityInterest, TimerActionHooks,
};
pub(crate) use input_hooks::{KeyActionHooks, PointerActionHooks};
pub(crate) use interaction_hooks::{
    AccessibilityActionHooks, ExternalDragActionHooks, InternalDragActionHooks,
    LayerInteractionActionHooks, PressableActionHooks, PressableHoverActionHooks,
    SelectableTextActionHooks,
};
pub(crate) use roving::RovingActionHooks;
pub(crate) use text_input::{TextInputEditRequests, TextInputRegionActionHooks};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActionIdentity {
    window: AppWindowId,
    target: crate::GlobalElementId,
}

/// Why an element was activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivateReason {
    Pointer,
    Keyboard,
}

pub(crate) fn command_dispatch_is_enabled(
    app: &Application,
    window: AppWindowId,
    command: &CommandId,
) -> bool {
    app.global::<fret_runtime::WindowCommandEnabledService>()
        .is_none_or(|service| service.enabled(window, command) != Some(false))
}

pub(crate) fn record_command_dispatch_source_if_enabled(
    app: &mut Application,
    window: AppWindowId,
    command: &CommandId,
    source: fret_runtime::CommandDispatchSourceV1,
) -> bool {
    if !command_dispatch_is_enabled(app, window, command) {
        return false;
    }

    app.with_global_mut(
        fret_runtime::WindowPendingCommandDispatchSourceService::default,
        |service, app| {
            service.record(window, app.tick_id(), command.clone(), source);
        },
    );
    true
}

pub(crate) fn record_pending_command_dispatch_source_if_enabled(
    app: &mut Application,
    window: AppWindowId,
    target: crate::GlobalElementId,
    command: &CommandId,
    reason: ActivateReason,
    test_id: Option<Arc<str>>,
) -> bool {
    let kind = match reason {
        ActivateReason::Pointer => fret_runtime::CommandDispatchSourceKindV1::Pointer,
        ActivateReason::Keyboard => fret_runtime::CommandDispatchSourceKindV1::Keyboard,
    };
    let source = fret_runtime::CommandDispatchSourceV1 {
        kind,
        element: Some(target.0),
        test_id,
    };
    record_command_dispatch_source_if_enabled(app, window, command, source)
}

pub(crate) fn record_pending_action_payload_if_enabled(
    app: &mut Application,
    window: AppWindowId,
    action: &ActionId,
    payload: Box<dyn Any + Send + Sync>,
) -> bool {
    if !command_dispatch_is_enabled(app, window, action) {
        return false;
    }

    app.with_global_mut(
        fret_runtime::WindowPendingActionPayloadService::default,
        |service, app| {
            service.record(window, app.tick_id(), action.clone(), payload);
        },
    );
    true
}

struct NotifyRequest<'a> {
    requested: Option<&'a mut bool>,
    location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
}

impl NotifyRequest<'_> {
    #[track_caller]
    fn mark(&mut self) {
        mark_notify_requested(self.requested.as_deref_mut(), self.location.as_deref_mut());
    }
}

#[track_caller]
pub(crate) fn mark_notify_requested(
    requested: Option<&mut bool>,
    location: Option<&mut Option<crate::widget::UiSourceLocation>>,
) {
    if let Some(requested) = requested {
        *requested = true;
    }
    if let Some(location) = location
        && location.is_none()
    {
        let caller = std::panic::Location::caller();
        *location = Some(crate::widget::UiSourceLocation {
            file: caller.file(),
            line: caller.line(),
            column: caller.column(),
        });
    }
}

enum ActionStatePort<'a> {
    Phase(crate::window_phase::WindowUiPhase<'a>),
    Handler(fret_runtime::ui_integration::HandlerActionPort<'a>),
}

impl ActionStatePort<'_> {
    fn record_timer_target(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        token: TimerToken,
        target: crate::GlobalElementId,
    ) {
        match self {
            Self::Phase(phase) => {
                crate::elements::record_timer_target_in_phase(phase, app, window, token, target)
            }
            Self::Handler(port) => port.apply(
                app,
                fret_runtime::ui_integration::HandlerActionStateMutation::RecordTimerTarget {
                    window,
                    token,
                    target: target.0,
                },
            ),
        }
    }

    fn clear_timer_target(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        token: TimerToken,
    ) {
        match self {
            Self::Phase(phase) => {
                crate::elements::clear_timer_target_in_phase(phase, app, window, token);
            }
            Self::Handler(port) => port.apply(
                app,
                fret_runtime::ui_integration::HandlerActionStateMutation::ClearTimerTarget {
                    window,
                    token,
                },
            ),
        }
    }

    fn record_transient_event(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        key: u64,
    ) {
        match self {
            Self::Phase(phase) => phase.with_window_state(app, window, |state| {
                state.record_transient_event(target, key);
            }),
            Self::Handler(port) => port.apply(
                app,
                fret_runtime::ui_integration::HandlerActionStateMutation::RecordTransientEvent {
                    window,
                    target: target.0,
                    key,
                },
            ),
        }
    }
}

struct ActionRuntime<'a> {
    app: &'a mut Application,
    state: ActionStatePort<'a>,
    handler_scope: Option<fret_runtime::ui_integration::HandlerInvocationScope<'a>>,
    identity: ActionIdentity,
    source_test_id: Option<Arc<str>>,
    notify: NotifyRequest<'a>,
}

impl<'a> ActionRuntime<'a> {
    fn new(
        app: &'a mut Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self::new_in_phase(
            app,
            crate::window_phase::WindowUiPhase::legacy(Some(window)),
            window,
            target,
            source_test_id,
            notify_requested,
            notify_location,
        )
    }

    fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            app,
            state: ActionStatePort::Phase(phase),
            handler_scope: None,
            identity: ActionIdentity { window, target },
            source_test_id,
            notify: NotifyRequest {
                requested: notify_requested,
                location: notify_location,
            },
        }
    }

    fn new_with_handler_port(
        app: &'a mut Application,
        port: fret_runtime::ui_integration::HandlerActionPort<'a>,
        handler_scope: fret_runtime::ui_integration::HandlerInvocationScope<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            app,
            state: ActionStatePort::Handler(port),
            handler_scope: Some(handler_scope),
            identity: ActionIdentity { window, target },
            source_test_id,
            notify: NotifyRequest {
                requested: notify_requested,
                location: notify_location,
            },
        }
    }

    fn window(&self) -> AppWindowId {
        self.identity.window
    }

    fn target(&self) -> crate::GlobalElementId {
        self.identity.target
    }

    fn emit_effect(&mut self, effect: Effect) {
        match effect {
            Effect::SetTimer {
                window: Some(window),
                token,
                ..
            } if window == self.window() => {
                let target = self.target();
                self.state
                    .record_timer_target(self.app, window, token, target);
            }
            Effect::CancelTimer { token } => {
                let window = self.window();
                self.state.clear_timer_target(self.app, window, token);
            }
            _ => {}
        }
        self.app.push_effect(effect);
    }

    fn read_entity<T: Any, R>(
        &self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        entity.read(self.app, read)
    }

    fn read_weak_entity<T: Any, R>(
        &self,
        entity: &WeakEntity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, EntityError> {
        let Some(entity) = entity.upgrade() else {
            return Ok(None);
        };
        entity.read(self.app, read).map(Some)
    }

    fn update_entity<T: Any, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        if let Some(scope) = self.handler_scope.as_ref() {
            return fret_runtime::ui_integration::update_entity_in_handler_scope(
                self.app, scope, entity, update,
            );
        }
        entity.update(self.app, update)
    }

    fn update_weak_entity<T: Any, R>(
        &mut self,
        entity: &WeakEntity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<Option<R>, EntityError> {
        let Some(entity) = entity.upgrade() else {
            return Ok(None);
        };
        if let Some(scope) = self.handler_scope.as_ref() {
            return fret_runtime::ui_integration::update_entity_in_handler_scope(
                self.app, scope, &entity, update,
            )
            .map(Some);
        }
        entity.update(self.app, update).map(Some)
    }

    fn read_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        self.app.read_resource(scope, resource, read)
    }

    fn read_optional_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ResourceError> {
        self.app.read_optional_resource(scope, resource, read)
    }

    #[track_caller]
    fn notify(&mut self) {
        self.notify.mark();
    }

    fn request_redraw(&mut self) {
        self.app.request_redraw(self.window());
    }

    fn request_animation_frame(&mut self) {
        self.emit_effect(Effect::RequestAnimationFrame(self.window()));
    }

    fn set_timer(&mut self, after: Duration, repeat: Option<Duration>) -> TimerToken {
        let token = self.app.next_timer_token();
        self.emit_effect(Effect::SetTimer {
            window: Some(self.window()),
            token,
            after,
            repeat,
        });
        token
    }

    fn cancel_timer(&mut self, token: TimerToken) {
        self.emit_effect(Effect::CancelTimer { token });
    }

    fn write_clipboard_text(&mut self, text: impl Into<String>) -> fret_runtime::ClipboardToken {
        let token = self.app.next_clipboard_token();
        self.emit_effect(Effect::ClipboardWriteText {
            window: self.window(),
            token,
            text: text.into(),
        });
        token
    }

    fn read_clipboard_text(&mut self) -> fret_runtime::ClipboardToken {
        let token = self.app.next_clipboard_token();
        self.emit_effect(Effect::ClipboardReadText {
            window: self.window(),
            token,
        });
        token
    }

    fn open_url(&mut self, url: impl Into<String>, target: Option<String>, rel: Option<String>) {
        self.emit_effect(Effect::OpenUrl {
            url: url.into(),
            target,
            rel,
        });
    }

    fn dispatch_command(&mut self, command: CommandId, reason: ActivateReason) -> bool {
        if !self.record_pending_command_dispatch_source(&command, reason) {
            return false;
        }
        self.emit_effect(Effect::Command {
            window: Some(self.window()),
            command,
        });
        true
    }

    fn command_is_enabled(&self, command: &CommandId) -> bool {
        command_dispatch_is_enabled(self.app, self.window(), command)
    }

    fn record_pending_command_dispatch_source(
        &mut self,
        command: &CommandId,
        reason: ActivateReason,
    ) -> bool {
        record_pending_command_dispatch_source_if_enabled(
            self.app,
            self.window(),
            self.target(),
            command,
            reason,
            self.source_test_id.clone(),
        )
    }

    fn record_pending_action_payload(
        &mut self,
        action: &ActionId,
        payload: Box<dyn Any + Send + Sync>,
    ) -> bool {
        record_pending_action_payload_if_enabled(self.app, self.window(), action, payload)
    }

    fn consume_pending_action_payload(
        &mut self,
        action: &ActionId,
    ) -> Option<Box<dyn Any + Send + Sync>> {
        let window = self.window();
        self.app.with_global_mut(
            fret_runtime::WindowPendingActionPayloadService::default,
            |service, app| service.consume(window, app.tick_id(), action),
        )
    }

    fn record_transient_event(&mut self, key: u64) {
        let window = self.window();
        let target = self.target();
        self.state
            .record_transient_event(self.app, window, target, key);
    }

    fn record_transient_event_for(&mut self, target: crate::GlobalElementId, key: u64) {
        let window = self.window();
        self.state
            .record_transient_event(self.app, window, target, key);
    }

    fn set_router_command_availability(&mut self, can_back: bool, can_forward: bool) {
        let window = self.window();
        self.app.with_global_mut(
            fret_runtime::WindowCommandAvailabilityService::default,
            |service, _app| service.set_router_availability(window, can_back, can_forward),
        );
    }
}

/// Compatibility capability for typed model access during one mutable action invocation.
///
/// This is intentionally hidden from the ordinary authoring surface. It exists only while the
/// legacy `Model<T>`-backed facade is being retired, and it cannot expose the application or raw
/// model store that backs the captured handles.
#[doc(hidden)]
#[must_use]
pub struct ActionModelCx<'a> {
    app: &'a mut Application,
}

impl<'a> ActionModelCx<'a> {
    fn new(app: &'a mut Application) -> Self {
        Self { app }
    }

    pub fn read<T: Any, R>(
        &self,
        model: &Model<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.app.models().read(model, read)
    }

    pub fn update<T: Any, R>(
        &mut self,
        model: &Model<T>,
        update: impl FnOnce(&mut T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.app.models_mut().update(model, update)
    }

    /// Reads a live model without retaining a strong handle.
    pub fn read_by_id<T: Any, R>(
        &self,
        model: ModelId,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.app.models().read_by_id(model, read)
    }

    /// Updates a live model without retaining a strong handle.
    pub fn update_by_id<T: Any, R>(
        &mut self,
        model: ModelId,
        update: impl FnOnce(&mut T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.app.models_mut().update_by_id(model, update)
    }

    pub fn revision<T: Any>(&self, model: &Model<T>) -> Option<u64> {
        self.app.models().revision(model)
    }

    pub fn revision_by_id(&self, model: ModelId) -> Option<u64> {
        self.app.models().revision_by_id(model)
    }
}

/// Compatibility capability for typed model reads during a command-availability query.
///
/// Unlike [`ActionModelCx`], this capability has no mutation operation.
#[doc(hidden)]
#[must_use]
pub struct ActionModelReadCx<'a> {
    app: &'a Application,
}

impl<'a> ActionModelReadCx<'a> {
    fn new(app: &'a Application) -> Self {
        Self { app }
    }

    pub fn read<T: Any, R>(
        &self,
        model: &Model<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.app.models().read(model, read)
    }

    pub fn revision<T: Any>(&self, model: &Model<T>) -> Option<u64> {
        self.app.models().revision(model)
    }
}

macro_rules! impl_action_methods {
    ($context:ident, $($runtime:ident).+) => {
        impl $context<'_> {
            pub fn window(&self) -> AppWindowId {
                self.$($runtime).+.window()
            }

            pub fn target(&self) -> crate::GlobalElementId {
                self.$($runtime).+.target()
            }

            pub fn read_entity<T: Any, R>(
                &self,
                entity: &Entity<T>,
                read: impl FnOnce(&T) -> R,
            ) -> Result<R, EntityError> {
                self.$($runtime).+.read_entity(entity, read)
            }

            pub fn read_weak_entity<T: Any, R>(
                &self,
                entity: &WeakEntity<T>,
                read: impl FnOnce(&T) -> R,
            ) -> Result<Option<R>, EntityError> {
                self.$($runtime).+.read_weak_entity(entity, read)
            }

            pub fn update_entity<T: Any, R>(
                &mut self,
                entity: &Entity<T>,
                update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
            ) -> Result<R, EntityError> {
                self.$($runtime).+.update_entity(entity, update)
            }

            pub fn update_weak_entity<T: Any, R>(
                &mut self,
                entity: &WeakEntity<T>,
                update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
            ) -> Result<Option<R>, EntityError> {
                self.$($runtime).+.update_weak_entity(entity, update)
            }

            pub fn read_resource<T: 'static, R>(
                &self,
                scope: ScopeId,
                resource: Resource<T>,
                read: impl FnOnce(&T) -> R,
            ) -> Result<R, ResourceError> {
                self.$($runtime).+.read_resource(scope, resource, read)
            }

            pub fn read_optional_resource<T: 'static, R>(
                &self,
                scope: ScopeId,
                resource: Resource<T>,
                read: impl FnOnce(&T) -> R,
            ) -> Result<Option<R>, ResourceError> {
                self.$($runtime).+.read_optional_resource(scope, resource, read)
            }

            #[doc(hidden)]
            pub fn model_context(&mut self) -> ActionModelCx<'_> {
                ActionModelCx::new(self.$($runtime).+.app)
            }

            #[doc(hidden)]
            pub fn read_model<T: Any, R>(
                &self,
                model: &Model<T>,
                read: impl FnOnce(&T) -> R,
            ) -> Option<R> {
                self.$($runtime).+.app.models().read(model, read).ok()
            }

            #[doc(hidden)]
            pub fn read_weak_model<T: Any, R>(
                &self,
                model: &WeakModel<T>,
                read: impl FnOnce(&T) -> R,
            ) -> Option<R> {
                let model = model.upgrade()?;
                self.$($runtime).+.app.models().read(&model, read).ok()
            }

            #[doc(hidden)]
            pub fn update_model<T: Any, R>(
                &mut self,
                model: &Model<T>,
                update: impl FnOnce(&mut T) -> R,
            ) -> Option<R> {
                self.$($runtime).+.app.models_mut().update(model, update).ok()
            }

            #[doc(hidden)]
            pub fn update_weak_model<T: Any, R>(
                &mut self,
                model: &WeakModel<T>,
                update: impl FnOnce(&mut T) -> R,
            ) -> Option<R> {
                let model = model.upgrade()?;
                self.$($runtime).+.app.models_mut().update(&model, update).ok()
            }

            #[track_caller]
            pub fn notify(&mut self) {
                self.$($runtime).+.notify();
            }

            pub fn request_redraw(&mut self) {
                self.$($runtime).+.request_redraw();
            }

            pub fn request_animation_frame(&mut self) {
                self.$($runtime).+.request_animation_frame();
            }

            pub fn set_timer(&mut self, after: Duration, repeat: Option<Duration>) -> TimerToken {
                self.$($runtime).+.set_timer(after, repeat)
            }

            pub fn cancel_timer(&mut self, token: TimerToken) {
                self.$($runtime).+.cancel_timer(token);
            }

            pub fn write_clipboard_text(
                &mut self,
                text: impl Into<String>,
            ) -> fret_runtime::ClipboardToken {
                self.$($runtime).+.write_clipboard_text(text)
            }

            pub fn read_clipboard_text(&mut self) -> fret_runtime::ClipboardToken {
                self.$($runtime).+.read_clipboard_text()
            }

            pub fn open_url(
                &mut self,
                url: impl Into<String>,
                target: Option<String>,
                rel: Option<String>,
            ) {
                self.$($runtime).+.open_url(url, target, rel);
            }

            pub fn dispatch_command(&mut self, command: CommandId, reason: ActivateReason) -> bool {
                self.$($runtime).+.dispatch_command(command, reason)
            }

            pub fn command_is_enabled(&self, command: &CommandId) -> bool {
                self.$($runtime).+.command_is_enabled(command)
            }

            #[doc(hidden)]
            pub fn record_pending_command_dispatch_source(
                &mut self,
                command: &CommandId,
                reason: ActivateReason,
            ) -> bool {
                self.$($runtime).+
                    .record_pending_command_dispatch_source(command, reason)
            }

            #[doc(hidden)]
            pub fn record_pending_action_payload(
                &mut self,
                action: &ActionId,
                payload: Box<dyn Any + Send + Sync>,
            ) -> bool {
                self.$($runtime).+.record_pending_action_payload(action, payload)
            }

            #[doc(hidden)]
            pub fn consume_pending_action_payload(
                &mut self,
                action: &ActionId,
            ) -> Option<Box<dyn Any + Send + Sync>> {
                self.$($runtime).+.consume_pending_action_payload(action)
            }

            #[doc(hidden)]
            pub fn record_transient_event(&mut self, key: u64) {
                self.$($runtime).+.record_transient_event(key);
            }

            #[doc(hidden)]
            pub fn record_transient_event_for(
                &mut self,
                target: crate::GlobalElementId,
                key: u64,
            ) {
                self.$($runtime).+.record_transient_event_for(target, key);
            }

            #[doc(hidden)]
            pub fn set_router_command_availability(&mut self, can_back: bool, can_forward: bool) {
                self.$($runtime).+
                    .set_router_command_availability(can_back, can_forward);
            }
        }
    };
}

/// Capabilities available to a component-owned action handler.
pub struct ActionCx<'a> {
    runtime: ActionRuntime<'a>,
}

impl<'a> ActionCx<'a> {
    pub(crate) fn new(
        app: &'a mut Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            runtime: ActionRuntime::new(
                app,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
        }
    }

    pub(crate) fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            runtime: ActionRuntime::new_in_phase(
                app,
                phase,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
        }
    }

    pub(crate) fn new_with_handler_port(
        app: &'a mut Application,
        port: fret_runtime::ui_integration::HandlerActionPort<'a>,
        handler_scope: fret_runtime::ui_integration::HandlerInvocationScope<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            runtime: ActionRuntime::new_with_handler_port(
                app,
                port,
                handler_scope,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
        }
    }
}

impl_action_methods!(ActionCx, runtime);

/// Action capabilities plus a focus request targeted at the current UI tree.
pub struct FocusActionCx<'a> {
    action: ActionCx<'a>,
    requested_focus_target: &'a mut Option<crate::GlobalElementId>,
    requested_focus_node: Option<&'a mut Option<fret_core::NodeId>>,
}

impl<'a> FocusActionCx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        app: &'a mut Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
        requested_focus_target: &'a mut Option<crate::GlobalElementId>,
        requested_focus_node: Option<&'a mut Option<fret_core::NodeId>>,
    ) -> Self {
        Self {
            action: ActionCx::new(
                app,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
            requested_focus_target,
            requested_focus_node,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
        requested_focus_target: &'a mut Option<crate::GlobalElementId>,
        requested_focus_node: Option<&'a mut Option<fret_core::NodeId>>,
    ) -> Self {
        Self {
            action: ActionCx::new_in_phase(
                app,
                phase,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
            requested_focus_target,
            requested_focus_node,
        }
    }

    pub fn as_action(&mut self) -> &mut ActionCx<'a> {
        &mut self.action
    }

    pub fn request_focus(&mut self, target: crate::GlobalElementId) {
        if let Some(node) = self.requested_focus_node.as_deref_mut() {
            *node = None;
        }
        *self.requested_focus_target = Some(target);
    }

    pub fn request_focus_self(&mut self) {
        self.request_focus(self.action.target());
    }
}

impl_action_methods!(FocusActionCx, action.runtime);

macro_rules! impl_drag_methods {
    ($context:ident, $($runtime:ident).+) => {
        impl $context<'_> {
            pub fn begin_drag(&mut self, pointer_id: PointerId, kind: DragKindId, start: Point) {
                let window = self.$($runtime).+.window();
                self.$($runtime).+
                    .app
                    .begin_drag_with_kind(pointer_id, kind, window, start, ());
            }

            pub fn begin_cross_window_drag(
                &mut self,
                pointer_id: PointerId,
                kind: DragKindId,
                start: Point,
            ) {
                let window = self.$($runtime).+.window();
                self.$($runtime).+.app.begin_cross_window_drag_with_kind(
                    pointer_id,
                    kind,
                    window,
                    start,
                    (),
                );
            }

            #[doc(hidden)]
            pub fn drag(&self, pointer_id: PointerId) -> Option<&DragSession> {
                self.$($runtime).+.app.drag(pointer_id)
            }

            #[doc(hidden)]
            pub fn drag_mut(&mut self, pointer_id: PointerId) -> Option<&mut DragSession> {
                self.$($runtime).+.app.drag_mut(pointer_id)
            }

            pub fn cancel_drag(&mut self, pointer_id: PointerId) {
                self.$($runtime).+.app.cancel_drag(pointer_id);
            }
        }
    };
}

/// Action capabilities plus the internal drag state machine.
pub struct DragActionCx<'a> {
    action: ActionCx<'a>,
}

impl<'a> DragActionCx<'a> {
    pub(crate) fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            action: ActionCx::new_in_phase(
                app,
                phase,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
        }
    }

    pub fn as_action(&mut self) -> &mut ActionCx<'a> {
        &mut self.action
    }
}

impl_action_methods!(DragActionCx, action.runtime);
impl_drag_methods!(DragActionCx, action.runtime);

/// Action capabilities scoped to one normalized external drag event.
pub struct ExternalDragActionCx<'a> {
    action: ActionCx<'a>,
}

impl<'a> ExternalDragActionCx<'a> {
    #[cfg(test)]
    pub(crate) fn new(
        app: &'a mut Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            action: ActionCx::new(
                app,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
        }
    }

    pub(crate) fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
    ) -> Self {
        Self {
            action: ActionCx::new_in_phase(
                app,
                phase,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
        }
    }

    pub fn as_action(&mut self) -> &mut ActionCx<'a> {
        &mut self.action
    }

    pub fn release_external_drop(&mut self, token: fret_core::ExternalDropToken) {
        self.action
            .runtime
            .emit_effect(Effect::ExternalDropRelease { token });
    }
}

impl_action_methods!(ExternalDragActionCx, action.runtime);

/// Pointer-only UI requests layered over ordinary action, focus, and drag capabilities.
pub struct PointerActionCx<'a> {
    action: ActionCx<'a>,
    node: fret_core::NodeId,
    bounds: Rect,
    cursor_icons_enabled: bool,
    prevented_default_actions: &'a mut fret_runtime::DefaultActionSet,
    requested_focus_target: &'a mut Option<crate::GlobalElementId>,
    requested_capture: &'a mut Option<Option<fret_core::NodeId>>,
    requested_cursor: &'a mut Option<CursorIcon>,
    invalidations: &'a mut Vec<(fret_core::NodeId, crate::widget::Invalidation)>,
}

impl<'a> PointerActionCx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: crate::GlobalElementId,
        source_test_id: Option<Arc<str>>,
        notify_requested: Option<&'a mut bool>,
        notify_location: Option<&'a mut Option<crate::widget::UiSourceLocation>>,
        node: fret_core::NodeId,
        bounds: Rect,
        cursor_icons_enabled: bool,
        prevented_default_actions: &'a mut fret_runtime::DefaultActionSet,
        requested_focus_target: &'a mut Option<crate::GlobalElementId>,
        requested_capture: &'a mut Option<Option<fret_core::NodeId>>,
        requested_cursor: &'a mut Option<CursorIcon>,
        invalidations: &'a mut Vec<(fret_core::NodeId, crate::widget::Invalidation)>,
    ) -> Self {
        Self {
            action: ActionCx::new_in_phase(
                app,
                phase,
                window,
                target,
                source_test_id,
                notify_requested,
                notify_location,
            ),
            node,
            bounds,
            cursor_icons_enabled,
            prevented_default_actions,
            requested_focus_target,
            requested_capture,
            requested_cursor,
            invalidations,
        }
    }

    pub fn as_action(&mut self) -> &mut ActionCx<'a> {
        &mut self.action
    }

    pub fn request_focus(&mut self, target: crate::GlobalElementId) {
        *self.requested_focus_target = Some(target);
    }

    pub fn request_focus_self(&mut self) {
        self.request_focus(self.action.target());
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Emits mapped input for an embedded GPU viewport during the current event turn.
    pub fn emit_viewport_input(&mut self, event: fret_core::ViewportInputEvent) {
        self.action
            .runtime
            .emit_effect(Effect::ViewportInput(event));
    }

    pub fn capture_pointer(&mut self) {
        *self.requested_capture = Some(Some(self.node));
    }

    pub fn release_pointer_capture(&mut self) {
        *self.requested_capture = Some(None);
    }

    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        if self.cursor_icons_enabled {
            *self.requested_cursor = Some(icon);
        }
    }

    pub fn prevent_focus_on_pointer_down(&mut self) {
        self.prevented_default_actions
            .insert(fret_runtime::DefaultAction::FocusOnPointerDown);
    }

    pub fn invalidate_paint(&mut self) {
        self.invalidate(crate::widget::Invalidation::Paint);
    }

    pub fn invalidate_layout(&mut self) {
        self.invalidate(crate::widget::Invalidation::Layout);
    }

    pub fn invalidate_hit_test(&mut self) {
        self.invalidate(crate::widget::Invalidation::HitTest);
    }

    pub fn invalidate_hit_test_only(&mut self) {
        self.invalidate(crate::widget::Invalidation::HitTestOnly);
    }

    #[doc(hidden)]
    pub fn invalidate(&mut self, invalidation: crate::widget::Invalidation) {
        self.invalidations.push((self.node, invalidation));
    }
}

impl_action_methods!(PointerActionCx, action.runtime);
impl_drag_methods!(PointerActionCx, action.runtime);
