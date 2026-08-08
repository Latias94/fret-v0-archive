use fret_core::AppWindowId;
use fret_runtime::Application;
use fret_runtime::handler::{HandlerCategory, HandlerProtocolId};
use fret_runtime::window_publication::{
    PendingEntityHandler, PendingWindowHandler, PendingWindowRootHandler,
    PreparedWindowHandlerBinding, PreparedWindowHandlerInvocation, RenderAttemptId,
    WindowHandlerBinding, WindowHandlerKindId, WindowHandlerSiteId, WindowPublicationError,
};

use crate::GlobalElementId;
use crate::action::ActivateReason;
pub(crate) const ACTIVATE_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0001);
const ACTIVATE_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0002);
const STATELESS_ACTIVATE_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0003);

pub(crate) struct StatelessActionInvocation<P> {
    payload: P,
    window: AppWindowId,
    target: GlobalElementId,
}

impl<P> StatelessActionInvocation<P> {
    pub(crate) fn new(payload: P, window: AppWindowId, target: GlobalElementId) -> Self {
        Self {
            payload,
            window,
            target,
        }
    }

    pub(crate) fn into_parts(self) -> (P, AppWindowId, GlobalElementId) {
        (self.payload, self.window, self.target)
    }
}

enum ListenerMembership<P: 'static, R: 'static> {
    Entity(PendingEntityHandler<P, R>),
    WindowRoot(PendingWindowRootHandler<StatelessActionInvocation<P>, R>),
}

/// A frame-local listener awaiting a concrete receiving control.
///
/// A listener is intentionally move-only. Creating it does not register a callable handler; the
/// receiving control binds its event protocol while the enclosing Window candidate is lowered.
/// Stateful listeners belong to the enclosing Entity placement; stateless listeners belong to
/// the Window root and receive no persistent component state.
#[doc(hidden)]
#[must_use = "a listener has no effect until it is bound to a receiving element"]
pub struct Listener<P: 'static, R: 'static> {
    membership: ListenerMembership<P, R>,
}

impl<P: 'static, R: 'static> Listener<P, R> {
    pub(crate) fn new(pending: PendingEntityHandler<P, R>) -> Self {
        Self {
            membership: ListenerMembership::Entity(pending),
        }
    }

    pub(crate) fn window_root(
        pending: PendingWindowRootHandler<StatelessActionInvocation<P>, R>,
    ) -> Self {
        Self {
            membership: ListenerMembership::WindowRoot(pending),
        }
    }

    pub(crate) fn attempt_id(&self) -> Option<RenderAttemptId> {
        match &self.membership {
            ListenerMembership::Entity(pending) => Some(pending.attempt_id()),
            ListenerMembership::WindowRoot(_) => None,
        }
    }

    pub(crate) fn site_id(&self) -> WindowHandlerSiteId {
        match &self.membership {
            ListenerMembership::Entity(pending) => pending.site_id(),
            ListenerMembership::WindowRoot(pending) => pending.site_id(),
        }
    }
}

impl Listener<ActivateReason, ()> {
    pub(crate) fn bind_activate(self) -> PendingWindowHandler {
        match self.membership {
            ListenerMembership::Entity(pending) => pending.bind(
                ACTIVATE_HANDLER_KIND,
                HandlerCategory::Event,
                ACTIVATE_HANDLER_PROTOCOL,
            ),
            ListenerMembership::WindowRoot(pending) => pending.bind(
                ACTIVATE_HANDLER_KIND,
                HandlerCategory::Event,
                STATELESS_ACTIVATE_HANDLER_PROTOCOL,
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum UiHandlerKind {
    Activate,
}

const fn window_handler_binding_retained_product_is_code_free(
    binding: &WindowHandlerBinding,
) -> bool {
    // Runtime-issued handler bindings are sealed coordinates. The UI layer cannot inspect or
    // construct their private fields; keeping the concrete type as an explicit leaf documents
    // that this owner stores an opaque runtime identity, not a callback or vtable.
    let _: &WindowHandlerBinding = binding;
    true
}

const fn prepared_window_handler_invocation_retained_product_is_code_free(
    invocation: &PreparedWindowHandlerInvocation,
) -> bool {
    match invocation {
        PreparedWindowHandlerInvocation::Entity | PreparedWindowHandlerInvocation::WindowRoot => {
            true
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct UiHandlerBinding {
    runtime: WindowHandlerBinding,
    invocation: PreparedWindowHandlerInvocation,
}

impl UiHandlerBinding {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            runtime,
            invocation,
        } = self;

        window_handler_binding_retained_product_is_code_free(runtime)
            && prepared_window_handler_invocation_retained_product_is_code_free(invocation)
    }

    pub(crate) const fn from_prepared(prepared: PreparedWindowHandlerBinding) -> Self {
        Self {
            runtime: prepared.binding(),
            invocation: prepared.invocation(),
        }
    }

    #[cfg(test)]
    pub(crate) fn invoke_activate(
        self,
        app: &mut Application,
        _window: AppWindowId,
        _target: GlobalElementId,
        reason: ActivateReason,
    ) -> Result<(), WindowPublicationError> {
        match self.invocation {
            PreparedWindowHandlerInvocation::Entity => app
                .invoke_window_typed_handler::<ActivateReason, ()>(
                    self.runtime,
                    ACTIVATE_HANDLER_KIND,
                    reason,
                ),
            PreparedWindowHandlerInvocation::WindowRoot => {
                Err(fret_runtime::handler::HandlerError::WindowPublicationCapabilityRequired.into())
            }
        }
    }

    pub(crate) fn invoke_activate_in_phase<'a>(
        self,
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: GlobalElementId,
        reason: ActivateReason,
    ) -> Result<(), WindowPublicationError> {
        match self.invocation {
            PreparedWindowHandlerInvocation::Entity => app
                .invoke_window_typed_handler::<ActivateReason, ()>(
                    self.runtime,
                    ACTIVATE_HANDLER_KIND,
                    reason,
                ),
            PreparedWindowHandlerInvocation::WindowRoot => {
                use fret_runtime::ui_integration::HandlerActionStateMutation as Mutation;

                let mut phase = phase;
                let mut apply = |app: &mut Application, mutation| match mutation {
                    Mutation::RecordTimerTarget {
                        window,
                        token,
                        target,
                    } => crate::elements::record_timer_target_in_phase(
                        &mut phase,
                        app,
                        window,
                        token,
                        GlobalElementId(target),
                    ),
                    Mutation::ClearTimerTarget { window, token } => {
                        crate::elements::clear_timer_target_in_phase(&mut phase, app, window, token)
                    }
                    Mutation::RecordTransientEvent {
                        window,
                        target,
                        key,
                    } => phase.with_window_state(app, window, |state| {
                        state.record_transient_event(GlobalElementId(target), key);
                    }),
                };
                let port = fret_runtime::ui_integration::HandlerActionPort::new(&mut apply);
                app.invoke_window_typed_handler_with_action_port::<
                    StatelessActionInvocation<ActivateReason>,
                    (),
                >(
                    self.runtime,
                    ACTIVATE_HANDLER_KIND,
                    port,
                    StatelessActionInvocation::new(reason, window, target),
                )
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct UiHandlerAdvertisement {
    pub(crate) element: GlobalElementId,
    pub(crate) kind: UiHandlerKind,
    pub(crate) site: WindowHandlerSiteId,
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_runtime::resource::ScopeKey;

    #[derive(Default)]
    struct HandlerTarget;

    #[test]
    fn populated_runtime_handler_binding_is_code_free() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0xf4e7_1001), "handler inventory", None)
            .unwrap();
        let entity = app.new_entity(HandlerTarget::default()).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let listener = Listener::new(
            attempt.listener(|_target: &mut HandlerTarget, _reason: ActivateReason, _cx| {}),
        );
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![listener.bind_activate()],
            )
            .unwrap();
        let binding = UiHandlerBinding::from_prepared(prepared.handler_bindings()[0]);

        assert!(binding.retained_product_is_code_free());
        drop(prepared);
        drop(entity);
    }
}
