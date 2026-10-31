use super::*;

use fret_core::{Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};
use fret_ui::authoring::{TextEdit, text_input};
use fret_ui::element::{ColumnProps, ElementKind, LayoutStyle, Length, SizeStyle, TextInputProps};
use fret_ui::{ActionFailure, ParentElement};
use winit::window::{ImeRequest, ImeRequestError};

struct Fields {
    first: String,
    second: String,
}

fn props(value: &str) -> TextInputProps {
    let mut props = TextInputProps::controlled(value.to_string());
    props.layout = LayoutStyle {
        size: SizeStyle {
            width: Length::Px(Px(280.0)),
            height: Length::Px(Px(40.0)),
            ..Default::default()
        },
        ..Default::default()
    };
    // The injected text service has zero glyph advance. Move real layout by four DIP after an
    // edit so this owner fixture tests current geometry without claiming font shaping evidence.
    if !value.is_empty() {
        props.layout.margin.top = Px(4.0).into();
    }
    props
}

impl View for Fields {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        fret_ui::authoring::ElementNode::new(ElementKind::Column(ColumnProps::default()))
            .child(text_input(props(&self.first)).on_edit(cx.listener(
                |view, edit: TextEdit, _| {
                    if edit.previous.as_ref() != view.first {
                        return Err(ActionFailure::new("ime.stale", "The first value changed"));
                    }
                    view.first = edit.value;
                    Ok(())
                },
            )))
            .child(text_input(props(&self.second)).on_edit(cx.listener(
                |view, edit: TextEdit, _| {
                    if edit.previous.as_ref() != view.second {
                        return Err(ActionFailure::new("ime.stale", "The second value changed"));
                    }
                    view.second = edit.value;
                    Ok(())
                },
            )))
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

fn focus<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
    mut enqueue: impl FnMut(&mut A, Event),
    y: f32,
) {
    let position = Point::new(Px(12.0), Px(y));
    for event in [
        Event::Pointer(PointerEvent::Down {
            pointer_id: PointerId(0),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
        Event::Pointer(PointerEvent::Up {
            pointer_id: PointerId(0),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
    ] {
        enqueue(core.application_mut(), event);
    }
    frame(core, binding);
}

fn sync<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
    focused: bool,
) -> Vec<ImeRequest> {
    let mut requests = Vec::new();
    let directive = core
        .application_mut()
        .sync_window_ime(binding, focused, &mut |request| {
            requests.push(request);
            Ok(())
        });
    assert!(!directive.exits());
    requests
}

#[test]
fn presented_ime_feedback_preserves_same_field_and_restarts_only_the_changed_focus() {
    let platform = application(350);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_02_01),
        "IME feedback",
        None,
    );
    let (bootstrap, _) = ObservedBootstrap::new(0);
    let app = single_application(
        request,
        Fields {
            first: String::new(),
            second: String::new(),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    core.application_mut().take_window_open_requests();
    let binding = core.begin_window_install(native(350), platform).unwrap();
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
    assert!(sync(&mut core, binding, true).is_empty());
    core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    focus(
        &mut core,
        binding,
        |app, event| {
            assert!(app.enqueue_window_event(binding, event));
        },
        12.0,
    );
    let requests = sync(&mut core, binding, true);
    assert!(matches!(requests.as_slice(), [ImeRequest::Enable(_)]));
    let ImeRequest::Enable(initial) = &requests[0] else {
        unreachable!()
    };
    let initial_area = initial.request_data().cursor_area;
    assert!(sync(&mut core, binding, true).is_empty());

    assert!(
        core.application_mut()
            .enqueue_window_event(binding, Event::TextInput("MMMM".into()))
    );
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "unprocessed input cannot reuse feedback"
    );
    frame(&mut core, binding);
    let changed = sync(&mut core, binding, true);
    assert!(
        matches!(changed.as_slice(), [ImeRequest::Update(_)]),
        "ordinary same-field publication does not reset IME; actual requests: {changed:?}"
    );
    let ImeRequest::Update(updated) = &changed[0] else {
        unreachable!()
    };
    assert_ne!(
        updated.cursor_area, initial_area,
        "the same-field frame changed actual layout"
    );
    assert!(sync(&mut core, binding, true).is_empty());

    focus(
        &mut core,
        binding,
        |app, event| {
            assert!(app.enqueue_window_event(binding, event));
        },
        52.0,
    );
    assert!(matches!(
        sync(&mut core, binding, true).as_slice(),
        [ImeRequest::Disable, ImeRequest::Enable(_)]
    ));
    core.handle_captured_window_event(
        binding,
        &WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            surface_size_writer: winit::event::SurfaceSizeWriter::new(std::sync::Weak::new()),
        },
    );
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "old metrics cannot update native geometry"
    );
    frame(&mut core, binding);
    assert!(matches!(
        sync(&mut core, binding, true).as_slice(),
        [ImeRequest::Update(_)]
    ));

    core.handle_captured_window_event(binding, &WindowEvent::Focused(false));
    assert_eq!(sync(&mut core, binding, false), [ImeRequest::Disable]);
    assert!(sync(&mut core, binding, false).is_empty());
    frame(&mut core, binding);
    core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "refocus waits for its admitted frame"
    );
    frame(&mut core, binding);
    let mut calls = 0;
    core.application_mut()
        .sync_window_ime(binding, true, &mut |_| {
            calls += 1;
            Err(ImeRequestError::NotSupported)
        });
    assert_eq!(calls, 1);
    assert_eq!(
        core.application().last_ime_request_error(binding),
        Some(ImeRequestError::NotSupported)
    );
    assert!(!core.application().recovery_requested());
    assert!(
        matches!(
            sync(&mut core, binding, true).as_slice(),
            [ImeRequest::Enable(_)]
        ),
        "failed enable is not committed"
    );
    assert_eq!(core.application().last_ime_request_error(binding), None);

    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    assert_eq!(sync(&mut core, binding, false), [ImeRequest::Disable]);
    assert!(sync(&mut core, binding, false).is_empty());
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    assert!(sync(&mut core, binding, true).is_empty());
}

#[test]
fn native_ime_enable_waits_for_acknowledged_rebind_and_successful_presentation() {
    let platform = application(351);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_02_02),
        "present-bound IME",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::with_backend(
        MockBackend::new(0).with_render_mode(FrameMode::RebindOnce),
    );
    let app = single_application(
        request,
        Fields {
            first: String::new(),
            second: String::new(),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    core.application_mut().take_window_open_requests();
    let binding = core.begin_window_install(native(351), platform).unwrap();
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
    // The first failed render still performs layout/paint. Queue pointer focus only after
    // those real bounds exist; the pending rebind then keeps it until the next frame.
    frame(&mut core, binding);
    core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    focus(
        &mut core,
        binding,
        |app, event| {
            assert!(app.enqueue_window_event(binding, event));
        },
        12.0,
    );
    assert_eq!(signals.render_calls.get(), 1);
    assert_eq!(signals.present_calls.get(), 0);
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "failed render supplies no feedback"
    );
    frame(&mut core, binding);
    assert_eq!(
        signals.render_calls.get(),
        1,
        "pending rebind cannot render again"
    );
    assert!(sync(&mut core, binding, true).is_empty());
    core.poll_host_turn();
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "ack alone is not a presented frame"
    );
    frame(&mut core, binding);
    assert_eq!(signals.present_calls.get(), 1);
    assert!(matches!(
        sync(&mut core, binding, true).as_slice(),
        [ImeRequest::Enable(_)]
    ));
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    assert_eq!(sync(&mut core, binding, false), [ImeRequest::Disable]);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    assert!(!core.application().recovery_requested());
}

#[test]
fn same_window_renderer_rebind_preserves_an_applied_ime_session_during_preedit() {
    let platform = application(352);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_02_03),
        "IME renderer continuity",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::new(0);
    let app = single_application(
        request,
        Fields {
            first: String::new(),
            second: String::new(),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    core.application_mut().take_window_open_requests();
    let binding = core.begin_window_install(native(352), platform).unwrap();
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
    core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    focus(
        &mut core,
        binding,
        |app, event| {
            assert!(app.enqueue_window_event(binding, event));
        },
        12.0,
    );
    assert!(matches!(
        sync(&mut core, binding, true).as_slice(),
        [ImeRequest::Enable(_)]
    ));
    core.handle_captured_window_event(binding, &WindowEvent::Ime(winit::event::Ime::Enabled));
    core.handle_captured_window_event(
        binding,
        &WindowEvent::Ime(winit::event::Ime::Preedit("拼".into(), Some((0, 3)))),
    );
    frame(&mut core, binding);
    assert!(sync(&mut core, binding, true).is_empty());
    let presented_before = signals.present_calls.get();
    let rendered_before = signals.render_calls.get();
    signals.render_mode.set(FrameMode::RebindRequired);
    frame(&mut core, binding);
    assert_eq!(signals.render_calls.get(), rendered_before + 1);
    assert_eq!(signals.present_calls.get(), presented_before);
    let during = sync(&mut core, binding, true);
    assert!(
        during.is_empty(),
        "renderer binding loss must not disable an existing same-Window IME session: {during:?}"
    );
    signals.render_mode.set(FrameMode::Accept);
    frame(&mut core, binding);
    assert_eq!(signals.render_calls.get(), rendered_before + 1);
    assert!(sync(&mut core, binding, true).is_empty());
    core.poll_host_turn();
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "ack alone supplies no new geometry"
    );
    frame(&mut core, binding);
    assert_eq!(signals.present_calls.get(), presented_before + 1);
    assert!(
        sync(&mut core, binding, true).is_empty(),
        "same field, caret and Window retain the applied session after a fresh present"
    );
    core.handle_captured_window_event(
        binding,
        &WindowEvent::Ime(winit::event::Ime::Commit("界".into())),
    );
    frame(&mut core, binding);
    assert!(matches!(
        sync(&mut core, binding, true).as_slice(),
        [ImeRequest::Update(_)]
    ));
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    assert_eq!(sync(&mut core, binding, false), [ImeRequest::Disable]);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    assert!(!core.application().recovery_requested());
}
