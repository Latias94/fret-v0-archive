use super::*;
use std::cell::RefCell;

use fret_core::{Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};
use fret_ui::authoring::{ActionFailure, TextEdit, text_input};
use fret_ui::element::{LayoutStyle, Length, SizeStyle, TextInputProps};
use winit::event::{ElementState, Ime, KeyEvent};
use winit::keyboard::{Key, KeyCode, KeyLocation, PhysicalKey};

struct NativeDraft {
    value: String,
    changes: Rc<RefCell<Vec<String>>>,
}

impl View for NativeDraft {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut props = TextInputProps::controlled(self.value.clone());
        props.layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(280.0)),
                height: Length::Px(Px(40.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        text_input(props).on_edit(cx.listener(|view, edit: TextEdit, _| {
            if edit.previous.as_ref() != view.value {
                return Err(ActionFailure::new(
                    "native-text.stale",
                    "The entered previous value is stale",
                ));
            }
            view.value = edit.value;
            view.changes.borrow_mut().push(view.value.clone());
            Ok(())
        }))
    }
}

fn key(text: &str, is_synthetic: bool) -> WindowEvent {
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
        is_synthetic,
    }
}

fn injected_field_click() -> [Event; 2] {
    // Native pointer translation is outside this keyboard/IME ingress fixture.
    let position = Point::new(Px(12.0), Px(12.0));
    [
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
    ]
}

fn redraw<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) {
    let frame = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(frame.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(!frame.directive().exits());
}

#[test]
fn native_keyboard_and_ime_reach_the_current_view_without_early_or_duplicate_commits() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let platform = application(340);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_01_01),
        "native text ingress",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::new(0);
    let app = single_application(
        request,
        NativeDraft {
            value: String::new(),
            changes: Rc::clone(&changes),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let binding = core.begin_window_install(native(340), platform).unwrap();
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
    redraw(&mut core, binding);
    assert_eq!(
        core.handle_captured_window_event(binding, &WindowEvent::Focused(true))
            .disposition(),
        NativeEventLoopDisposition::EventDispatched
    );
    for event in injected_field_click() {
        assert!(core.application_mut().enqueue_window_event(binding, event));
    }
    redraw(&mut core, binding);

    core.handle_captured_window_event(binding, &key("a🙂\t\n", false));
    assert!(changes.borrow().is_empty(), "native callbacks only enqueue");
    redraw(&mut core, binding);
    assert_eq!(*changes.borrow(), ["a🙂"]);

    for event in [
        WindowEvent::Ime(Ime::Enabled),
        WindowEvent::Ime(Ime::Preedit("拼".into(), Some((0, 3)))),
        key("ignored", false),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    redraw(&mut core, binding);
    assert_eq!(*changes.borrow(), ["a🙂"]);

    for event in [
        WindowEvent::Ime(Ime::Preedit(String::new(), None)),
        WindowEvent::Ime(Ime::Commit("界".into())),
        key("界", false),
    ] {
        core.handle_captured_window_event(binding, &event);
    }
    redraw(&mut core, binding);
    assert_eq!(*changes.borrow(), ["a🙂", "a🙂界"]);

    core.handle_captured_window_event(binding, &WindowEvent::Ime(Ime::Commit("界".into())));
    redraw(&mut core, binding);
    assert_eq!(*changes.borrow(), ["a🙂", "a🙂界", "a🙂界界"]);
    core.handle_captured_window_event(binding, &key("synthetic", true));
    redraw(&mut core, binding);
    assert_eq!(*changes.borrow(), ["a🙂", "a🙂界", "a🙂界界"]);

    core.handle_captured_window_event(binding, &key("界", false));
    redraw(&mut core, binding);
    assert_eq!(
        *changes.borrow(),
        ["a🙂", "a🙂界", "a🙂界界", "a🙂界界界"],
        "the same character in a later input turn is fresh user intent, not an old IME echo"
    );

    core.handle_captured_window_event(binding, &key("unprocessed", false));
    let before_close = signals.render_calls.get();
    let closed = core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    assert!(!closed.directive().exits());
    assert_eq!(
        core.handle_captured_window_event(binding, &WindowEvent::Ime(Ime::Commit("late".into())))
            .disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
    core.poll_host_turn();
    assert_eq!(signals.render_calls.get(), before_close);
    assert_eq!(*changes.borrow(), ["a🙂", "a🙂界", "a🙂界界", "a🙂界界界"]);
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    assert_eq!(
        core.handle_captured_window_event(binding, &key("retired", false))
            .disposition(),
        NativeEventLoopDisposition::RejectedStaleBinding
    );
    assert!(!core.application().recovery_requested());
}

#[test]
fn native_text_waits_in_the_same_window_queue_until_renderer_rebind_is_acknowledged() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let platform = application(341);
    let request = LifecycleWindowRequest::new(
        platform,
        ScopeKey::from_u128(0x26_11_01_02),
        "native queued rebind text",
        None,
    );
    let (bootstrap, signals) = ObservedBootstrap::with_backend(
        MockBackend::new(0).with_render_mode(FrameMode::RebindOnce),
    );
    let app = single_application(
        request,
        NativeDraft {
            value: String::new(),
            changes: Rc::clone(&changes),
        },
        bootstrap,
    );
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let binding = core.begin_window_install(native(341), platform).unwrap();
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
    redraw(&mut core, binding);
    assert_eq!(signals.present_calls.get(), 0);

    core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
    for event in injected_field_click() {
        assert!(core.application_mut().enqueue_window_event(binding, event));
    }
    core.handle_captured_window_event(binding, &key("retained", false));
    assert!(changes.borrow().is_empty());
    redraw(&mut core, binding);
    assert!(
        changes.borrow().is_empty(),
        "rebind has not been acknowledged"
    );
    assert_eq!(signals.render_calls.get(), 1);

    assert!(!core.poll_host_turn().directive().exits());
    redraw(&mut core, binding);
    assert_eq!(*changes.borrow(), ["retained"]);
    assert_eq!(signals.present_calls.get(), 1);
    assert!(!core.application().recovery_requested());
    core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    core.poll_host_turn();
    core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
}

#[test]
fn native_input_budget_preserves_an_adjacent_commit_echo_and_schedules_its_tail() {
    for (prefix, text_first, tail, repeat) in [
        (62, false, "!", false),
        (63, false, "!", false),
        (62, true, "!", false),
        (63, true, "!", false),
        (62, true, "界", true),
    ] {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let platform = application(342);
        let request = LifecycleWindowRequest::new(
            platform,
            ScopeKey::from_u128(0x26_11_01_03),
            "native budgeted text",
            None,
        );
        let (bootstrap, signals) = ObservedBootstrap::new(0);
        let app = single_application(
            request,
            NativeDraft {
                value: String::new(),
                changes: Rc::clone(&changes),
            },
            bootstrap,
        );
        let mut core = NativeEventLoopCore::new(app);
        core.application_mut().set_frame_timings_enabled(true);
        core.application_mut().take_window_open_requests();
        let binding = core.begin_window_install(native(342), platform).unwrap();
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
        redraw(&mut core, binding);
        for event in injected_field_click() {
            assert!(core.application_mut().enqueue_window_event(binding, event));
        }
        redraw(&mut core, binding);
        core.application_mut().take_window_redraw_requests();

        for _ in 0..prefix {
            core.handle_captured_window_event(binding, &WindowEvent::Focused(true));
        }
        if text_first {
            core.handle_captured_window_event(binding, &key("界", false));
            core.handle_captured_window_event(binding, &WindowEvent::Ime(Ime::Commit("界".into())));
        } else {
            core.handle_captured_window_event(binding, &WindowEvent::Ime(Ime::Commit("界".into())));
            core.handle_captured_window_event(binding, &key("界", false));
        }
        let mut tail_key = key(tail, false);
        if let WindowEvent::KeyboardInput { event, .. } = &mut tail_key {
            event.repeat = repeat;
        }
        core.handle_captured_window_event(binding, &tail_key);
        redraw(&mut core, binding);
        assert_eq!(*changes.borrow(), ["界"]);
        assert_eq!(
            core.application()
                .last_ui_frame_costs()
                .unwrap()
                .dispatch
                .calls,
            prefix + 3,
            "the first drain must finish the echo without starting the tail's next key packet"
        );
        let continuation = core.application_mut().take_window_redraw_requests();
        // A headless core cannot deliver OS redraw requests. Execute the requested continuation
        // explicitly, retaining both observations even when the production handoff is missing.
        redraw(&mut core, binding);
        assert_eq!(
            (continuation, changes.borrow().clone()),
            (
                vec![platform],
                vec![String::from("界"), format!("界{tail}")]
            ),
            "the same Window must request its tail, and the adjacent echo must not become a fresh turn"
        );
        assert!(
            core.application_mut()
                .take_window_redraw_requests()
                .is_empty()
        );
        assert_eq!(signals.render_calls.get(), 4);
        core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
        core.poll_host_turn();
        core.handle_captured_window_event(binding, &WindowEvent::Destroyed);
    }
}
