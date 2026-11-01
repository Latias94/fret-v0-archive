use super::*;

use std::cell::Cell;
use std::future::{Ready, ready};
use std::rc::Rc;

use fret_core::{Event, Point, PointerEvent, Px};
use fret_render::{BorrowedSurfaceTarget, SurfaceMetrics};
use fret_runtime::lifecycle::{
    ApplicationLifecycleBootstrap, LifecycleInitialWindowRequest,
    LifecycleInitialWindowStaticBatchOpenOutcome, LifecycleInitialWindowStaticOpenOutcome,
    LifecyclePortError, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{IntoElement, View, ViewCx};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, PointerSource, SurfaceSizeWriter};
use winit::window::{WindowAttributes, WindowId};

use crate::test_support::{FrameMode, MockBackend};
use crate::{NativeEventLoopCore, NativeEventLoopDisposition};

struct Root;

impl View for Root {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        fret_ui::authoring::ElementNode::new(fret_ui::element::ElementKind::Text(
            fret_ui::element::TextProps::new("pointer queue order"),
        ))
    }
}

#[derive(Debug)]
struct Bootstrap(Option<MockBackend>);

impl RenderBackendBootstrap for Bootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(ready(Ok(self.0.take().expect("one backend"))))
    }
}

type Startup = LifecycleInitialWindowStaticBatchOpenOutcome<
    LifecycleInitialWindowRequest<Root>,
    LifecyclePortError,
>;
type Publish = fn(
    &mut ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    &[NativeInitialWindowTarget],
) -> NativeInitialWindowPublication<Startup>;
type App = NativeLifecycleApplication<Bootstrap, Publish, Startup>;

fn publish(
    lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    targets: &[NativeInitialWindowTarget],
) -> NativeInitialWindowPublication<Startup> {
    let outcome = lifecycle.open_initial_window_static_batch(
        LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                targets[0].platform_window(),
                ScopeKey::from_u128(0x26_1101_7001),
                "pointer queue order",
                None,
            ),
            Root,
        ),
        |cx| {
            let window = cx.window(0).unwrap();
            let root = cx
                .take_static_roots::<LifecycleInitialWindowRequest<Root>>()
                .unwrap();
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_static_batch(
                    authorization,
                    InitialWindowUiBatchMember::new(
                        window.platform_window(),
                        targets[0].bounds,
                        "pointer-order",
                        root,
                    ),
                    false,
                )
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x2670_0001))
        },
    );
    let disposition = match &outcome {
        LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            NativeInitialWindowPublicationDisposition::Committed {
                windows: windows.clone(),
            }
        }
        _ => panic!("the order fixture must publish"),
    };
    NativeInitialWindowPublication {
        disposition,
        value: outcome,
    }
}

fn fixture() -> (
    NativeEventLoopCore<App>,
    NativeWindowBinding,
    Rc<Cell<usize>>,
) {
    let platform = AppWindowId::default();
    let backend = MockBackend::new(0).with_render_mode(FrameMode::RebindOnce);
    let metrics_calls = Rc::clone(&backend.metrics_calls);
    let lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new())
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach order UI"));
    let (app, _) = NativeLifecycleApplication::new(
        lifecycle,
        vec![NativeLifecycleInitialWindow::new(
            platform,
            WindowAttributes::default(),
        )],
        Bootstrap(Some(backend)),
        publish as Publish,
    )
    .unwrap_or_else(|_| panic!("construct order application"));
    let mut core = NativeEventLoopCore::new(app);
    core.application_mut().take_window_open_requests();
    let binding = core
        .begin_window_install(WindowId::from_raw(700), platform)
        .unwrap();
    // SAFETY: this complete headless core owns its opaque target for the whole test.
    let lease = unsafe { core.opaque_target_lease_unchecked(binding) }.unwrap();
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    core.finish_window_install(binding, pending);
    core.poll_host_turn();
    core.poll_host_turn();
    let frame = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(frame.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(core.application().members[0].rebind.is_some());
    (core, binding, metrics_calls)
}

fn movement(x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerMoved {
        device_id: None,
        position: PhysicalPosition::new(x, y),
        primary: true,
        source: PointerSource::Mouse,
    }
}

#[test]
fn rebind_queues_each_metrics_barrier_before_its_pointer_and_ack_adds_no_duplicate() {
    let (mut core, binding, metrics_calls) = fixture();
    let scale = |scale_factor| WindowEvent::ScaleFactorChanged {
        scale_factor,
        surface_size_writer: SurfaceSizeWriter::new(std::sync::Weak::new()),
    };
    for event in [
        movement(30.0, 15.0),
        scale(1.5),
        movement(300.0, 150.0),
        WindowEvent::SurfaceResized(PhysicalSize::new(600, 450)),
        scale(2.0),
        movement(300.0, 150.0),
    ] {
        let result = core.handle_captured_window_event(binding, &event);
        assert!(!result.directive().exits());
    }
    let window = core
        .application()
        .lifecycle_window(binding.application())
        .unwrap();
    assert_eq!(metrics_calls.get(), 0, "the renderer still defers metrics");
    assert_eq!(
        core.application().frame_driver.pending_input_count(window),
        8
    );
    core.poll_host_turn();
    assert!(core.application().members[0].rebind.is_none());
    assert_eq!(metrics_calls.get(), 1, "backend metrics still coalesce");
    let events = core
        .application_mut()
        .frame_driver
        .take_window_input(window);
    assert_eq!(events.len(), 8, "acknowledgement adds no portable event");
    let point = |index| match &events[index] {
        Event::Pointer(PointerEvent::Move { position, .. }) => *position,
        _ => panic!("expected ordered pointer at {index}: {:?}", events[index]),
    };
    assert_eq!(point(0), Point::new(Px(30.0), Px(15.0)));
    assert_eq!(events[1], Event::WindowScaleFactorChanged(1.5));
    assert!(matches!(&events[2], Event::WindowResized { width, height }
        if (width.0 - 320.0 / 1.5).abs() < 0.001 && (height.0 - 200.0 / 1.5).abs() < 0.001));
    assert_eq!(point(3), Point::new(Px(200.0), Px(100.0)));
    assert_eq!(
        events[4],
        Event::WindowResized {
            width: Px(400.0),
            height: Px(300.0)
        }
    );
    assert_eq!(events[5], Event::WindowScaleFactorChanged(2.0));
    assert_eq!(
        events[6],
        Event::WindowResized {
            width: Px(300.0),
            height: Px(225.0)
        }
    );
    assert_eq!(point(7), Point::new(Px(150.0), Px(75.0)));
    for event in events {
        core.application_mut()
            .frame_driver
            .enqueue_window_event(window, event);
    }
    assert!(
        !core
            .handle_captured_window_event(binding, &WindowEvent::RedrawRequested)
            .directive()
            .exits()
    );
    assert_eq!(
        core.application().frame_driver.pending_input_count(window),
        0
    );
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
}

#[test]
fn invalid_deferred_scale_preserves_the_last_queued_barrier_before_recovery() {
    let (mut core, binding, _) = fixture();
    core.handle_captured_window_event(binding, &movement(30.0, 15.0));
    let before = core.application().members[0]
        .rebind
        .as_ref()
        .unwrap()
        .deferred_metrics;
    let result = core.handle_captured_window_event(
        binding,
        &WindowEvent::ScaleFactorChanged {
            scale_factor: f64::MIN_POSITIVE,
            surface_size_writer: SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
    );
    assert!(result.directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(
        core.application().members[0]
            .rebind
            .as_ref()
            .unwrap()
            .deferred_metrics,
        before
    );
    let window = core
        .application()
        .lifecycle_window(binding.application())
        .unwrap();
    assert_eq!(
        core.application().frame_driver.pending_input_count(window),
        1
    );
    let later = core.handle_captured_window_event(
        binding,
        &WindowEvent::PointerButton {
            device_id: None,
            state: ElementState::Pressed,
            position: PhysicalPosition::new(10.0, 10.0),
            primary: true,
            button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
        },
    );
    assert!(later.directive().exits());
    assert_eq!(
        core.application().frame_driver.pending_input_count(window),
        1
    );
}

#[test]
fn native_window_blur_queues_pointer_cancellation_before_the_single_focus_event() {
    let (mut core, binding, _) = fixture();
    core.handle_captured_window_event(
        binding,
        &WindowEvent::PointerButton {
            device_id: None,
            state: ElementState::Pressed,
            position: PhysicalPosition::new(10.0, 10.0),
            primary: true,
            button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
        },
    );
    core.handle_captured_window_event(binding, &WindowEvent::Focused(false));
    let window = core
        .application()
        .lifecycle_window(binding.application())
        .unwrap();
    let events = core
        .application_mut()
        .frame_driver
        .take_window_input(window);
    assert_eq!(
        events.len(),
        3,
        "blur must cancel the held UI stream before focus changes: {events:?}"
    );
    assert!(matches!(
        &events[0],
        Event::Pointer(PointerEvent::Down { .. })
    ));
    assert!(matches!(&events[1], Event::PointerCancel(cancel)
        if cancel.buttons.left && cancel.reason == fret_core::PointerCancelReason::WindowBlurred));
    assert_eq!(events[2], Event::WindowFocusChanged(false));
}

#[test]
fn input_budget_finishes_scale_and_logical_size_before_leaving_the_pointer_tail() {
    let (mut core, binding, _) = fixture();
    let owner = core.application_mut();
    owner.frame_driver = std::mem::take(&mut owner.frame_driver).with_input_budget(2);
    owner.set_frame_timings_enabled(true);
    for event in [
        WindowEvent::Focused(true),
        WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            surface_size_writer: SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
        movement(20.0, 20.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    core.poll_host_turn();
    assert_eq!(
        core.application_mut().take_window_redraw_requests(),
        [binding.application()],
        "consume the separately recorded rebind acknowledgement redraw"
    );
    let frame = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert!(!frame.directive().exits());
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .dispatch
            .calls,
        3,
        "the two-event geometry packet must finish in one input turn"
    );
    let window = core
        .application()
        .lifecycle_window(binding.application())
        .unwrap();
    assert_eq!(
        core.application().frame_driver.pending_input_count(window),
        1
    );
    assert_eq!(
        core.application_mut().take_window_redraw_requests(),
        [binding.application()]
    );
    core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .dispatch
            .calls,
        1
    );
    assert_eq!(
        core.application().frame_driver.pending_input_count(window),
        0
    );
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
}

#[test]
fn admitted_scale_roundtrip_invalidates_held_and_completed_clicks_without_pointer_motion() {
    let mut observations = Vec::new();
    for pending_rebind in [false, true] {
        let (mut core, binding, _) = fixture();
        if !pending_rebind {
            core.poll_host_turn();
            assert!(core.application().members[0].rebind.is_none());
        }
        let button = |button, state| WindowEvent::PointerButton {
            device_id: None,
            state,
            position: PhysicalPosition::new(12.0, 12.0),
            primary: true,
            button: winit::event::ButtonSource::Mouse(button),
        };
        let scale = |scale_factor| WindowEvent::ScaleFactorChanged {
            scale_factor,
            surface_size_writer: SurfaceSizeWriter::new(std::sync::Weak::new()),
        };
        for event in [
            button(winit::event::MouseButton::Left, ElementState::Pressed),
            button(winit::event::MouseButton::Left, ElementState::Released),
            button(winit::event::MouseButton::Right, ElementState::Pressed),
            scale(2.0),
            scale(1.0),
            button(winit::event::MouseButton::Right, ElementState::Released),
            button(winit::event::MouseButton::Left, ElementState::Pressed),
        ] {
            let result = core.handle_captured_window_event(binding, &event);
            assert!(
                !result.directive().exits(),
                "pending rebind: {pending_rebind}"
            );
        }
        let window = core
            .application()
            .lifecycle_window(binding.application())
            .unwrap();
        let events = core
            .application_mut()
            .frame_driver
            .take_window_input(window);
        let contacts: Vec<_> = events
            .into_iter()
            .filter_map(|event| match event {
                Event::Pointer(pointer @ (PointerEvent::Down { .. } | PointerEvent::Up { .. })) => {
                    Some(pointer)
                }
                _ => None,
            })
            .collect();
        observations.push((pending_rebind, contacts));
        for event in [
            button(winit::event::MouseButton::Left, ElementState::Released),
            WindowEvent::CloseRequested,
        ] {
            core.handle_captured_window_event(binding, &event);
        }
        core.poll_host_turn();
        core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    }
    assert!(
        observations.iter().all(|(_, contacts)| matches!(
            contacts.as_slice(),
            [
                PointerEvent::Down { click_count: 1, .. },
                PointerEvent::Up {
                    is_click: true,
                    click_count: 1,
                    ..
                },
                PointerEvent::Down { click_count: 1, .. },
                PointerEvent::Up {
                    is_click: false,
                    click_count: 1,
                    ..
                },
                PointerEvent::Down { click_count: 1, .. },
            ]
        )),
        "contacts by pending-rebind state: {observations:?}"
    );
}
