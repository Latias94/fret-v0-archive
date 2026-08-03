#![allow(dead_code)]

use std::mem::ManuallyDrop;
use std::panic::panic_any;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Poll, RawWaker, RawWakerVTable, Waker};
use std::time::Duration;

use fret_runtime::execution::{DispatchPriority, Dispatcher, Runnable};
use fret_runtime::task::{TaskCancellation, TaskTicket};
use fret_runtime::window_publication::{PreparedWindowPublication, WindowPublicationActivation};
use fret_runtime::{
    Application, Cascade, ExecCapabilities, Extension, ExtensionCommit, ExtensionError,
    ExtensionId, ExtensionTransaction, RejectedExtensions,
};

/// Test-only publication lane for the backend-free runtime integration suite.
///
/// `fret-runtime` has no dependency on `fret-ui`; these tests cannot construct the sibling
/// code-bearing UI product that requires an external retention receipt.
pub trait PublishCodeFreeForTest<'app> {
    /// # Safety
    ///
    /// No code-bearing sibling product associated with this publication may remain outside the
    /// runtime census.
    unsafe fn publish_code_free_for_test(self) -> WindowPublicationActivation<'app>;
}

impl<'app> PublishCodeFreeForTest<'app> for PreparedWindowPublication<'app, '_> {
    unsafe fn publish_code_free_for_test(self) -> WindowPublicationActivation<'app> {
        // SAFETY: this integration crate constructs runtime products only; it has no sibling
        // code-bearing UI product outside the runtime census.
        unsafe { self.publish_code_free() }
    }
}

#[derive(Default)]
struct InlineTaskDispatcher;

// SAFETY: the dispatcher is test-only process code, retains no runnable, and executes no code after
// the caller has synchronously run or dropped the returned runnable.
unsafe impl Dispatcher for InlineTaskDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

pub fn run_task_inline<T, F>(ticket: TaskTicket<T>, task: F)
where
    T: Send + 'static,
    F: FnOnce(TaskCancellation) -> T + Send + 'static,
{
    ticket.into_runnable(task, Arc::new(InlineTaskDispatcher), None)();
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PanicWakerConfig {
    pub clone_panics: bool,
    pub wake_panics: bool,
    pub drop_panics: usize,
    pub payload_drop_panics: bool,
}

struct PanicWakerState {
    config: PanicWakerConfig,
    remaining_drop_panics: AtomicUsize,
}

struct PanicPayloadDrop;

impl Drop for PanicPayloadDrop {
    fn drop(&mut self) {
        panic!("panic waker payload drop failed");
    }
}

fn panic_from_waker(state: &PanicWakerState, message: &'static str) -> ! {
    if state.config.payload_drop_panics {
        panic_any(PanicPayloadDrop);
    }
    panic!("{message}");
}

fn consume_drop_panic(state: &PanicWakerState) -> bool {
    let mut remaining = state.remaining_drop_panics.load(Ordering::Acquire);
    while remaining != 0 {
        match state.remaining_drop_panics.compare_exchange_weak(
            remaining,
            remaining - 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(current) => remaining = current,
        }
    }
    false
}

unsafe fn clone_panic_waker(data: *const ()) -> RawWaker {
    // SAFETY: every data pointer in this vtable comes from Arc::into_raw below. ManuallyDrop keeps
    // the source Waker's strong reference alive while a distinct reference is cloned.
    let state = ManuallyDrop::new(unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) });
    if state.config.clone_panics {
        panic_from_waker(&state, "panic waker clone failed");
    }
    let cloned = Arc::clone(&state);
    RawWaker::new(Arc::into_raw(cloned).cast(), &PANIC_WAKER_VTABLE)
}

unsafe fn wake_panic_waker(data: *const ()) {
    // SAFETY: wake consumes exactly the strong reference represented by this data pointer.
    let state = unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) };
    if state.config.wake_panics {
        panic_from_waker(&state, "panic waker wake failed");
    }
}

unsafe fn wake_panic_waker_by_ref(data: *const ()) {
    // SAFETY: wake_by_ref borrows the strong reference represented by this data pointer.
    let state = ManuallyDrop::new(unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) });
    if state.config.wake_panics {
        panic_from_waker(&state, "panic waker wake_by_ref failed");
    }
}

unsafe fn drop_panic_waker(data: *const ()) {
    // SAFETY: drop consumes exactly the strong reference represented by this data pointer.
    let state = unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) };
    if consume_drop_panic(&state) {
        panic_from_waker(&state, "panic waker drop failed");
    }
}

static PANIC_WAKER_VTABLE: RawWakerVTable = RawWakerVTable::new(
    clone_panic_waker,
    wake_panic_waker,
    wake_panic_waker_by_ref,
    drop_panic_waker,
);

pub fn panic_waker(config: PanicWakerConfig) -> Waker {
    let state = Arc::new(PanicWakerState {
        config,
        remaining_drop_panics: AtomicUsize::new(config.drop_panics),
    });
    let raw = RawWaker::new(Arc::into_raw(state).cast(), &PANIC_WAKER_VTABLE);
    // SAFETY: the vtable preserves one Arc strong reference per RawWaker and consumes it exactly
    // once through wake or drop.
    unsafe { Waker::from_raw(raw) }
}

pub fn poll_immediate(
    app: &mut Application,
    transaction: &mut ExtensionTransaction,
) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
    match app.poll_extension_transaction(transaction) {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("test transaction unexpectedly requires another driver turn"),
    }
}

pub fn replace(
    app: &mut Application,
    extension: Extension,
) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
    let mut transaction = app.begin_replace_extension(extension)?;
    poll_immediate(app, &mut transaction)
}

pub fn uninstall(
    app: &mut Application,
    extension: ExtensionId,
) -> Result<ExtensionCommit, ExtensionError> {
    let mut transaction = app.begin_uninstall_extension(extension)?;
    poll_immediate(app, &mut transaction).map_err(|rejected| rejected.reason().clone())
}

pub fn uninstall_cascade(
    app: &mut Application,
    extension: ExtensionId,
    cascade: Cascade,
) -> Result<ExtensionCommit, ExtensionError> {
    let mut transaction = app.begin_uninstall_extension_cascade(extension, cascade)?;
    poll_immediate(app, &mut transaction).map_err(|rejected| rejected.reason().clone())
}
