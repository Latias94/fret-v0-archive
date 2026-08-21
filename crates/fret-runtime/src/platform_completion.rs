//! Portable platform I/O completion payloads and their validated runtime envelope.

use std::fmt;

use fret_core::{
    AppWindowId, ClipboardAccessError, ExternalDropDataEvent, FileDialogDataEvent,
    FileDialogSelection,
};

use crate::owner::CodeOrigin;
use crate::restart::UserDispatchError;
use crate::{ClipboardToken, TimerToken};

/// Kernel-owned data produced by a platform operation.
///
/// Legacy hosts may transport this payload directly until their vNext migration. User-owned work
/// must wrap it in [`PlatformCompletion`] before it crosses a runtime ingress boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum PlatformCompletionPayload {
    ClipboardReadText {
        token: ClipboardToken,
        text: String,
    },
    ClipboardReadFailed {
        token: ClipboardToken,
        error: ClipboardAccessError,
    },
    ExternalDropData(ExternalDropDataEvent),
    FileDialogSelection(FileDialogSelection),
    FileDialogData(FileDialogDataEvent),
    FileDialogCanceled,
    Timer {
        token: TimerToken,
    },
}

/// An origin-bearing platform completion that may only be opened by the runtime.
///
/// OS work may be impossible to cancel. Binding its payload to the owner generation, code epoch,
/// and target window lets [`crate::Application`] reject a late result before user code can inspect
/// it, even when a backend reuses the underlying operation token.
pub struct PlatformCompletion {
    origin: CodeOrigin,
    window: AppWindowId,
    payload: PlatformCompletionPayload,
}

impl PlatformCompletion {
    pub fn for_window(
        origin: CodeOrigin,
        window: AppWindowId,
        payload: PlatformCompletionPayload,
    ) -> Self {
        Self {
            origin,
            window,
            payload,
        }
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn window(&self) -> AppWindowId {
        self.window
    }

    pub(crate) fn into_parts(self) -> (CodeOrigin, AppWindowId, PlatformCompletionPayload) {
        (self.origin, self.window, self.payload)
    }
}

impl fmt::Debug for PlatformCompletion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatformCompletion")
            .field("origin", &self.origin)
            .field("window", &self.window)
            .field("kind", &self.payload.kind())
            .finish_non_exhaustive()
    }
}

impl PlatformCompletionPayload {
    fn kind(&self) -> &'static str {
        match self {
            Self::ClipboardReadText { .. } => "clipboard_read_text",
            Self::ClipboardReadFailed { .. } => "clipboard_read_failed",
            Self::ExternalDropData(_) => "external_drop_data",
            Self::FileDialogSelection(_) => "file_dialog_selection",
            Self::FileDialogData(_) => "file_dialog_data",
            Self::FileDialogCanceled => "file_dialog_canceled",
            Self::Timer { .. } => "timer",
        }
    }
}

/// A completion rejected before its payload became observable to user code.
pub struct RejectedPlatformCompletion {
    completion: Box<PlatformCompletion>,
    reason: UserDispatchError,
}

impl RejectedPlatformCompletion {
    pub(crate) fn new(
        completion: PlatformCompletion,
        reason: impl Into<UserDispatchError>,
    ) -> Self {
        Self {
            completion: Box::new(completion),
            reason: reason.into(),
        }
    }

    pub fn origin(&self) -> CodeOrigin {
        self.completion.origin()
    }

    pub fn reason(&self) -> &UserDispatchError {
        &self.reason
    }

    /// Recover the still-sealed completion for retry after a transient runtime gate closes.
    pub fn into_completion(self) -> PlatformCompletion {
        *self.completion
    }
}

impl fmt::Debug for RejectedPlatformCompletion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RejectedPlatformCompletion")
            .field("completion", &self.completion)
            .field("reason", &self.reason)
            .finish()
    }
}

impl fmt::Display for RejectedPlatformCompletion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "platform completion from {:?} was rejected: {}",
            self.origin(),
            self.reason
        )
    }
}

impl std::error::Error for RejectedPlatformCompletion {}

/// Summary returned by one bounded host completion drain.
#[must_use = "inspect or explicitly dispose of rejected platform completions"]
#[derive(Debug)]
pub struct PlatformCompletionDrainReport {
    accepted: usize,
    rejected: Vec<RejectedPlatformCompletion>,
    remaining: usize,
    budget_exhausted: bool,
}

impl PlatformCompletionDrainReport {
    pub(crate) fn empty() -> Self {
        Self {
            accepted: 0,
            rejected: Vec::new(),
            remaining: 0,
            budget_exhausted: false,
        }
    }

    #[doc(hidden)]
    pub fn from_parts(
        accepted: usize,
        rejected: Vec<RejectedPlatformCompletion>,
        remaining: usize,
        budget_exhausted: bool,
    ) -> Self {
        Self {
            accepted,
            rejected,
            remaining,
            budget_exhausted,
        }
    }

    pub const fn accepted(&self) -> usize {
        self.accepted
    }

    pub fn rejected(&self) -> &[RejectedPlatformCompletion] {
        &self.rejected
    }

    pub fn into_rejected(self) -> Vec<RejectedPlatformCompletion> {
        self.rejected
    }

    pub const fn remaining(&self) -> usize {
        self.remaining
    }

    pub const fn budget_exhausted(&self) -> bool {
        self.budget_exhausted
    }

    pub const fn made_progress(&self) -> bool {
        self.accepted != 0 || !self.rejected.is_empty()
    }
}
