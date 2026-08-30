use crate::extension::ExtensionRestartReason;
use crate::owner::{OwnerError, OwnerId};
use crate::resource::ScopeId;
use crate::subscription::SubscriptionId;
use crate::task::TaskId;
use crate::task_group::QuiescenceRestartReason;
use crate::window_publication::WindowPublicationId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuntimeGate {
    Open,
    ExtensionClosing,
    FinalExit,
    RestartPending(RuntimeRestartReason),
}

/// Current-head UI execution stage that panicked before it could complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum UiWindowExecutionPhase {
    Publication,
    Layout,
    Paint,
    Render,
    Present,
    Dispatch,
    PlatformTextInput,
}

/// The first irreversible runtime failure that requires a supervised restart.
///
/// The runtime preserves the first reason so diagnostics remain stable while teardown continues.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RuntimeRestartReason {
    Extension(ExtensionRestartReason),
    Quiescence(QuiescenceRestartReason),
    TaskPanicked {
        owner: OwnerId,
        task: TaskId,
    },
    TaskDriverFailed {
        owner: OwnerId,
        task: TaskId,
    },
    TaskDispatchPanicked {
        owner: OwnerId,
        task: TaskId,
    },
    SubscriptionCallbackPanicked {
        owner: OwnerId,
        subscription: SubscriptionId,
    },
    SubscriptionDriverFailed {
        owner: OwnerId,
        subscription: SubscriptionId,
    },
    PlatformCompletionDispatchPanicked {
        owner: OwnerId,
    },
    AsyncWorkAccounting {
        owner: OwnerId,
    },
    CarrierValueDropPanicked {
        owner: OwnerId,
    },
    UiPlacementWorkFailed,
    UiActionRequestDrainFailed {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiActionRuntimeFailed {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiPublicationRetirementFailed {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiPublicationPinReleasePanicked {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiPublicationHandlerCleanupPanicked {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiPublicationSubscriptionCleanupPanicked {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiFrameCarrierDropPanicked {
        owner: OwnerId,
    },
    UiWindowShutdownPanicked {
        window: ScopeId,
    },
    UiWindowExecutionPanicked {
        window: ScopeId,
        publication: WindowPublicationId,
        phase: UiWindowExecutionPhase,
    },
    UiWindowExecutionFailed {
        window: ScopeId,
        publication: WindowPublicationId,
        phase: UiWindowExecutionPhase,
        port_code: u32,
    },
    UiWindowPresentationAbandoned {
        window: ScopeId,
        publication: WindowPublicationId,
    },
    UiRuntimeAbandoned,
}

impl RuntimeRestartReason {
    pub(crate) fn owner(&self) -> Option<OwnerId> {
        match self {
            Self::Quiescence(reason) => Some(reason.owner()),
            Self::TaskPanicked { owner, .. }
            | Self::TaskDriverFailed { owner, .. }
            | Self::TaskDispatchPanicked { owner, .. }
            | Self::SubscriptionCallbackPanicked { owner, .. }
            | Self::SubscriptionDriverFailed { owner, .. }
            | Self::PlatformCompletionDispatchPanicked { owner }
            | Self::AsyncWorkAccounting { owner }
            | Self::CarrierValueDropPanicked { owner }
            | Self::UiFrameCarrierDropPanicked { owner } => Some(*owner),
            Self::Extension(_)
            | Self::UiPlacementWorkFailed
            | Self::UiActionRequestDrainFailed { .. }
            | Self::UiActionRuntimeFailed { .. }
            | Self::UiPublicationRetirementFailed { .. }
            | Self::UiPublicationPinReleasePanicked { .. }
            | Self::UiPublicationHandlerCleanupPanicked { .. }
            | Self::UiPublicationSubscriptionCleanupPanicked { .. }
            | Self::UiWindowShutdownPanicked { .. }
            | Self::UiWindowExecutionPanicked { .. }
            | Self::UiWindowExecutionFailed { .. }
            | Self::UiWindowPresentationAbandoned { .. }
            | Self::UiRuntimeAbandoned => None,
        }
    }
}

impl From<ExtensionRestartReason> for RuntimeRestartReason {
    fn from(reason: ExtensionRestartReason) -> Self {
        Self::Extension(reason)
    }
}

impl From<QuiescenceRestartReason> for RuntimeRestartReason {
    fn from(reason: QuiescenceRestartReason) -> Self {
        Self::Quiescence(reason)
    }
}

/// A user-code or typed-state operation rejected while the runtime is not dispatchable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeEntryError {
    #[error("runtime user dispatch is closed while an Extension graph commits")]
    ExtensionClosing,
    #[error("runtime user dispatch is closed because the Application is exiting")]
    FinalExit,
    #[error("runtime user dispatch is closed because a supervised restart is pending: {reason:?}")]
    RestartPending { reason: RuntimeRestartReason },
}

impl RuntimeEntryError {
    pub fn restart_reason(&self) -> Option<&RuntimeRestartReason> {
        match self {
            Self::ExtensionClosing | Self::FinalExit => None,
            Self::RestartPending { reason } => Some(reason),
        }
    }
}

/// Failure to enter or enqueue user-owned runtime work.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UserDispatchError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
}
