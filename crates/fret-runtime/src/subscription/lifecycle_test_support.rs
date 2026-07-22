use std::mem::ManuallyDrop;
use std::panic::panic_any;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{RawWaker, RawWakerVTable, Waker};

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
    // SAFETY: every pointer comes from Arc::into_raw. ManuallyDrop retains the source reference
    // while this function creates the distinct reference owned by the returned RawWaker.
    let state = ManuallyDrop::new(unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) });
    if state.config.clone_panics {
        panic_from_waker(&state, "panic waker clone failed");
    }
    RawWaker::new(
        Arc::into_raw(Arc::clone(&state)).cast(),
        &PANIC_WAKER_VTABLE,
    )
}

unsafe fn wake_panic_waker(data: *const ()) {
    // SAFETY: wake consumes the exact Arc reference represented by this pointer.
    let state = unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) };
    if state.config.wake_panics {
        panic_from_waker(&state, "panic waker wake failed");
    }
}

unsafe fn wake_panic_waker_by_ref(data: *const ()) {
    // SAFETY: wake_by_ref borrows the Arc reference represented by this pointer.
    let state = ManuallyDrop::new(unsafe { Arc::<PanicWakerState>::from_raw(data.cast()) });
    if state.config.wake_panics {
        panic_from_waker(&state, "panic waker wake_by_ref failed");
    }
}

unsafe fn drop_panic_waker(data: *const ()) {
    // SAFETY: drop consumes the exact Arc reference represented by this pointer.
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
    // SAFETY: the vtable owns one Arc reference per RawWaker and consumes it exactly once.
    unsafe { Waker::from_raw(raw) }
}
