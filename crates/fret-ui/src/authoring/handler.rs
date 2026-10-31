use fret_core::AppWindowId;
use fret_runtime::handler::{HandlerCategory, HandlerProtocolId};
use fret_runtime::window_publication::{
    PendingEntityHandler, PendingWindowHandler, PendingWindowRootHandler,
    PreparedWindowHandlerBinding, PreparedWindowHandlerInvocation, RenderAttemptId,
    WindowHandlerBinding, WindowHandlerKindId, WindowHandlerSiteId, WindowPublicationError,
    WindowPublicationId,
};
use fret_runtime::{Application, CommandId, Effect};

use crate::GlobalElementId;
use crate::action::ActivateReason;
use crate::authoring::AuthoringError;

use super::activation::{ActionFailure, ActivateOutcome, ActivateRequests};
pub(crate) const ACTIVATE_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0001);
pub(crate) const OVERLAY_DISMISS_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0002);
pub(crate) const TEXT_EDIT_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0003);
const ACTIVATE_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0004);
const STATELESS_ACTIVATE_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0005);
const OVERLAY_DISMISS_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0006);
const STATELESS_OVERLAY_DISMISS_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0007);
const TEXT_EDIT_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0008);

/// One exact committed-value proposal from a controlled single-line editor.
///
/// Compare `previous` when coordinating an external replacement and accept `value` without
/// normalization. Preedit and selection remain kernel state and never appear in this payload.
#[derive(Debug)]
pub struct TextEdit {
    pub previous: std::sync::Arc<str>,
    pub value: String,
}

/// Why one publication-owned overlay requested dismissal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayDismissReason {
    Escape,
    OutsidePress,
}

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

impl Listener<ActivateReason, Result<ActivateOutcome, ActionFailure>> {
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

impl Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>> {
    pub(crate) fn bind_overlay_dismiss(self) -> PendingWindowHandler {
        match self.membership {
            ListenerMembership::Entity(pending) => pending.bind(
                OVERLAY_DISMISS_HANDLER_KIND,
                HandlerCategory::Event,
                OVERLAY_DISMISS_HANDLER_PROTOCOL,
            ),
            ListenerMembership::WindowRoot(pending) => pending.bind(
                OVERLAY_DISMISS_HANDLER_KIND,
                HandlerCategory::Event,
                STATELESS_OVERLAY_DISMISS_HANDLER_PROTOCOL,
            ),
        }
    }
}

impl Listener<TextEdit, Result<(), ActionFailure>> {
    pub(crate) fn bind_text_edit(self) -> Result<PendingWindowHandler, AuthoringError> {
        match self.membership {
            ListenerMembership::Entity(pending) => Ok(pending.bind(
                TEXT_EDIT_HANDLER_KIND,
                HandlerCategory::Event,
                TEXT_EDIT_HANDLER_PROTOCOL,
            )),
            ListenerMembership::WindowRoot(_) => Err(AuthoringError::ListenerOutsideView),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum UiHandlerKind {
    Activate,
    OverlayDismiss,
    TextEdit,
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
    target: GlobalElementId,
}

struct PreparedFocusRequest<'a> {
    target: GlobalElementId,
    sink: &'a mut Option<GlobalElementId>,
}

struct PreparedActionRequests<'a> {
    command: Option<CommandId>,
    focus: Option<PreparedFocusRequest<'a>>,
}

fn action_failed(
    window: AppWindowId,
    publication: WindowPublicationId,
    target: GlobalElementId,
    failure: ActionFailure,
) -> AuthoringError {
    AuthoringError::ActionFailed {
        window,
        publication,
        target,
        failure,
    }
}

fn preflight_action_requests<'a>(
    app: &Application,
    phase: &crate::window_phase::WindowUiPhase<'_>,
    window: AppWindowId,
    publication: WindowPublicationId,
    target: GlobalElementId,
    requests: ActivateRequests,
    requested_focus_target: Option<&'a mut Option<GlobalElementId>>,
) -> Result<PreparedActionRequests<'a>, AuthoringError> {
    let ActivateRequests { command, focus } = requests;
    if let Some(command) = command.as_ref()
        && !crate::action::command_dispatch_is_enabled(app, window, command)
    {
        return Err(action_failed(
            window,
            publication,
            target,
            ActionFailure::command_disabled(command),
        ));
    }

    let focus = match focus {
        None => None,
        Some(focus) => {
            let Some(sink) = requested_focus_target else {
                return Err(action_failed(
                    window,
                    publication,
                    target,
                    ActionFailure::focus_unavailable(),
                ));
            };
            if phase
                .current_published_node_for_element(window, focus)
                .is_none()
            {
                return Err(action_failed(
                    window,
                    publication,
                    target,
                    ActionFailure::focus_target_unavailable(focus),
                ));
            }
            Some(PreparedFocusRequest {
                target: focus,
                sink,
            })
        }
    };

    Ok(PreparedActionRequests { command, focus })
}

fn drain_prepared_action_requests(
    app: &mut Application,
    admission: &fret_runtime::ui_integration::HandlerRequestAdmission,
    window: AppWindowId,
    target: GlobalElementId,
    reason: ActivateReason,
    requests: PreparedActionRequests<'_>,
    after_command_effect: impl FnOnce(&mut Application) -> Result<(), ()>,
) -> Result<(), AuthoringError> {
    let drain_failed = |app: &Application| {
        fret_runtime::ui_integration::request_handler_request_drain_restart(app, admission);
        AuthoringError::ActionRequestDrainRestartRequired {
            window,
            publication: admission.publication_id(),
            target,
        }
    };

    if let Some(command) = requests.command {
        if !crate::action::record_pending_command_dispatch_source_if_enabled(
            app, window, target, &command, reason, None,
        ) {
            return Err(drain_failed(app));
        }
        if app
            .emit_effect(
                app.origin(),
                Effect::Command {
                    window: Some(window),
                    command,
                },
            )
            .is_err()
        {
            return Err(drain_failed(app));
        }
        if after_command_effect(app).is_err() {
            return Err(drain_failed(app));
        }
    }

    if let Some(focus) = requests.focus {
        *focus.sink = Some(focus.target);
    }
    Ok(())
}

impl UiHandlerBinding {
    pub(crate) fn invoke_text_edit_in_phase(
        self,
        app: &mut Application,
        phase: crate::window_phase::WindowUiPhase<'_>,
        window: AppWindowId,
        target: GlobalElementId,
        edit: TextEdit,
    ) -> Result<(), AuthoringError> {
        let mut admission = self.validate_invocation_admission(
            app,
            &phase,
            window,
            target,
            TEXT_EDIT_HANDLER_KIND,
        )?;
        let invocation: Result<Result<(), ActionFailure>, WindowPublicationError> =
            match self.invocation {
                PreparedWindowHandlerInvocation::Entity => app
                    .invoke_window_typed_handler_with_admission(
                        self.runtime,
                        TEXT_EDIT_HANDLER_KIND,
                        &mut admission,
                        edit,
                    ),
                PreparedWindowHandlerInvocation::WindowRoot => {
                    return Err(AuthoringError::ListenerOutsideView);
                }
            };
        if let Some(failure) = admission.runtime_failure() {
            return Err(runtime_failure_error(
                failure,
                window,
                admission.publication_id(),
                target,
            ));
        }
        let response = invocation?;
        let admitted = self.validate_invocation_admission(
            app,
            &phase,
            window,
            target,
            TEXT_EDIT_HANDLER_KIND,
        )?;
        response
            .map_err(|failure| action_failed(window, admitted.publication_id(), target, failure))
    }

    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            runtime,
            invocation,
            target,
        } = self;
        let _: &GlobalElementId = target;

        window_handler_binding_retained_product_is_code_free(runtime)
            && prepared_window_handler_invocation_retained_product_is_code_free(invocation)
    }

    pub(crate) const fn from_prepared(
        prepared: PreparedWindowHandlerBinding,
        target: GlobalElementId,
    ) -> Self {
        Self {
            runtime: prepared.binding(),
            invocation: prepared.invocation(),
            target,
        }
    }

    pub(crate) const fn runtime_binding(self) -> WindowHandlerBinding {
        self.runtime
    }

    pub(crate) const fn target(self) -> GlobalElementId {
        self.target
    }

    pub(crate) fn rebind_runtime(
        &mut self,
        replacement: fret_runtime::window_publication::WindowHandlerBindingReplacement,
    ) -> bool {
        if self.runtime != replacement.previous() {
            return false;
        }
        self.runtime = replacement.replacement();
        true
    }

    #[cfg(test)]
    pub(crate) fn invoke_activate(
        self,
        app: &mut Application,
        _window: AppWindowId,
        _target: GlobalElementId,
        reason: ActivateReason,
    ) -> Result<Result<ActivateOutcome, ActionFailure>, WindowPublicationError> {
        if _target != self.target {
            return Err(WindowPublicationError::StaleHandlerBinding {
                binding: self.runtime,
            });
        }
        match self.invocation {
            PreparedWindowHandlerInvocation::Entity => app
                .invoke_window_typed_handler::<
                    ActivateReason,
                    Result<ActivateOutcome, ActionFailure>,
                >(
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
        context_outcome: ActivateOutcome,
        requested_focus_target: &mut Option<GlobalElementId>,
    ) -> Result<(), AuthoringError> {
        self.invoke_activate_in_phase_with_drain_probe(
            app,
            phase,
            window,
            target,
            reason,
            context_outcome,
            requested_focus_target,
            |_| Ok(()),
        )
    }

    pub(crate) fn invoke_overlay_dismiss_in_phase<'a>(
        self,
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: GlobalElementId,
        reason: OverlayDismissReason,
        requested_focus_target: Option<&mut Option<GlobalElementId>>,
    ) -> Result<(), AuthoringError> {
        let mut pre_admission = self.validate_invocation_admission(
            app,
            &phase,
            window,
            target,
            OVERLAY_DISMISS_HANDLER_KIND,
        )?;
        let invocation: Result<Result<ActivateOutcome, ActionFailure>, WindowPublicationError> =
            match self.invocation {
                PreparedWindowHandlerInvocation::Entity => app
                    .invoke_window_typed_handler_with_admission(
                        self.runtime,
                        OVERLAY_DISMISS_HANDLER_KIND,
                        &mut pre_admission,
                        reason,
                    ),
                PreparedWindowHandlerInvocation::WindowRoot => app
                    .invoke_window_typed_handler_with_admission(
                        self.runtime,
                        OVERLAY_DISMISS_HANDLER_KIND,
                        &mut pre_admission,
                        StatelessActionInvocation::new(reason, window, self.target),
                    ),
            };
        let response = match invocation {
            Ok(response) => response,
            Err(error) => {
                if let Some(failure) = pre_admission.runtime_failure() {
                    return Err(runtime_failure_error(
                        failure,
                        window,
                        pre_admission.publication_id(),
                        target,
                    ));
                }
                return Err(error.into());
            }
        };

        if let Some(failure) = pre_admission.runtime_failure() {
            return Err(runtime_failure_error(
                failure,
                window,
                pre_admission.publication_id(),
                target,
            ));
        }

        let admission = self.validate_invocation_admission(
            app,
            &phase,
            window,
            target,
            OVERLAY_DISMISS_HANDLER_KIND,
        )?;
        let outcome = response.map_err(|failure| AuthoringError::ActionFailed {
            window,
            publication: admission.publication_id(),
            target,
            failure,
        })?;
        let requests = outcome
            .merge_for_target(target, ActivateOutcome::none())
            .map_err(|failure| AuthoringError::ActionFailed {
                window,
                publication: admission.publication_id(),
                target,
                failure,
            })?;
        let requests = preflight_action_requests(
            app,
            &phase,
            window,
            admission.publication_id(),
            target,
            requests,
            requested_focus_target,
        )?;
        drain_prepared_action_requests(
            app,
            &admission,
            window,
            target,
            match reason {
                OverlayDismissReason::Escape => ActivateReason::Keyboard,
                OverlayDismissReason::OutsidePress => ActivateReason::Pointer,
            },
            requests,
            |_| Ok(()),
        )
    }

    #[cfg(test)]
    pub(crate) fn invoke_activate_in_phase_with_test_drain_probe<'a>(
        self,
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: GlobalElementId,
        reason: ActivateReason,
        context_outcome: ActivateOutcome,
        requested_focus_target: &mut Option<GlobalElementId>,
        after_command_effect: impl FnOnce(&mut Application) -> Result<(), ()>,
    ) -> Result<(), AuthoringError> {
        self.invoke_activate_in_phase_with_drain_probe(
            app,
            phase,
            window,
            target,
            reason,
            context_outcome,
            requested_focus_target,
            after_command_effect,
        )
    }

    fn invoke_activate_in_phase_with_drain_probe<'a>(
        self,
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        window: AppWindowId,
        target: GlobalElementId,
        reason: ActivateReason,
        context_outcome: ActivateOutcome,
        requested_focus_target: &mut Option<GlobalElementId>,
        after_command_effect: impl FnOnce(&mut Application) -> Result<(), ()>,
    ) -> Result<(), AuthoringError> {
        let mut pre_admission =
            self.validate_invocation_admission(app, &phase, window, target, ACTIVATE_HANDLER_KIND)?;
        let invocation: Result<Result<ActivateOutcome, ActionFailure>, WindowPublicationError> =
            match self.invocation {
                PreparedWindowHandlerInvocation::Entity => app
                    .invoke_window_typed_handler_with_admission(
                        self.runtime,
                        ACTIVATE_HANDLER_KIND,
                        &mut pre_admission,
                        reason,
                    ),
                PreparedWindowHandlerInvocation::WindowRoot => app
                    .invoke_window_typed_handler_with_admission(
                        self.runtime,
                        ACTIVATE_HANDLER_KIND,
                        &mut pre_admission,
                        StatelessActionInvocation::new(reason, window, self.target),
                    ),
            };
        let response = match invocation {
            Ok(response) => response,
            Err(error) => {
                if let Some(failure) = pre_admission.runtime_failure() {
                    return Err(runtime_failure_error(
                        failure,
                        window,
                        pre_admission.publication_id(),
                        target,
                    ));
                }
                return Err(error.into());
            }
        };

        if let Some(failure) = pre_admission.runtime_failure() {
            return Err(runtime_failure_error(
                failure,
                window,
                pre_admission.publication_id(),
                target,
            ));
        }

        let admission =
            self.validate_invocation_admission(app, &phase, window, target, ACTIVATE_HANDLER_KIND)?;
        let outcome = match response {
            Ok(outcome) => outcome,
            Err(failure) => {
                return Err(AuthoringError::ActionFailed {
                    window,
                    publication: admission.publication_id(),
                    target,
                    failure,
                });
            }
        };
        let requests = context_outcome
            .merge_for_target(target, outcome)
            .map_err(|failure| AuthoringError::ActionFailed {
                window,
                publication: admission.publication_id(),
                target,
                failure,
            })?;
        let requests = preflight_action_requests(
            app,
            &phase,
            window,
            admission.publication_id(),
            target,
            requests,
            Some(requested_focus_target),
        )?;
        drain_prepared_action_requests(
            app,
            &admission,
            window,
            target,
            reason,
            requests,
            after_command_effect,
        )
    }

    fn validate_invocation_admission(
        &self,
        app: &Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        window: AppWindowId,
        target: GlobalElementId,
        kind: WindowHandlerKindId,
    ) -> Result<fret_runtime::ui_integration::HandlerRequestAdmission, AuthoringError> {
        if target != self.target {
            return Err(WindowPublicationError::StaleHandlerBinding {
                binding: self.runtime,
            }
            .into());
        }
        let admission = fret_runtime::ui_integration::validate_handler_request_admission(
            app,
            self.runtime,
            kind,
        )
        .map_err(AuthoringError::from)?;
        if !phase.matches_publication(window, admission.publication_id())
            || phase
                .current_published_node_for_element(window, self.target)
                .is_none()
        {
            return Err(WindowPublicationError::StaleHandlerBinding {
                binding: self.runtime,
            }
            .into());
        }
        Ok(admission)
    }
}

fn runtime_failure_error(
    failure: fret_runtime::ui_integration::HandlerRuntimeFailure,
    window: AppWindowId,
    publication: fret_runtime::window_publication::WindowPublicationId,
    target: GlobalElementId,
) -> AuthoringError {
    match failure {
        fret_runtime::ui_integration::HandlerRuntimeFailure::Entity(error) => {
            AuthoringError::ActionEntityRuntimeRestartRequired {
                window,
                publication,
                target,
                error,
            }
        }
        fret_runtime::ui_integration::HandlerRuntimeFailure::Resource(error) => {
            AuthoringError::ActionResourceRuntimeRestartRequired {
                window,
                publication,
                target,
                error,
            }
        }
        fret_runtime::ui_integration::HandlerRuntimeFailure::Task(error) => {
            AuthoringError::ActionTaskRuntimeRestartRequired {
                window,
                publication,
                target,
                error,
            }
        }
        fret_runtime::ui_integration::HandlerRuntimeFailure::Subscription(error) => {
            AuthoringError::ActionSubscriptionRuntimeRestartRequired {
                window,
                publication,
                target,
                error,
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
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
        let window = app
            .create_window_scope(ScopeKey::from_u128(0xf4e7_1001), "handler inventory", None)
            .unwrap();
        let entity = app.new_entity(HandlerTarget::default()).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let listener = Listener::new(attempt.listener(
            |_target: &mut HandlerTarget, _reason: ActivateReason, _cx| Ok(ActivateOutcome::none()),
        ));
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![listener.bind_activate()],
            )
            .unwrap();
        let binding =
            UiHandlerBinding::from_prepared(prepared.handler_bindings()[0], GlobalElementId(1));

        assert!(binding.retained_product_is_code_free());
        drop(prepared);
        drop(entity);
    }
}
