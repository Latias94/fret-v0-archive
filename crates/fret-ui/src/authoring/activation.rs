use std::sync::Arc;

use fret_runtime::CommandId;
use fret_runtime::entity::EntityError;
use fret_runtime::resource::{ResourceError, ResourceMutationError};
use fret_runtime::subscription::SubscriptionError;
use fret_runtime::task::TaskError;

use crate::GlobalElementId;

/// Structured author or semantic-request failure from one synchronous UI activation.
///
/// The failure contains owned diagnostic data only. Returning it never promises to roll back
/// Entity mutation that already occurred during the callback.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ActionFailure {
    code: Arc<str>,
    message: Arc<str>,
}

impl ActionFailure {
    /// Create one stable, owned action diagnostic.
    pub fn new(code: impl Into<Arc<str>>, message: impl Into<Arc<str>>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// Return the stable diagnostic code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Return the owned human-readable diagnostic message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Convert one Entity operation failure into the activation failure protocol.
    ///
    /// This constructor creates diagnostic data only. Runtime recovery authority is issued by the
    /// runtime at the actual Entity operation boundary and cannot be manufactured from a freely
    /// constructible or previously retained error value.
    #[must_use]
    pub fn from_entity_error(error: EntityError) -> Self {
        Self::new("activation.entity", error.to_string())
    }

    /// Convert one scoped Resource operation failure into the activation failure protocol.
    ///
    /// This is intentionally an explicit constructor rather than a blanket `From` conversion.
    /// The error envelope carries no restart authority; an invocation-bound runtime proof records
    /// recovery-grade failures when the Resource operation actually executes.
    #[must_use]
    pub fn from_resource_error(error: ResourceError) -> Self {
        Self::new("activation.resource", error.to_string())
    }

    /// Convert one provider-defined scoped Resource mutation failure into an activation
    /// diagnostic. Runtime recovery, when required, is recorded by the operation boundary itself.
    #[must_use]
    pub fn from_resource_mutation_error(error: ResourceMutationError) -> Self {
        Self::new("activation.resource-mutation", error.to_string())
    }

    /// Convert one owner-bound Task operation failure into the activation failure protocol.
    ///
    /// This constructor carries diagnostics only. If the actual Task operation starts runtime
    /// recovery, the invocation-bound runtime proof records that transition independently of the
    /// error value returned by the author callback.
    #[must_use]
    pub fn from_task_error(error: TaskError) -> Self {
        Self::new("activation.task", error.to_string())
    }

    /// Convert one owner-bound Subscription operation failure into the activation protocol.
    ///
    /// Source admission can fail without poisoning the runtime. Conversely, a malformed source
    /// may start recovery before returning an otherwise ordinary activation error. Runtime
    /// authority therefore remains attached to the actual operation, never this diagnostic.
    #[must_use]
    pub fn from_subscription_error(error: SubscriptionError) -> Self {
        Self::new("activation.subscription", error.to_string())
    }

    pub(crate) fn request_conflict(kind: &'static str) -> Self {
        Self::new(
            "activation.request-conflict",
            format!("conflicting {kind} requests were produced by one activation"),
        )
    }

    pub(crate) fn command_disabled(command: &CommandId) -> Self {
        Self::new(
            "activation.command-disabled",
            format!(
                "command `{}` is disabled for the admitted Window",
                command.as_str()
            ),
        )
    }

    pub(crate) fn focus_target_unavailable(target: GlobalElementId) -> Self {
        Self::new(
            "activation.focus-target-unavailable",
            format!("focus target {target:?} is not part of the admitted publication"),
        )
    }

    pub(crate) fn focus_unavailable() -> Self {
        Self::new(
            "activation.focus-unavailable",
            "this receiving protocol cannot accept an immediate focus request",
        )
    }
}

#[derive(Debug, Default)]
struct PendingFocusRequests {
    source: bool,
    target: Option<GlobalElementId>,
}

impl PendingFocusRequests {
    fn resolve(self, source: GlobalElementId) -> Result<Option<GlobalElementId>, ActionFailure> {
        match (self.source, self.target) {
            (false, None) => Ok(None),
            (true, None) => Ok(Some(source)),
            (false, Some(target)) => Ok(Some(target)),
            (true, Some(target)) if target == source => Ok(Some(source)),
            (true, Some(_)) => Err(ActionFailure::request_conflict("focus")),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ActivateFocusRequest {
    Source,
    Target(GlobalElementId),
}

/// Move-only semantic requests returned by a typed activation listener.
///
/// Requests remain inert until the exact Window publication, placement, target, and handler
/// binding that admitted the callback are revalidated. Duplicate requests coalesce; conflicting
/// requests become [`ActionFailure`] before the batch is accepted.
#[derive(Debug)]
#[must_use = "an activation outcome has no effect until it is returned from the listener"]
pub struct ActivateOutcome {
    command: Option<CommandId>,
    focus: PendingFocusRequests,
    conflict: Option<ActionFailure>,
}

impl ActivateOutcome {
    /// Return no semantic requests.
    pub const fn none() -> Self {
        Self {
            command: None,
            focus: PendingFocusRequests {
                source: false,
                target: None,
            },
            conflict: None,
        }
    }

    /// Request one command dispatch after the activation batch is accepted.
    pub fn dispatch(command: impl Into<CommandId>) -> Self {
        Self::none().and_dispatch(command)
    }

    /// Add one command dispatch to this outcome.
    pub fn and_dispatch(mut self, command: impl Into<CommandId>) -> Self {
        self.add_command(command.into());
        self
    }

    /// Request focus for one exact element in the admitted publication.
    pub fn focus(mut self, target: GlobalElementId) -> Self {
        self.add_focus(ActivateFocusRequest::Target(target));
        self
    }

    /// Request focus for the element that received this activation.
    pub fn focus_self(mut self) -> Self {
        self.add_focus(ActivateFocusRequest::Source);
        self
    }

    pub(crate) fn merge_for_target(
        mut self,
        source: GlobalElementId,
        returned: Self,
    ) -> Result<ActivateRequests, ActionFailure> {
        if let Some(conflict) = self.conflict.take() {
            return Err(conflict);
        }
        if let Some(conflict) = returned.conflict {
            return Err(conflict);
        }
        if let Some(command) = returned.command {
            self.add_command(command);
        }
        if returned.focus.source {
            self.focus.source = true;
        }
        if let Some(target) = returned.focus.target {
            self.add_focus_target(target);
        }
        if let Some(conflict) = self.conflict {
            return Err(conflict);
        }
        Ok(ActivateRequests {
            command: self.command,
            focus: self.focus.resolve(source)?,
        })
    }

    pub(crate) fn from_requests(requests: ActivateRequests) -> Self {
        Self {
            command: requests.command,
            focus: PendingFocusRequests {
                source: false,
                target: requests.focus,
            },
            conflict: None,
        }
    }

    fn add_command(&mut self, command: CommandId) {
        match self.command.as_ref() {
            None => self.command = Some(command),
            Some(current) if current == &command => {}
            Some(_) if self.conflict.is_none() => {
                self.conflict = Some(ActionFailure::request_conflict("command"));
            }
            Some(_) => {}
        }
    }

    fn add_focus(&mut self, focus: ActivateFocusRequest) {
        match focus {
            ActivateFocusRequest::Source => self.focus.source = true,
            ActivateFocusRequest::Target(target) => self.add_focus_target(target),
        }
    }

    fn add_focus_target(&mut self, target: GlobalElementId) {
        match self.focus.target {
            None => self.focus.target = Some(target),
            Some(current) if current == target => {}
            Some(_) if self.conflict.is_none() => {
                self.conflict = Some(ActionFailure::request_conflict("focus"));
            }
            Some(_) => {}
        }
    }
}

impl Default for ActivateOutcome {
    fn default() -> Self {
        Self::none()
    }
}

#[derive(Debug)]
pub(crate) struct ActivateRequests {
    pub(crate) command: Option<CommandId>,
    pub(crate) focus: Option<GlobalElementId>,
}

#[cfg(test)]
mod tests {
    use fret_runtime::resource::ResourceId;
    use fret_runtime::{RuntimeEntryError, RuntimeRestartReason};

    use super::*;

    #[test]
    fn duplicate_requests_coalesce() {
        let requests = ActivateOutcome::dispatch("workspace.save")
            .focus_self()
            .merge_for_target(
                GlobalElementId(7),
                ActivateOutcome::dispatch("workspace.save").focus_self(),
            )
            .unwrap();

        assert_eq!(requests.command.unwrap().as_str(), "workspace.save");
        assert_eq!(requests.focus, Some(GlobalElementId(7)));
    }

    #[test]
    fn conflicting_context_and_returned_requests_fail_before_acceptance() {
        let failure = ActivateOutcome::dispatch("workspace.save")
            .merge_for_target(
                GlobalElementId(7),
                ActivateOutcome::dispatch("workspace.close"),
            )
            .unwrap_err();

        assert_eq!(failure.code(), "activation.request-conflict");
    }

    #[test]
    fn equivalent_source_and_target_focus_requests_coalesce() {
        let target = GlobalElementId(7);
        let requests = ActivateOutcome::none()
            .focus_self()
            .merge_for_target(target, ActivateOutcome::none().focus(target))
            .unwrap();

        assert_eq!(requests.focus, Some(target));
    }

    #[test]
    fn distinct_source_and_target_focus_requests_conflict() {
        let failure = ActivateOutcome::none()
            .focus_self()
            .merge_for_target(
                GlobalElementId(7),
                ActivateOutcome::none().focus(GlobalElementId(8)),
            )
            .unwrap_err();

        assert_eq!(failure.code(), "activation.request-conflict");
    }

    #[test]
    fn public_entity_error_conversion_is_diagnostic_only() {
        let error = EntityError::Runtime(RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::UiPlacementWorkFailed,
        });

        let failure = ActionFailure::from_entity_error(error.clone());

        assert_eq!(failure.code(), "activation.entity");
        assert_eq!(failure.message(), error.to_string());
    }

    #[test]
    fn public_resource_error_conversion_is_diagnostic_only() {
        let error = ResourceError::InvalidDeclaration {
            resource: ResourceId::from_u128(0x3410_a001),
        };

        let failure = ActionFailure::from_resource_error(error.clone());

        assert_eq!(failure.code(), "activation.resource");
        assert_eq!(failure.message(), error.to_string());
    }

    #[test]
    fn public_resource_mutation_error_conversion_is_diagnostic_only() {
        let error = ResourceMutationError::InvalidProvider {
            resource: ResourceId::from_u128(0x3410_a002),
        };

        let failure = ActionFailure::from_resource_mutation_error(error);

        assert_eq!(failure.code(), "activation.resource-mutation");
        assert!(failure.message().contains("not owned by an Extension"));
    }

    #[test]
    fn public_task_error_conversion_is_diagnostic_only() {
        let error = TaskError::ExecutionUnavailable;

        let failure = ActionFailure::from_task_error(error.clone());

        assert_eq!(failure.code(), "activation.task");
        assert_eq!(failure.message(), error.to_string());
    }

    #[test]
    fn public_subscription_error_conversion_is_diagnostic_only() {
        let error = SubscriptionError::ExecutionUnavailable;

        let failure = ActionFailure::from_subscription_error(error.clone());

        assert_eq!(failure.code(), "activation.subscription");
        assert_eq!(failure.message(), error.to_string());
    }
}
