//! Root-neutral, bounded initial-target input and typed one-shot publication custody.

use std::cell::RefCell;
use std::rc::Rc;

use fret_core::{AppWindowId, Rect};
use fret_render::{RenderBackendBootstrap, SurfaceMetrics};
use fret_runtime::lifecycle::LifecycleWindowId;
use winit::window::WindowAttributes;

use crate::event_loop::NativeWindowOpenRequest;
use crate::lifecycle_application::NativeLifecycleApplicationOwner;
use crate::window_registry::NativeWindowBinding;

/// One native target description. Concrete roots remain in composition's continuation.
#[doc(hidden)]
#[derive(Debug)]
pub struct NativeLifecycleInitialWindow {
    request: Option<NativeWindowOpenRequest>,
    platform_window: AppWindowId,
}

impl NativeLifecycleInitialWindow {
    pub fn new(platform_window: AppWindowId, attributes: WindowAttributes) -> Self {
        Self {
            request: Some(NativeWindowOpenRequest::new(platform_window, attributes)),
            platform_window,
        }
    }

    pub const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    pub(crate) fn take_open_request(&mut self) -> Option<NativeWindowOpenRequest> {
        self.request.take()
    }
}

/// Exact, ordered target coordinates lent only for the initial publication call.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct NativeInitialWindowTarget {
    pub binding: NativeWindowBinding,
    pub metrics: SurfaceMetrics,
    pub bounds: Rect,
}

impl NativeInitialWindowTarget {
    pub fn platform_window(&self) -> AppWindowId {
        self.binding.application()
    }
}

/// Host control projection of a composition-owned, concrete startup result.
#[doc(hidden)]
#[derive(Debug)]
pub enum NativeInitialWindowPublicationDisposition {
    Committed { windows: Vec<LifecycleWindowId> },
    Rejected,
    RecoveryRequired { windows: Vec<LifecycleWindowId> },
}

/// The value retains the complete typed runtime/facade result, including rejected roots.
#[doc(hidden)]
#[must_use = "the native owner must retain the concrete startup result"]
pub struct NativeInitialWindowPublication<T> {
    pub disposition: NativeInitialWindowPublicationDisposition,
    pub value: T,
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeInitialWindowFailure {
    InvalidFamily,
    LifecycleUnavailable,
    TargetBootstrap,
    TargetInstall,
    InvalidMetrics,
    PublicationProtocol,
    PublicationPanicked,
    TargetRelease,
    WindowClosedBeforePublication,
    HostWindowRequest,
}

/// Native target disposition only; runtime final exit remains a consuming integration step.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeInitialWindowCleanup {
    Live,
    Pending,
    Released,
    RetainedForRecovery,
}

/// One terminal handback. An uncalled continuation still owns its original concrete inputs.
#[doc(hidden)]
#[must_use = "startup custody must be observed or returned to composition"]
pub enum NativeInitialWindowStartupOutcome<F, T> {
    Uncalled {
        continuation: F,
        failure: NativeInitialWindowFailure,
        cleanup: NativeInitialWindowCleanup,
    },
    Completed {
        value: T,
        cleanup: NativeInitialWindowCleanup,
    },
    Panicked {
        cleanup: NativeInitialWindowCleanup,
    },
}

pub(crate) struct NativeInitialWindowStartupState<S: RenderBackendBootstrap, F, T> {
    pub continuation: Option<F>,
    pub value: Option<T>,
    pub failure: Option<NativeInitialWindowFailure>,
    pub invoked: bool,
    pub panicked: bool,
    pub settled: bool,
    pub loop_exited: bool,
    pub cleanup: NativeInitialWindowCleanup,
    pub owner: Option<NativeLifecycleApplicationOwner<S>>,
}

impl<S: RenderBackendBootstrap, F, T> Drop for NativeInitialWindowStartupState<S, F, T> {
    fn drop(&mut self) {
        // An abandoned return slot is not evidence that startup code may run its destructors.
        // Composition explicitly takes custody before applying its own teardown policy.
        if let Some(continuation) = self.continuation.take() {
            std::mem::forget(continuation);
        }
        if let Some(value) = self.value.take() {
            std::mem::forget(value);
        }
        if let Some(owner) = self.owner.take() {
            std::mem::forget(owner);
        }
    }
}

/// Framework-owned typed return slot surviving a consuming event-loop runner.
///
/// Keep this handle outside `run_app`. Handler destruction transfers the same lifecycle and
/// native custody into this slot. Neither handback certifies Resource/Extension teardown.
#[doc(hidden)]
pub struct NativeInitialWindowStartup<S: RenderBackendBootstrap, F, T> {
    pub(crate) state: Rc<RefCell<NativeInitialWindowStartupState<S, F, T>>>,
}

impl<S: RenderBackendBootstrap, F, T> Clone for NativeInitialWindowStartup<S, F, T> {
    fn clone(&self) -> Self {
        Self {
            state: Rc::clone(&self.state),
        }
    }
}

impl<S: RenderBackendBootstrap, F, T> NativeInitialWindowStartup<S, F, T> {
    pub(crate) fn new(continuation: F) -> Self {
        Self {
            state: Rc::new(RefCell::new(NativeInitialWindowStartupState {
                continuation: Some(continuation),
                value: None,
                failure: None,
                invoked: false,
                panicked: false,
                settled: false,
                loop_exited: false,
                cleanup: NativeInitialWindowCleanup::Pending,
                owner: None,
            })),
        }
    }

    pub fn cleanup(&self) -> NativeInitialWindowCleanup {
        self.state.borrow().cleanup
    }

    pub fn failure(&self) -> Option<NativeInitialWindowFailure> {
        self.state.borrow().failure
    }

    /// Move the sole lifecycle and all native bootstrap/failure custody out after handler Drop.
    /// The returned owner has no link back to this slot; no callback or destructor runs here.
    pub fn take_owner(&self) -> Option<NativeLifecycleApplicationOwner<S>> {
        self.state.borrow_mut().owner.take()
    }

    pub fn take(&self) -> Option<NativeInitialWindowStartupOutcome<F, T>> {
        let (value, continuation, panicked, failure, cleanup) = {
            let mut state = self.state.borrow_mut();
            if !state.settled || !state.loop_exited {
                return None;
            }
            (
                state.value.take(),
                state.continuation.take(),
                std::mem::take(&mut state.panicked),
                state.failure,
                state.cleanup,
            )
        };
        if let Some(value) = value {
            Some(NativeInitialWindowStartupOutcome::Completed { value, cleanup })
        } else if let Some(continuation) = continuation {
            Some(NativeInitialWindowStartupOutcome::Uncalled {
                continuation,
                failure: failure.expect("uncalled terminal startup has a failure"),
                cleanup,
            })
        } else if panicked {
            Some(NativeInitialWindowStartupOutcome::Panicked { cleanup })
        } else {
            None
        }
    }
}
