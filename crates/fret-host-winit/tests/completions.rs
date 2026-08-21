use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, TimerToken};
use fret_host_winit::NativeLifecyclePort;
use fret_runtime::Application;
use fret_runtime::lifecycle::ApplicationLifecycleBootstrap;
use fret_runtime::platform_completion::{PlatformCompletion, PlatformCompletionPayload};

mod support;

use support::MockBackend;

fn timer(origin: fret_runtime::owner::CodeOrigin, token: u64) -> PlatformCompletion {
    PlatformCompletion::for_window(
        origin,
        AppWindowId::default(),
        PlatformCompletionPayload::Timer {
            token: TimerToken(token),
        },
    )
}

#[test]
fn native_lifecycle_routes_completion_through_runtime_origin_admission() {
    let bootstrap = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<MockBackend>::new());
    let mut lifecycle = match bootstrap.attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(_) => panic!("UI authority attaches once"),
    };
    let origin = lifecycle.origin();
    lifecycle
        .enqueue_platform_completion(timer(origin, 11))
        .expect("native port accepts sealed completion");

    let seen = Rc::new(Cell::new(0));
    let seen_for_dispatch = Rc::clone(&seen);
    let report = lifecycle.drain_platform_completions(4, move |_, callback_origin, _, payload| {
        assert_eq!(callback_origin, origin);
        assert!(matches!(
            payload,
            PlatformCompletionPayload::Timer {
                token: TimerToken(11)
            }
        ));
        seen_for_dispatch.set(seen_for_dispatch.get() + 1);
    });

    assert_eq!(report.accepted(), 1);
    assert!(report.rejected().is_empty());
    assert_eq!(report.remaining(), 0);
    assert_eq!(seen.get(), 1);
}

#[test]
fn native_lifecycle_returns_foreign_completion_without_running_callback() {
    let foreign = Application::new();
    let bootstrap = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<MockBackend>::new());
    let mut lifecycle = match bootstrap.attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(_) => panic!("UI authority attaches once"),
    };
    lifecycle
        .enqueue_platform_completion(timer(foreign.origin(), 12))
        .expect("native port accepts sealed completion");

    let called = Rc::new(Cell::new(false));
    let called_for_dispatch = Rc::clone(&called);
    let report = lifecycle.drain_platform_completions(4, move |_, _, _, _| {
        called_for_dispatch.set(true);
    });

    assert_eq!(report.accepted(), 0);
    assert_eq!(report.rejected().len(), 1);
    assert_eq!(report.rejected()[0].origin(), foreign.origin());
    assert!(!called.get());
}
