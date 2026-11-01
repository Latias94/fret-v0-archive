//! Mock-backed native admission regressions; these do not exercise a real GPU Device.

use super::*;

use fret_host_winit::NativeRenderError;
use fret_render::{
    BackendFailure, RenderError, SurfaceClockTick, SurfaceReleaseDeadline,
    SurfaceReleaseDisposition,
};
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{
    LifecycleRecoveryBegin, LifecycleWindowEventOutcome, LifecycleWindowFrameOutcome,
    LifecycleWindowTargetAccessError,
};
use fret_runtime::recovery::{RecoveryMode, RecoveryOutcome, RecoveryPoll, RecoveryTarget};
use fret_runtime::restart::UiWindowExecutionPhase;

struct HealthObservedView {
    activations: Rc<Cell<usize>>,
    renders: Rc<Cell<usize>>,
}

impl View for HealthObservedView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        pressable(PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        })
        .on_activate(cx.listener(|view, reason, _| {
            assert_eq!(reason, ActivateReason::Pointer);
            view.activations.set(view.activations.get() + 1);
            Ok(ActivateOutcome::none())
        }))
        .child(TextProps::new(format!(
            "health activations: {}",
            self.activations.get()
        )))
    }
}

fn pointer_click() -> [Event; 2] {
    let position = Point::new(Px(24.0), Px(24.0));
    [
        Event::Pointer(PointerEvent::Down {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_id: PointerId(1),
            pointer_type: PointerType::Mouse,
        }),
        Event::Pointer(PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_id: PointerId(1),
            pointer_type: PointerType::Mouse,
        }),
    ]
}

fn open_lifecycle_with_target_drop_probe<V: View>(
    backend: MockBackend,
    root: V,
    target_drops: Rc<Cell<usize>>,
) -> (
    ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    LifecycleWindowId,
) {
    let platform_window = AppWindowId::default();
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        platform_window,
        support::DropProbe(target_drops),
        SurfaceMetrics::initial(640, 480),
        backend,
    )
    .expect("mock target registration");
    port.bind_registered_target(platform_window)
        .expect("mock renderer bind");
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("UI authority attaches once"));
    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                platform_window,
                ScopeKey::from_u128(0x13_22),
                "native backend health",
                None,
            ),
            root,
        )],
        |cx| {
            let window = cx.window(0).expect("staged Window");
            let root = cx.take_root(0).expect("staged root");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(
                    Point::new(Px(0.0), Px(0.0)),
                    Size::new(Px(640.0), Px(480.0)),
                ),
                "native-backend-health",
                root,
            )];
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one exact UI authorization");
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_75))
        },
    );
    let window = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows[0],
        _ => panic!("the observed initial Window must commit"),
    };
    (lifecycle, window)
}

fn assert_first_failure(
    lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    window: LifecycleWindowId,
    expected: &RuntimeRestartReason,
) {
    assert!(lifecycle.recovery_requested());
    assert_eq!(
        lifecycle.with_window_target(window, |_, _| ()),
        Err(LifecycleWindowTargetAccessError::RuntimeRecovery(
            expected.clone()
        ))
    );
}

#[test]
fn reported_fatal_health_stops_frame_input_and_preserves_the_exact_pending_events() {
    for has_pending_input in [false, true] {
        let backend = MockBackend::new(0);
        let health = Rc::clone(&backend.health_mode);
        let health_calls = Rc::clone(&backend.health_calls);
        let normal_and_release_calls = [
            Rc::clone(&backend.services_calls),
            Rc::clone(&backend.create_surface_calls),
            Rc::clone(&backend.metrics_calls),
            Rc::clone(&backend.render_calls),
            Rc::clone(&backend.present_calls),
            Rc::clone(&backend.discard_calls),
            Rc::clone(&backend.begin_release_calls),
            Rc::clone(&backend.poll_release_calls),
        ];
        let activations = Rc::new(Cell::new(0));
        let renders = Rc::new(Cell::new(0));
        let target_drops = Rc::new(Cell::new(0));
        let (mut lifecycle, window) = open_lifecycle_with_target_drop_probe(
            backend,
            HealthObservedView {
                activations: Rc::clone(&activations),
                renders: Rc::clone(&renders),
            },
            Rc::clone(&target_drops),
        );
        let publication = lifecycle
            .current_window_publication(window)
            .expect("the initial publication is live");
        let initial_calls = normal_and_release_calls.each_ref().map(|calls| calls.get());
        let initial_renders = renders.get();
        assert!(initial_renders > 0);
        let initial_health_calls = health_calls.get();
        let mut frames = NativeLifecycleFrameDriver::default();
        frames.set_frame_timings_enabled(true);
        let pending: Vec<_> = if has_pending_input {
            pointer_click().into_iter().collect()
        } else {
            Vec::new()
        };
        for event in &pending {
            frames.enqueue_window_event(window, event.clone());
        }

        health.set(FrameMode::Fatal);
        let error = frames
            .drive_window(&mut lifecycle, window)
            .expect_err("reported fatal health must stop even an empty input phase");
        assert_eq!(error.phase(), NativeFramePhase::Input);
        assert_eq!(
            error.into_source(),
            NativeLifecycleFrameFailure::RecoveryRequired
        );
        assert!(health_calls.get() > initial_health_calls);
        assert_eq!(
            normal_and_release_calls.each_ref().map(|calls| calls.get()),
            initial_calls,
            "admission must stop before services, backend work, discard, or release"
        );
        assert_eq!(renders.get(), initial_renders);
        assert_eq!(activations.get(), 0);
        assert_eq!(target_drops.get(), 0);
        assert_eq!(frames.pending_input_count(window), pending.len());
        assert!(frames.last_frame_timings().is_none());
        assert!(frames.last_ui_frame_costs().is_none());
        let expected = RuntimeRestartReason::UiWindowExecutionFailed {
            window: window.scope(),
            publication,
            phase: UiWindowExecutionPhase::Dispatch,
            port_code: 0x13_0f,
        };
        assert_first_failure(&mut lifecycle, window, &expected);

        health.set(FrameMode::Accept);
        assert_eq!(
            lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(true)),
            LifecycleWindowEventOutcome::RecoveryRequired
        );
        assert!(matches!(
            lifecycle.render_window_frame(window, 2),
            LifecycleWindowRenderOutcome::RecoveryRequired
        ));
        lifecycle.request_recovery(
            RecoveryMode::NativeRestart,
            RecoveryTarget::Runtime,
            RuntimeRestartReason::UiPlacementWorkFailed,
        );
        assert_first_failure(&mut lifecycle, window, &expected);
        assert_eq!(frames.take_window_input(window), pending);
        assert_eq!(
            normal_and_release_calls.each_ref().map(|calls| calls.get()),
            initial_calls
        );
        drop(lifecycle);
        assert_eq!(target_drops.get(), 0, "fatal custody survives owner Drop");
    }
}

#[test]
fn reported_fatal_health_on_direct_dispatch_returns_typed_dispatch_recovery() {
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let health_calls = Rc::clone(&backend.health_calls);
    let services_calls = Rc::clone(&backend.services_calls);
    let render_calls = Rc::clone(&backend.render_calls);
    let present_calls = Rc::clone(&backend.present_calls);
    let activations = Rc::new(Cell::new(0));
    let renders = Rc::new(Cell::new(0));
    let (mut lifecycle, window) = open_lifecycle_with_root(
        AppWindowId::default(),
        backend,
        HealthObservedView {
            activations: Rc::clone(&activations),
            renders: Rc::clone(&renders),
        },
    );
    let publication = lifecycle.current_window_publication(window).unwrap();
    let initial_renders = renders.get();
    let initial_services = services_calls.get();
    let initial_health_calls = health_calls.get();

    health.set(FrameMode::Fatal);
    assert_eq!(
        lifecycle.dispatch_window_event(window, &pointer_click()[0]),
        LifecycleWindowEventOutcome::RecoveryRequired,
        "an early native-port failure must not become a reversible input rejection"
    );
    assert!(health_calls.get() > initial_health_calls);
    assert_eq!(services_calls.get(), initial_services);
    assert_eq!(renders.get(), initial_renders);
    assert_eq!(activations.get(), 0);
    assert_eq!(render_calls.get(), 0);
    assert_eq!(present_calls.get(), 0);
    let expected = RuntimeRestartReason::UiWindowExecutionFailed {
        window: window.scope(),
        publication,
        phase: UiWindowExecutionPhase::Dispatch,
        port_code: 0x13_0f,
    };
    assert_first_failure(&mut lifecycle, window, &expected);
    assert_eq!(
        lifecycle.republish_invalidated_window(window),
        LifecycleWindowFrameOutcome::RecoveryRequired {
            window: Some(window),
            published: 0,
        }
    );
    assert_first_failure(&mut lifecycle, window, &expected);
    assert_eq!(services_calls.get(), initial_services);
}

#[test]
fn reported_fatal_health_after_input_rejects_direct_republication_as_recovery() {
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let health_calls = Rc::clone(&backend.health_calls);
    let services_calls = Rc::clone(&backend.services_calls);
    let render_calls = Rc::clone(&backend.render_calls);
    let present_calls = Rc::clone(&backend.present_calls);
    let activations = Rc::new(Cell::new(0));
    let renders = Rc::new(Cell::new(0));
    let (mut lifecycle, window) = open_lifecycle_with_root(
        AppWindowId::default(),
        backend,
        HealthObservedView {
            activations: Rc::clone(&activations),
            renders: Rc::clone(&renders),
        },
    );
    lifecycle.begin_input_turn().expect("healthy input turn");
    for event in pointer_click() {
        assert_eq!(
            lifecycle.dispatch_window_event(window, &event),
            LifecycleWindowEventOutcome::Dispatched
        );
    }
    assert_eq!(activations.get(), 1, "the input actually dirties the View");
    assert!(!lifecycle.recovery_requested());
    let publication = lifecycle.current_window_publication(window).unwrap();
    let initial_renders = renders.get();
    let initial_services = services_calls.get();
    let initial_health_calls = health_calls.get();

    health.set(FrameMode::Fatal);
    assert_eq!(
        lifecycle.republish_invalidated_window(window),
        LifecycleWindowFrameOutcome::RecoveryRequired {
            window: Some(window),
            published: 0,
        },
        "known loss must not restore invalidations as a benign precommit rejection"
    );
    assert!(health_calls.get() > initial_health_calls);
    assert_eq!(renders.get(), initial_renders);
    assert_eq!(services_calls.get(), initial_services);
    assert_eq!(render_calls.get(), 0);
    assert_eq!(present_calls.get(), 0);
    let expected = RuntimeRestartReason::UiWindowExecutionFailed {
        window: window.scope(),
        publication,
        phase: UiWindowExecutionPhase::Publication,
        port_code: 0x13_0f,
    };
    assert_first_failure(&mut lifecycle, window, &expected);
    health.set(FrameMode::Accept);
    assert_eq!(
        lifecycle.republish_invalidated_window(window),
        LifecycleWindowFrameOutcome::RecoveryRequired {
            window: Some(window),
            published: 0,
        }
    );
    assert_first_failure(&mut lifecycle, window, &expected);
    assert_eq!(renders.get(), initial_renders);
    assert_eq!(services_calls.get(), initial_services);
}

#[test]
fn reported_fatal_health_on_direct_render_stops_before_layout_services() {
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let health_calls = Rc::clone(&backend.health_calls);
    let services_calls = Rc::clone(&backend.services_calls);
    let render_calls = Rc::clone(&backend.render_calls);
    let present_calls = Rc::clone(&backend.present_calls);
    let (mut lifecycle, window) = open_lifecycle_with_backend(AppWindowId::default(), backend);
    let publication = lifecycle.current_window_publication(window).unwrap();
    let initial_services = services_calls.get();
    let initial_health_calls = health_calls.get();

    health.set(FrameMode::Fatal);
    assert!(matches!(
        lifecycle.render_window_frame(window, 1),
        LifecycleWindowRenderOutcome::RecoveryRequired
    ));
    assert!(health_calls.get() > initial_health_calls);
    assert_eq!(
        services_calls.get(),
        initial_services,
        "direct rendering must check health before borrowing layout or paint services"
    );
    assert_eq!(render_calls.get(), 0);
    assert_eq!(present_calls.get(), 0);
    let expected = RuntimeRestartReason::UiWindowExecutionFailed {
        window: window.scope(),
        publication,
        phase: UiWindowExecutionPhase::Render,
        port_code: 0x13_0f,
    };
    assert_first_failure(&mut lifecycle, window, &expected);
    assert_eq!(
        lifecycle.dispatch_window_event(window, &Event::WindowFocusChanged(true)),
        LifecycleWindowEventOutcome::RecoveryRequired
    );
    assert_first_failure(&mut lifecycle, window, &expected);
    assert_eq!(services_calls.get(), initial_services);
}

#[test]
fn fatal_quarantine_keeps_cleanup_services_and_retains_the_unacknowledged_target() {
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let services_calls = Rc::clone(&backend.services_calls);
    let begin_release_calls = Rc::clone(&backend.begin_release_calls);
    let poll_release_calls = Rc::clone(&backend.poll_release_calls);
    let render_calls = Rc::clone(&backend.render_calls);
    let present_calls = Rc::clone(&backend.present_calls);
    let target_drops = Rc::new(Cell::new(0));
    let (mut lifecycle, window) =
        open_lifecycle_with_target_drop_probe(backend, RootView, Rc::clone(&target_drops));
    let publication = lifecycle.current_window_publication(window).unwrap();
    lifecycle
        .with_window_target(window, |_, target| {
            let driver = target.renderer_mut();
            let services = driver.services();
            let namespace = services as *mut dyn fret_render::RenderServicePort as *mut ();
            let (blob, _) = services.ui().text().prepare(
                &fret_core::TextInput::plain("mock cleanup resource", Default::default()),
                Default::default(),
            );
            let before_failure = services_calls.get();

            health.set(FrameMode::Fatal);
            assert!(matches!(
                driver.check_health(),
                Err(NativeRenderError::Render(RenderError::Backend {
                    failure: BackendFailure::Fatal,
                    ..
                }))
            ));
            assert_eq!(services_calls.get(), before_failure);
            assert!(!driver.is_bound());
            assert!(!driver.can_drop_target());

            let services = driver.services();
            assert_eq!(
                services as *mut dyn fret_render::RenderServicePort as *mut (), namespace,
                "cleanup borrows the original backend service namespace"
            );
            services.ui().text().release(blob);
            assert_eq!(services_calls.get(), before_failure + 1);
            assert!(
                driver
                    .begin_release(
                        SurfaceReleaseDisposition::CloseTarget,
                        SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
                        SurfaceClockTick::new(0),
                    )
                    .is_err()
            );
            assert!(matches!(
                driver.poll_release(SurfaceClockTick::new(1)),
                std::task::Poll::Ready(Err(_))
            ));
            assert!(
                !driver.release_complete(),
                "quarantine is not a close acknowledgement"
            );
            assert!(!driver.can_drop_target());
        })
        .expect("the exact live target owns the first health observation");
    assert_eq!(begin_release_calls.get(), 0);
    assert_eq!(poll_release_calls.get(), 0);
    assert_eq!(target_drops.get(), 0);
    assert!(matches!(
        lifecycle.render_window_frame(window, 1),
        LifecycleWindowRenderOutcome::RecoveryRequired
    ));
    let expected = RuntimeRestartReason::UiWindowExecutionFailed {
        window: window.scope(),
        publication,
        phase: UiWindowExecutionPhase::Render,
        port_code: 0x13_0f,
    };
    assert_first_failure(&mut lifecycle, window, &expected);
    let before_cleanup = services_calls.get();
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::RecoveryRequired {
            window: blocked,
            closed: false,
            ..
        } if blocked == window
    ));
    assert!(
        services_calls.get() > before_cleanup,
        "explicit lifecycle retirement still reaches the original cleanup services"
    );
    assert_eq!(begin_release_calls.get(), 0);
    assert_eq!(poll_release_calls.get(), 0);
    assert_eq!(render_calls.get(), 0);
    assert_eq!(present_calls.get(), 0);
    assert_eq!(target_drops.get(), 0);
    assert_first_failure(&mut lifecycle, window, &expected);

    let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
        LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        LifecycleRecoveryBegin::Continue(_) => panic!("fatal health requires typed recovery"),
    };
    for _ in 0..32 {
        match recovery.poll() {
            RecoveryPoll::Pending { .. } => {}
            RecoveryPoll::Outcome(outcome) => {
                match *outcome {
                    RecoveryOutcome::RetainedAtProcessBoundary {
                        mode,
                        target,
                        first_failure,
                        shutdown,
                        ..
                    } => {
                        assert_eq!(mode, RecoveryMode::NativeRestart);
                        assert_eq!(target, RecoveryTarget::Runtime);
                        assert_eq!(first_failure, expected);
                        assert_eq!(shutdown.blocked_windows(), 1);
                    }
                    _ => panic!("an unacknowledged fatal binding must remain retained"),
                }
                drop(recovery);
                assert_eq!(target_drops.get(), 0);
                assert_eq!(begin_release_calls.get(), 0);
                assert_eq!(poll_release_calls.get(), 0);
                assert_eq!(render_calls.get(), 0);
                assert_eq!(present_calls.get(), 0);
                return;
            }
        }
    }
    panic!("mock fatal-health recovery did not reach its retained process boundary");
}
