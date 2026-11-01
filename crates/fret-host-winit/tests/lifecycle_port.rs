mod support;

#[path = "lifecycle_port/initial_health.rs"]
mod initial_health;

use fret_core::AppWindowId;
use fret_host_winit::NativeLifecyclePort;
use fret_render::SurfaceMetrics;
use fret_runtime::lifecycle::{
    ApplicationLifecycleBootstrap, LifecycleInitialWindowBatchOpenOutcome,
    LifecycleInitialWindowRequest, LifecyclePortError, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};

use support::MockBackend;

struct RootView;

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("native lifecycle root")
    }
}

#[test]
fn native_port_closes_a_lifecycle_window_before_releasing_its_target() {
    let platform_window = AppWindowId::default();
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        (),
        SurfaceMetrics::initial(320, 200),
        MockBackend::new(0),
    )
    .expect("target registration");
    port.bind_registered_target(platform_window)
        .expect("renderer bind");

    let bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut lifecycle = match bootstrap.attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(_) => panic!("UI authority must attach once"),
    };
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_13),
        "native lifecycle window",
        None,
    );
    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(request, RootView)],
        |cx| {
            let window = cx.window(0).expect("staged window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                fret_core::Rect::new(
                    fret_core::Point::new(fret_core::Px(0.0), fret_core::Px(0.0)),
                    fret_core::Size::new(fret_core::Px(320.0), fret_core::Px(200.0)),
                ),
                "native-root",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            let ui = port
                .ui_mut()
                .publish_initial_window_batch(authorization, members);
            ui.into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_70))
        },
    );
    let window = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        LifecycleInitialWindowBatchOpenOutcome::Rejected { error, .. } => {
            panic!("unexpected clean rejection: {:?}", error.cause())
        }
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => {
            panic!("unexpected startup recovery: {:?}", error.cause())
        }
    };

    assert_eq!(
        lifecycle.dispatch_window_event(
            window,
            &fret_core::Event::Timer {
                token: fret_core::TimerToken(1),
            },
        ),
        fret_runtime::lifecycle::LifecycleWindowEventOutcome::Dispatched
    );
    assert_eq!(
        lifecycle.republish_invalidated_windows(),
        fret_runtime::lifecycle::LifecycleWindowFrameOutcome::Idle
    );

    let close = lifecycle.close_window(window);
    assert!(matches!(
        close,
        fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Closed { .. }
    ));
}

#[test]
fn native_window_retirement_enters_recovery_when_presentation_blocks_release_start() {
    use fret_runtime::lifecycle::LifecycleWindowCloseOutcome;
    let platform_window = AppWindowId::default();
    let target_drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let metrics = SurfaceMetrics::initial(320, 200);
    let backend = MockBackend::new(0);
    let present_calls = backend.present_calls.clone();
    let mut port = NativeLifecyclePort::new().with_release_grace_ticks(2);
    port.register_opaque(
        platform_window,
        support::DropProbe(target_drops.clone()),
        metrics,
        backend,
    )
    .expect("target registration");
    port.bind_registered_target(platform_window)
        .expect("renderer bind");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("one UI authority"));
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_15),
        "release-start blocked native window",
        None,
    );
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(request, RootView)],
        |cx| {
            let window = cx.window(0).expect("staged Window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                fret_core::Rect::new(
                    fret_core::Point::new(fret_core::Px(0.0), fret_core::Px(0.0)),
                    fret_core::Size::new(fret_core::Px(320.0), fret_core::Px(200.0)),
                ),
                "blocked-retirement-root",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_72))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("initial root must commit"),
    };
    let _pending = lifecycle
        .with_window_target(window, |_, target| {
            let coordinates = target.renderer().coordinates().expect("live binding");
            target
                .renderer_mut()
                .render(support::frame_for(coordinates, metrics, 1))
                .expect("pending presentation")
        })
        .expect("exact published Window");

    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Pending { .. }
    ));
    assert!(!lifecycle.recovery_requested());
    assert_eq!(target_drops.get(), 0);
    assert!(
        matches!(
            lifecycle.poll_window_close(window),
            LifecycleWindowCloseOutcome::RecoveryRequired { .. }
        ),
        "published retirement must surface the original release-start deadline"
    );
    assert!(lifecycle.recovery_requested());
    assert_eq!(present_calls.get(), 0);
    assert_eq!(target_drops.get(), 0);
    drop(lifecycle);
    assert_eq!(
        target_drops.get(),
        0,
        "recovery cannot certify target disposal"
    );
}

#[test]
fn native_port_keeps_runtime_retirement_pending_until_renderer_acknowledges_release() {
    let platform_window = AppWindowId::default();
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        (),
        SurfaceMetrics::initial(320, 200),
        MockBackend::new(1),
    )
    .expect("target registration");
    port.bind_registered_target(platform_window)
        .expect("renderer bind");
    let bootstrap = ApplicationLifecycleBootstrap::new(port);
    let mut lifecycle = match bootstrap.attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(_) => panic!("UI authority must attach once"),
    };
    let request = LifecycleWindowRequest::new(
        platform_window,
        ScopeKey::from_u128(0x13_14),
        "pending native lifecycle window",
        None,
    );
    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(request, RootView)],
        |cx| {
            let window = cx.window(0).expect("staged window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                fret_core::Rect::new(
                    fret_core::Point::new(fret_core::Px(0.0), fret_core::Px(0.0)),
                    fret_core::Size::new(fret_core::Px(320.0), fret_core::Px(200.0)),
                ),
                "pending-native-root",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_71))
        },
    );
    let window = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("startup must commit"),
    };

    let first = lifecycle.close_window(window);
    assert!(matches!(
        first,
        fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Pending { .. }
    ));
    let second = lifecycle.poll_window_close(window);
    assert!(matches!(
        second,
        fret_runtime::lifecycle::LifecycleWindowCloseOutcome::Closed { .. }
    ));
}
