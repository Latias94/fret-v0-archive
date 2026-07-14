use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use fret_core::AppWindowId;

use crate::execution::DispatcherHandle;
use crate::task::dispose_panic_payload;

/// One process-lifetime wake hint for a committed driver exit or failure.
///
/// The state machine keeps a notification pending when failure precedes executor binding. Binding
/// and notification are both single-use so reentrant or concurrent terminal paths cannot publish
/// the hint twice.
pub(crate) struct ExitWakeOnce {
    state: Mutex<ExitWakeState>,
}

enum ExitWakeState {
    Unbound,
    Pending,
    Bound(ExitWakeTarget),
    Notified,
}

struct ExitWakeTarget {
    dispatcher: DispatcherHandle,
    window: Option<AppWindowId>,
}

impl ExitWakeOnce {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(ExitWakeState::Unbound),
        }
    }

    /// Bind the sole runtime notifier. Returns false only for an internal duplicate-binding bug.
    pub(crate) fn bind(&self, dispatcher: DispatcherHandle, window: Option<AppWindowId>) -> bool {
        let mut target = Some(ExitWakeTarget { dispatcher, window });
        let (accepted, notify) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match &*state {
                ExitWakeState::Unbound => {
                    *state = ExitWakeState::Bound(
                        target
                            .take()
                            .expect("an unbound exit notifier consumes one wake target"),
                    );
                    (true, None)
                }
                ExitWakeState::Pending => {
                    *state = ExitWakeState::Notified;
                    (true, target.take())
                }
                ExitWakeState::Bound(_) | ExitWakeState::Notified => (false, target.take()),
            }
        };

        if let Some(target) = notify {
            if accepted {
                target.notify_and_dispose();
            } else {
                target.dispose();
            }
        }
        accepted
    }

    /// Publish the hint after the terminal or failure state is visible.
    pub(crate) fn notify_after_commit(&self) {
        let target = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match std::mem::replace(&mut *state, ExitWakeState::Notified) {
                ExitWakeState::Unbound | ExitWakeState::Pending => {
                    *state = ExitWakeState::Pending;
                    None
                }
                ExitWakeState::Bound(target) => Some(target),
                ExitWakeState::Notified => None,
            }
        };
        if let Some(target) = target {
            target.notify_and_dispose();
        }
    }
}

impl Drop for ExitWakeOnce {
    fn drop(&mut self) {
        let state = match self.state.get_mut() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let ExitWakeState::Bound(target) = std::mem::replace(state, ExitWakeState::Notified) {
            target.dispose();
        }
    }
}

impl ExitWakeTarget {
    fn wake(&self) {
        self.dispatcher.wake(self.window);
    }

    fn notify_and_dispose(self) {
        let wake = catch_unwind(AssertUnwindSafe(|| self.wake()));
        if let Err(panic) = wake {
            discard_panic_payload(panic);
        }
        self.dispose();
    }

    fn dispose(self) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(self))) {
            discard_panic_payload(panic);
        }
    }
}

fn discard_panic_payload(panic: Box<dyn std::any::Any + Send + 'static>) {
    if std::thread::panicking() {
        std::mem::forget(panic);
        return;
    }
    let _ = dispose_panic_payload(panic);
}
