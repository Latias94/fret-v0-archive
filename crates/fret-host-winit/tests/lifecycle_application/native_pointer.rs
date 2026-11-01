use super::*;
use std::cell::RefCell;

use fret_core::Px;
use fret_ui::ParentElement;
use fret_ui::action::ActivateReason;
use fret_ui::authoring::{ActionFailure, ActivateOutcome, TextEdit, pressable, text_input};
use fret_ui::element::{
    ColumnProps, ElementKind, LayoutStyle, Length, PressableProps, SizeStyle, TextInputProps,
};
use winit::dpi::PhysicalPosition;
use winit::event::{
    ButtonSource, ElementState, Ime, KeyEvent, MouseButton, PointerKind, PointerSource,
};
use winit::keyboard::{Key, KeyCode, KeyLocation, PhysicalKey};
use winit::window::ImeRequest;

struct NativeControls {
    value: String,
    edits: Rc<RefCell<Vec<String>>>,
    activations: Rc<Cell<usize>>,
}

fn control_layout() -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Px(Px(120.0)),
            height: Length::Px(Px(40.0)),
            ..Default::default()
        },
        ..Default::default()
    }
}

impl View for NativeControls {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut field = TextInputProps::controlled(self.value.clone());
        field.layout = control_layout();
        fret_ui::authoring::ElementNode::new(ElementKind::Column(ColumnProps::default()))
            .child(
                pressable(PressableProps {
                    layout: control_layout(),
                    ..Default::default()
                })
                .on_activate(cx.listener(|view, reason, _| {
                    assert_eq!(reason, ActivateReason::Pointer);
                    view.activations.set(view.activations.get() + 1);
                    Ok(ActivateOutcome::none())
                }))
                .child(TextProps::new("Activate")),
            )
            .child(
                text_input(field).on_edit(cx.listener(|view, edit: TextEdit, _| {
                    if edit.previous.as_ref() != view.value {
                        return Err(ActionFailure::new(
                            "native-pointer.stale",
                            "The controlled field value changed",
                        ));
                    }
                    view.value = edit.value;
                    view.edits.borrow_mut().push(view.value.clone());
                    Ok(())
                })),
            )
    }
}

fn entered(x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerEntered {
        device_id: None,
        position: PhysicalPosition::new(x, y),
        primary: true,
        kind: PointerKind::Mouse,
    }
}

fn moved(x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerMoved {
        device_id: None,
        position: PhysicalPosition::new(x, y),
        primary: true,
        source: PointerSource::Mouse,
    }
}

fn button(state: ElementState, x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerButton {
        device_id: None,
        state,
        position: PhysicalPosition::new(x, y),
        primary: true,
        button: ButtonSource::Mouse(MouseButton::Left),
    }
}

fn text_key(text: &str) -> WindowEvent {
    WindowEvent::KeyboardInput {
        device_id: None,
        event: KeyEvent {
            physical_key: PhysicalKey::Code(KeyCode::KeyA),
            logical_key: Key::Character("a".into()),
            text: Some(text.into()),
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: Some(text.into()),
            key_without_modifiers: Key::Character("a".into()),
        },
        is_synthetic: false,
    }
}

fn frame<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) {
    let turn = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(turn.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(!turn.directive().exits());
}

fn sync_ime<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) -> Vec<ImeRequest> {
    let mut requests = Vec::new();
    let directive = core
        .application_mut()
        .sync_window_ime(binding, true, &mut |request| {
            requests.push(request);
            Ok(())
        });
    assert!(!directive.exits());
    requests
}

#[test]
fn native_mouse_button_positions_focus_the_scaled_field_before_text_and_ime_commit() {
    for scale in [1.5, 2.0] {
        let edits = Rc::new(RefCell::new(Vec::new()));
        let activations = Rc::new(Cell::new(0));
        let platform = application(360);
        let request = LifecycleWindowRequest::new(
            platform,
            ScopeKey::from_u128(0x26_11_03_01),
            "scaled native pointer focus",
            None,
        );
        let (bootstrap, _) = ObservedBootstrap::new(0);
        let app = single_application(
            request,
            NativeControls {
                value: String::new(),
                edits: Rc::clone(&edits),
                activations: Rc::clone(&activations),
            },
            bootstrap,
        );
        let mut core = NativeEventLoopCore::new(app);
        assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
        let binding = core.begin_window_install(native(360), platform).unwrap();
        let lease = opaque_target_lease(&core, binding).unwrap();
        let metrics = SurfaceMetrics::new(
            SurfaceMetricsRevision::first(),
            640,
            400,
            scale,
            RenderTargetColorSpace::Srgb,
            true,
        )
        .unwrap();
        let pending =
            core.application_mut()
                .begin_opaque_window_install(binding, lease, (), metrics);
        core.finish_window_install(binding, pending);
        core.poll_host_turn();
        core.poll_host_turn();
        frame(&mut core, binding);
        assert!(sync_ime(&mut core, binding).is_empty());

        // Layout puts the button at y=0..40 and the field at y=40..80 DIP. Both an
        // unscaled point and a twice-divided point miss the field at either tested scale.
        // Enter is over the button: Down/Up must use their own position without a Move.
        for event in [
            WindowEvent::Focused(true),
            entered(16.0 * scale, 16.0 * scale),
            button(ElementState::Pressed, 16.0 * scale, 56.0 * scale),
            button(ElementState::Released, 16.0 * scale, 56.0 * scale),
            text_key("a"),
        ] {
            let turn = core.handle_captured_window_event(binding, &event);
            assert_eq!(
                turn.disposition(),
                NativeEventLoopDisposition::EventDispatched
            );
            assert!(!turn.directive().exits());
        }
        assert!(edits.borrow().is_empty(), "native callbacks only enqueue");
        assert_eq!(activations.get(), 0);
        assert!(sync_ime(&mut core, binding).is_empty());
        frame(&mut core, binding);
        assert_eq!(*edits.borrow(), ["a"], "scale {scale}");
        assert_eq!(
            activations.get(),
            0,
            "the button must not receive the click"
        );
        assert!(matches!(
            sync_ime(&mut core, binding).as_slice(),
            [ImeRequest::Enable(_)]
        ));

        for event in [
            WindowEvent::Ime(Ime::Enabled),
            WindowEvent::Ime(Ime::Preedit("拼".into(), Some((0, 3)))),
            WindowEvent::Ime(Ime::Commit("界".into())),
        ] {
            core.handle_captured_window_event(binding, &event);
        }
        assert_eq!(*edits.borrow(), ["a"]);
        frame(&mut core, binding);
        assert_eq!(*edits.borrow(), ["a", "a界"]);
        assert_eq!(activations.get(), 0);
        assert!(!core.application().recovery_requested());
        core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
        core.poll_host_turn();
        core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    }
}

#[test]
fn native_mouse_leave_blur_and_returning_drag_do_not_activate_a_held_pressable() {
    let edits = Rc::new(RefCell::new(Vec::new()));
    let activations = Rc::new(Cell::new(0));
    let platform = application(361);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_03_02),
        "native pointer cancellation",
        None,
    );
    let (bootstrap, _) = ObservedBootstrap::new(0);
    let app = single_application(
        request,
        NativeControls {
            value: String::new(),
            edits: Rc::clone(&edits),
            activations: Rc::clone(&activations),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let binding = core.begin_window_install(native(361), platform).unwrap();
    let lease = opaque_target_lease(&core, binding).unwrap();
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    core.finish_window_install(binding, pending);
    core.poll_host_turn();
    core.poll_host_turn();
    frame(&mut core, binding);

    for event in [
        WindowEvent::Focused(true),
        entered(16.0, 16.0),
        button(ElementState::Pressed, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert_eq!(activations.get(), 0);
    for event in [
        WindowEvent::PointerLeft {
            device_id: None,
            position: None,
            primary: true,
            kind: PointerKind::Mouse,
        },
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    assert_eq!(activations.get(), 0);
    frame(&mut core, binding);
    assert_eq!(activations.get(), 0, "leaving cancels the held press");

    for event in [
        entered(16.0, 16.0),
        button(ElementState::Pressed, 16.0, 16.0),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    assert_eq!(activations.get(), 0, "activation waits for RedrawRequested");
    frame(&mut core, binding);
    assert_eq!(activations.get(), 1, "a fresh click after Leave works");

    core.handle_captured_window_event(binding, &button(ElementState::Pressed, 16.0, 16.0));
    frame(&mut core, binding);
    assert_eq!(activations.get(), 1);
    for event in [
        WindowEvent::Focused(false),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert_eq!(activations.get(), 1, "blur cancels the held press");
    for event in [
        WindowEvent::Focused(true),
        entered(16.0, 16.0),
        button(ElementState::Pressed, 16.0, 16.0),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert_eq!(activations.get(), 2, "a fresh click after blur works");

    // Keep a focused text session before dragging the sibling button. A non-click release
    // must preserve focus as well as suppress activation.
    for event in [
        button(ElementState::Pressed, 16.0, 56.0),
        button(ElementState::Released, 16.0, 56.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert!(matches!(
        sync_ime(&mut core, binding).as_slice(),
        [ImeRequest::Enable(_)]
    ));

    core.handle_captured_window_event(binding, &button(ElementState::Pressed, 16.0, 16.0));
    frame(&mut core, binding);
    // The excursion stays inside the Window and returns to the Down point. The native Up's
    // non-click qualification must prevent activation even though its final hit is the button.
    for event in [
        moved(180.0, 16.0),
        moved(16.0, 16.0),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    assert_eq!(activations.get(), 2);
    frame(&mut core, binding);
    assert_eq!(activations.get(), 2, "returning from a drag is not a click");
    assert!(
        sync_ime(&mut core, binding).is_empty(),
        "a non-click release must not take the field focus"
    );
    for event in [
        button(ElementState::Pressed, 16.0, 16.0),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert_eq!(activations.get(), 3, "a fresh click after the drag works");
    assert!(matches!(
        sync_ime(&mut core, binding).as_slice(),
        [ImeRequest::Disable]
    ));
    // A scale excursion invalidates the held click even when it returns before the next
    // pointer callback. Comparing only the Down and Up scale would miss this transition.
    for event in [
        button(ElementState::Pressed, 16.0, 16.0),
        WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
        WindowEvent::ScaleFactorChanged {
            scale_factor: 1.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
        button(ElementState::Released, 16.0, 16.0),
    ] {
        let turn = core.handle_captured_window_event(binding, &event);
        assert!(!turn.directive().exits());
    }
    assert_eq!(activations.get(), 3, "native callbacks only enqueue");
    frame(&mut core, binding);
    assert_eq!(
        activations.get(),
        3,
        "a scale roundtrip invalidates the held click"
    );
    for event in [
        button(ElementState::Pressed, 16.0, 16.0),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert_eq!(
        activations.get(),
        4,
        "a fresh click after the scale roundtrip works"
    );
    assert!(edits.borrow().is_empty());
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
}

#[test]
fn native_mouse_uses_deferred_scale_and_waits_for_a_fresh_frame_after_rebind_ack() {
    let edits = Rc::new(RefCell::new(Vec::new()));
    let activations = Rc::new(Cell::new(0));
    let platform = application(362);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_03_03),
        "native pointer deferred scale",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::new(0);
    let app = single_application(
        request,
        NativeControls {
            value: String::new(),
            edits: Rc::clone(&edits),
            activations: Rc::clone(&activations),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let binding = core.begin_window_install(native(362), platform).unwrap();
    let lease = opaque_target_lease(&core, binding).unwrap();
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(640, 400),
    );
    core.finish_window_install(binding, pending);
    core.poll_host_turn();
    core.poll_host_turn();
    frame(&mut core, binding);
    assert_eq!(signals.present_calls.get(), 1);

    // Calibrate field focus against successful layout before starting the rebind journey.
    for event in [
        WindowEvent::Focused(true),
        entered(16.0, 16.0),
        button(ElementState::Pressed, 16.0, 56.0),
        button(ElementState::Released, 16.0, 56.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert!(matches!(
        sync_ime(&mut core, binding).as_slice(),
        [ImeRequest::Enable(_)]
    ));
    for event in [
        button(ElementState::Pressed, 16.0, 16.0),
        button(ElementState::Released, 16.0, 16.0),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    frame(&mut core, binding);
    assert_eq!(activations.get(), 1);
    assert_eq!(sync_ime(&mut core, binding), [ImeRequest::Disable]);

    let presented = signals.present_calls.get();
    signals.render_mode.set(FrameMode::RebindRequired);
    frame(&mut core, binding);
    let rendered = signals.render_calls.get();
    assert_eq!(signals.present_calls.get(), presented);
    signals.render_mode.set(FrameMode::Accept);
    let metrics_calls = signals.metrics_calls.get();
    for event in [
        WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
        entered(32.0, 32.0),
        button(ElementState::Pressed, 32.0, 112.0),
        button(ElementState::Released, 32.0, 112.0),
        text_key("retained"),
    ] {
        let turn = core.handle_captured_window_event(binding, &event);
        assert_eq!(
            turn.disposition(),
            NativeEventLoopDisposition::EventDispatched
        );
        assert!(!turn.directive().exits());
    }
    // (32,112) physical hits only the field's (16,56) DIP at the deferred 2x basis;
    // the old 1x basis misses, and dividing twice hits the button instead.
    assert!(edits.borrow().is_empty());
    assert_eq!(activations.get(), 1);
    assert_eq!(signals.metrics_calls.get(), metrics_calls);
    assert!(sync_ime(&mut core, binding).is_empty());
    frame(&mut core, binding);
    assert_eq!(signals.render_calls.get(), rendered);
    assert_eq!(signals.present_calls.get(), presented);
    assert!(
        edits.borrow().is_empty(),
        "pending rebind cannot drain input"
    );

    assert!(!core.poll_host_turn().directive().exits());
    assert_eq!(signals.metrics_calls.get(), metrics_calls + 1);
    assert_eq!(signals.last_metrics.get().unwrap().scale_factor(), 2.0);
    assert_eq!(signals.render_calls.get(), rendered);
    assert_eq!(signals.present_calls.get(), presented);
    assert!(edits.borrow().is_empty(), "ack alone cannot deliver input");
    assert_eq!(activations.get(), 1);
    assert!(sync_ime(&mut core, binding).is_empty());

    frame(&mut core, binding);
    assert_eq!(signals.render_calls.get(), rendered + 1);
    assert_eq!(signals.present_calls.get(), presented + 1);
    assert_eq!(*edits.borrow(), ["retained"]);
    assert_eq!(activations.get(), 1);
    assert!(matches!(
        sync_ime(&mut core, binding).as_slice(),
        [ImeRequest::Enable(_)]
    ));
    for event in [
        WindowEvent::Ime(Ime::Enabled),
        WindowEvent::Ime(Ime::Commit("界".into())),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    assert_eq!(*edits.borrow(), ["retained"]);
    frame(&mut core, binding);
    assert_eq!(*edits.borrow(), ["retained", "retained界"]);
    assert_eq!(activations.get(), 1, "queued clicks must not be replayed");
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
}

#[test]
fn native_mouse_streams_are_window_scoped_and_closed_bindings_cannot_enqueue() {
    let bootstrap = FamilyBootstrap {
        members: [
            (MockBackend::new(0), Rc::new(Cell::new(true)), false),
            (MockBackend::new(0), Rc::new(Cell::new(true)), false),
        ]
        .into(),
    };
    let app = pair_application(
        bootstrap,
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        false,
    );
    let mut core = NativeEventLoopCore::new(app);
    core.application_mut().set_frame_timings_enabled(true);
    core.application_mut().take_window_open_requests();
    let first = core
        .begin_window_install(native(401), application(101))
        .unwrap();
    let second = core
        .begin_window_install(native(402), application(102))
        .unwrap();
    for binding in [first, second] {
        let lease = opaque_target_lease(&core, binding).unwrap();
        let pending = core.application_mut().begin_opaque_window_install(
            binding,
            lease,
            (),
            SurfaceMetrics::initial(320, 200),
        );
        core.finish_window_install(binding, pending);
    }
    core.poll_host_turn();
    core.poll_host_turn();
    for binding in [first, second] {
        frame(&mut core, binding);
    }
    core.handle_captured_window_event(first, &button(ElementState::Pressed, 12.0, 12.0));
    core.handle_captured_window_event(second, &button(ElementState::Released, 12.0, 12.0));
    frame(&mut core, second);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .dispatch
            .calls,
        0,
        "B cannot complete A's held mouse press"
    );
    frame(&mut core, first);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .dispatch
            .calls,
        1,
        "A's real Down remains in A's queue"
    );
    core.handle_captured_window_event(first, &button(ElementState::Released, 12.0, 12.0));
    frame(&mut core, first);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .dispatch
            .calls,
        1,
        "B's unmatched release did not clear A's native press"
    );
    core.handle_captured_window_event(first, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(first, &WindowEvent::Destroyed);
    let stale =
        core.handle_captured_window_event(first, &button(ElementState::Pressed, 12.0, 12.0));
    assert_ne!(
        stale.disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    for event in [
        button(ElementState::Pressed, 12.0, 12.0),
        button(ElementState::Released, 12.0, 12.0),
    ] {
        core.handle_captured_window_event(second, &event);
    }
    frame(&mut core, second);
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .unwrap()
            .dispatch
            .calls,
        2,
        "the sibling keeps one independent well-formed native mouse stream"
    );
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(second, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(second, &WindowEvent::Destroyed);
}
// Append to crates/fret-host-winit/tests/lifecycle_application/native_pointer.rs.
// Reuses that module's imports and button/frame helpers, plus its super::* fixture.

struct NativeResizeFooter {
    activations: Rc<Cell<usize>>,
}

impl View for NativeResizeFooter {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        use fret_ui::element::{FlexItemStyle, SpacerProps};

        fret_ui::authoring::ElementNode::new(ElementKind::Column(ColumnProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Fill,
                    height: Length::Fill,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }))
        .child(fret_ui::authoring::ElementNode::new(ElementKind::Spacer(
            SpacerProps {
                layout: LayoutStyle {
                    flex: FlexItemStyle {
                        grow: 1.0,
                        basis: Length::Px(Px(0.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            },
        )))
        .child(
            pressable(PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Fill,
                        height: Length::Px(Px(40.0)),
                        ..Default::default()
                    },
                    flex: FlexItemStyle {
                        shrink: 0.0,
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
            .child(TextProps::new("Resize footer")),
        )
    }
}

#[test]
fn native_mouse_uses_resized_footer_geometry_before_redraw() {
    let activations = Rc::new(Cell::new(0));
    let platform = application(363);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_03_04),
        "native pointer resized footer",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::new(0);
    let app = single_application(
        request,
        NativeResizeFooter {
            activations: Rc::clone(&activations),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let binding = core.begin_window_install(native(363), platform).unwrap();
    let lease = opaque_target_lease(&core, binding).unwrap();
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        (),
        SurfaceMetrics::initial(320, 200),
    );
    core.finish_window_install(binding, pending);
    core.poll_host_turn();
    core.poll_host_turn();
    frame(&mut core, binding);

    // Calibrate the authored layout: at 1x, the footer occupies y=160..200 DIP.
    for event in [
        WindowEvent::Focused(true),
        entered(12.0, 180.0),
        button(ElementState::Pressed, 12.0, 180.0),
        button(ElementState::Released, 12.0, 180.0),
    ] {
        let turn = core.handle_captured_window_event(binding, &event);
        assert_eq!(
            turn.disposition(),
            NativeEventLoopDisposition::EventDispatched
        );
        assert!(!turn.directive().exits());
    }
    assert_eq!(activations.get(), 0, "native callbacks only enqueue");
    frame(&mut core, binding);
    assert_eq!(
        activations.get(),
        1,
        "the initial native click must hit the authored footer"
    );

    // Resize and both native button events arrive before the next RedrawRequested.
    // The new footer is y=360..400 DIP; no Move refreshes the hit geometry first.
    for event in [
        WindowEvent::SurfaceResized(PhysicalSize::new(320, 400)),
        button(ElementState::Pressed, 12.0, 380.0),
        button(ElementState::Released, 12.0, 380.0),
    ] {
        let turn = core.handle_captured_window_event(binding, &event);
        assert_eq!(
            turn.disposition(),
            NativeEventLoopDisposition::EventDispatched
        );
        assert!(!turn.directive().exits());
    }
    assert_eq!(activations.get(), 1, "native callbacks only enqueue");
    frame(&mut core, binding);
    assert_eq!(
        activations.get(),
        2,
        "the queued native click must hit the resized footer on the first redraw"
    );
    // Final renderer metrics return to the already bound value. Intermediate input still
    // belongs to three distinct logical layouts, not the final renderer geometry.
    let metrics_before = signals.metrics_calls.get();
    signals.render_mode.set(FrameMode::RebindRequired);
    frame(&mut core, binding);
    for event in [
        button(ElementState::Pressed, 12.0, 380.0),
        button(ElementState::Released, 12.0, 380.0),
        WindowEvent::SurfaceResized(PhysicalSize::new(320, 200)),
        button(ElementState::Pressed, 12.0, 180.0),
        button(ElementState::Released, 12.0, 180.0),
        WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
        button(ElementState::Pressed, 24.0, 160.0),
        button(ElementState::Released, 24.0, 160.0),
        WindowEvent::ScaleFactorChanged {
            scale_factor: 1.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
        WindowEvent::SurfaceResized(PhysicalSize::new(320, 400)),
        button(ElementState::Pressed, 12.0, 380.0),
        button(ElementState::Released, 12.0, 380.0),
    ] {
        assert!(
            !core
                .handle_captured_window_event(binding, &event)
                .directive()
                .exits()
        );
    }
    signals.render_mode.set(FrameMode::Accept);
    frame(&mut core, binding);
    assert_eq!(
        activations.get(),
        2,
        "pending rebind cannot deliver queued input"
    );
    core.poll_host_turn();
    assert_eq!(
        activations.get(),
        2,
        "ack alone cannot deliver queued input"
    );
    assert_eq!(
        signals.metrics_calls.get(),
        metrics_before,
        "final metrics equal the bound value; portable history must nevertheless survive"
    );
    frame(&mut core, binding);
    assert_eq!(
        activations.get(),
        6,
        "every queued click must use its own ordered layout across resize, DPI and rebind"
    );
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
}
