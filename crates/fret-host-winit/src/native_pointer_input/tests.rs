use super::*;
use winit::event::{
    DeviceId, FingerId, Force, TabletToolButton, TabletToolData, TabletToolKind, TouchPhase,
};

const MODIFIERS: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    alt_gr: true,
    meta: true,
};

fn dip(x: f32, y: f32) -> Point {
    Point::new(Px(x), Px(y))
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

fn button(button: NativeMouseButton, state: ElementState, x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerButton {
        device_id: None,
        state,
        position: PhysicalPosition::new(x, y),
        primary: true,
        button: ButtonSource::Mouse(button),
    }
}

fn leave(position: Option<(f64, f64)>) -> WindowEvent {
    WindowEvent::PointerLeft {
        device_id: None,
        position: position.map(|(x, y)| PhysicalPosition::new(x, y)),
        primary: true,
        kind: PointerKind::Mouse,
    }
}

fn wheel(delta: MouseScrollDelta, phase: TouchPhase) -> WindowEvent {
    WindowEvent::MouseWheel {
        device_id: None,
        delta,
        phase,
    }
}

fn translate(
    state: &mut NativePointerInputState,
    event: WindowEvent,
    scale: f64,
    now: Instant,
) -> Vec<Event> {
    let mut output = Vec::new();
    assert_eq!(
        state.translate(&event, scale, MODIFIERS, now, |event| output.push(event)),
        Ok(true),
    );
    output
}

fn expected_move(position: Point, buttons: MouseButtons) -> Event {
    Event::Pointer(PointerEvent::Move {
        pointer_id: PointerId(0),
        position,
        buttons,
        modifiers: MODIFIERS,
        pointer_type: PointerType::Mouse,
    })
}

fn expected_down(button: MouseButton, position: Point, click_count: u8) -> Event {
    Event::Pointer(PointerEvent::Down {
        pointer_id: PointerId(0),
        position,
        button,
        modifiers: MODIFIERS,
        click_count,
        pointer_type: PointerType::Mouse,
    })
}

fn expected_up(button: MouseButton, position: Point, click_count: u8, is_click: bool) -> Event {
    Event::Pointer(PointerEvent::Up {
        pointer_id: PointerId(0),
        position,
        button,
        modifiers: MODIFIERS,
        is_click,
        click_count,
        pointer_type: PointerType::Mouse,
    })
}

fn expected_cancel(position: Option<Point>, buttons: MouseButtons) -> Event {
    Event::PointerCancel(PointerCancelEvent {
        pointer_id: PointerId(0),
        position,
        buttons,
        modifiers: MODIFIERS,
        pointer_type: PointerType::Mouse,
        reason: PointerCancelReason::LeftWindow,
    })
}

fn expected_wheel(position: Point, delta: Point) -> Event {
    Event::Pointer(PointerEvent::Wheel {
        pointer_id: PointerId(0),
        position,
        delta,
        modifiers: MODIFIERS,
        pointer_type: PointerType::Mouse,
    })
}

#[test]
fn enter_and_moves_preserve_outside_coordinates_modifiers_and_held_buttons() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();

    assert_eq!(
        translate(&mut state, entered(-20.0, 60.0), 2.0, now),
        [expected_move(dip(-10.0, 30.0), MouseButtons::default())],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, -18.0, 62.0),
            2.0,
            now,
        ),
        [expected_down(MouseButton::Left, dip(-9.0, 31.0), 1)],
    );
    assert_eq!(
        translate(&mut state, moved(-16.0, 64.0), 2.0, now),
        [expected_move(
            dip(-8.0, 32.0),
            MouseButtons {
                left: true,
                ..MouseButtons::default()
            },
        )],
    );
}

#[test]
fn each_supported_button_uses_its_own_position_without_a_preceding_move() {
    let now = Instant::now();
    for (native, portable) in [
        (NativeMouseButton::Left, MouseButton::Left),
        (NativeMouseButton::Right, MouseButton::Right),
        (NativeMouseButton::Middle, MouseButton::Middle),
    ] {
        let mut state = NativePointerInputState::default();
        assert_eq!(
            translate(
                &mut state,
                button(native, ElementState::Pressed, 40.0, -20.0),
                2.0,
                now,
            ),
            [expected_down(portable, dip(20.0, -10.0), 1)],
        );
        assert_eq!(
            translate(
                &mut state,
                button(native, ElementState::Released, 46.0, -12.0),
                2.0,
                now + Duration::from_millis(10),
            ),
            [expected_up(portable, dip(23.0, -6.0), 1, true)],
        );
    }
}

#[test]
fn double_click_uses_last_completed_release_time_and_six_dip_inclusive_slop() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    translate(
        &mut state,
        button(NativeMouseButton::Left, ElementState::Pressed, 0.0, 0.0),
        2.0,
        now,
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 0.0, 0.0),
            2.0,
            now + Duration::from_secs(2),
        ),
        [expected_up(MouseButton::Left, dip(0.0, 0.0), 1, true)],
    );
    let second_press = now + Duration::from_millis(2500);
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, 12.0, 0.0),
            2.0,
            second_press,
        ),
        [expected_down(MouseButton::Left, dip(6.0, 0.0), 2)],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 12.0, 0.0),
            2.0,
            second_press + Duration::from_millis(10),
        ),
        [expected_up(MouseButton::Left, dip(6.0, 0.0), 2, true)],
    );
}

#[test]
fn click_sequence_restarts_after_timeout_or_distance_from_last_release() {
    let now = Instant::now();
    for (delay, x) in [(501, 0.0), (500, 6.01)] {
        let mut state = NativePointerInputState::default();
        for phase in [ElementState::Pressed, ElementState::Released] {
            translate(
                &mut state,
                button(NativeMouseButton::Left, phase, 0.0, 0.0),
                1.0,
                now,
            );
        }
        assert_eq!(
            translate(
                &mut state,
                button(NativeMouseButton::Left, ElementState::Pressed, x, 0.0),
                1.0,
                now + Duration::from_millis(delay),
            ),
            [expected_down(MouseButton::Left, dip(x as f32, 0.0), 1)],
        );
    }
}

#[test]
fn drag_out_and_back_stays_non_click_and_resets_that_buttons_sequence() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    for phase in [ElementState::Pressed, ElementState::Released] {
        translate(
            &mut state,
            button(NativeMouseButton::Left, phase, 0.0, 0.0),
            1.0,
            now,
        );
    }
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, 0.0, 0.0),
            1.0,
            now,
        ),
        [expected_down(MouseButton::Left, dip(0.0, 0.0), 2)],
    );
    translate(&mut state, moved(7.0, 0.0), 1.0, now);
    translate(&mut state, moved(0.0, 0.0), 1.0, now);
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 0.0, 0.0),
            1.0,
            now,
        ),
        [expected_up(MouseButton::Left, dip(0.0, 0.0), 2, false)],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, 0.0, 0.0),
            1.0,
            now,
        ),
        [expected_down(MouseButton::Left, dip(0.0, 0.0), 1)],
    );
}

#[test]
fn duplicate_down_and_unmatched_up_emit_nothing_and_do_not_replace_press() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    assert!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 0.0, 0.0),
            1.0,
            now,
        )
        .is_empty(),
    );
    translate(
        &mut state,
        button(NativeMouseButton::Left, ElementState::Pressed, 0.0, 0.0),
        1.0,
        now,
    );
    assert!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, 7.0, 0.0),
            1.0,
            now,
        )
        .is_empty(),
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 7.0, 0.0),
            1.0,
            now,
        ),
        [expected_up(MouseButton::Left, dip(7.0, 0.0), 1, false)],
    );
    assert!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 7.0, 0.0),
            1.0,
            now,
        )
        .is_empty(),
    );
}

#[test]
fn a_chord_keeps_three_independent_press_origins_and_click_sequences() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    for (native, x) in [
        (NativeMouseButton::Left, 0.0),
        (NativeMouseButton::Middle, 3.0),
        (NativeMouseButton::Right, 5.0),
    ] {
        translate(
            &mut state,
            button(native, ElementState::Pressed, x, 0.0),
            1.0,
            now,
        );
    }
    assert_eq!(
        translate(&mut state, moved(7.0, 0.0), 1.0, now),
        [expected_move(
            dip(7.0, 0.0),
            MouseButtons {
                left: true,
                right: true,
                middle: true,
            },
        )],
    );
    for (native, portable, is_click) in [
        (NativeMouseButton::Left, MouseButton::Left, false),
        (NativeMouseButton::Right, MouseButton::Right, true),
        (NativeMouseButton::Middle, MouseButton::Middle, true),
    ] {
        assert_eq!(
            translate(
                &mut state,
                button(native, ElementState::Released, 7.0, 0.0),
                1.0,
                now,
            ),
            [expected_up(portable, dip(7.0, 0.0), 1, is_click)],
        );
    }
    for (native, portable, count) in [
        (NativeMouseButton::Left, MouseButton::Left, 1),
        (NativeMouseButton::Right, MouseButton::Right, 2),
        (NativeMouseButton::Middle, MouseButton::Middle, 2),
    ] {
        assert_eq!(
            translate(
                &mut state,
                button(native, ElementState::Pressed, 7.0, 0.0),
                1.0,
                now,
            ),
            [expected_down(portable, dip(7.0, 0.0), count)],
        );
    }
}

#[test]
fn click_counts_saturate_instead_of_wrapping() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    for sequence in 1_u16..=260 {
        let count = sequence.min(u16::from(u8::MAX)) as u8;
        let time = now + Duration::from_millis(u64::from(sequence));
        assert_eq!(
            translate(
                &mut state,
                button(NativeMouseButton::Left, ElementState::Pressed, 0.0, 0.0),
                1.0,
                time,
            ),
            [expected_down(MouseButton::Left, dip(0.0, 0.0), count)],
        );
        assert_eq!(
            translate(
                &mut state,
                button(NativeMouseButton::Left, ElementState::Released, 0.0, 0.0),
                1.0,
                time,
            ),
            [expected_up(MouseButton::Left, dip(0.0, 0.0), count, true)],
        );
    }
}

#[test]
fn leave_without_position_reprojects_last_physical_and_cancels_before_clearing() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    for native in [
        NativeMouseButton::Left,
        NativeMouseButton::Right,
        NativeMouseButton::Middle,
    ] {
        translate(
            &mut state,
            button(native, ElementState::Pressed, -24.0, 80.0),
            2.0,
            now,
        );
    }
    assert_eq!(
        translate(&mut state, leave(None), 4.0, now),
        [expected_cancel(
            Some(dip(-6.0, 20.0)),
            MouseButtons {
                left: true,
                right: true,
                middle: true,
            },
        )],
    );
    assert_eq!(state, NativePointerInputState::default());
    assert_eq!(
        translate(&mut state, leave(None), 4.0, now),
        [expected_cancel(None, MouseButtons::default())],
    );
    assert_eq!(state, NativePointerInputState::default());
}

#[test]
fn leave_prefers_reported_outside_position_and_never_invents_an_origin() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    assert_eq!(
        translate(&mut state, leave(None), 2.0, now),
        [expected_cancel(None, MouseButtons::default())],
    );
    translate(&mut state, moved(10.0, 20.0), 2.0, now);
    assert_eq!(
        translate(&mut state, leave(Some((-40.0, 2000.0))), 2.0, now),
        [expected_cancel(
            Some(dip(-20.0, 1000.0)),
            MouseButtons::default(),
        )],
    );
    assert!(
        translate(
            &mut state,
            wheel(MouseScrollDelta::LineDelta(1.0, 1.0), TouchPhase::Moved),
            2.0,
            now,
        )
        .is_empty(),
    );
}

#[test]
fn blur_clears_position_buttons_and_click_history_without_a_pointer_cancel() {
    let now = Instant::now();
    let mut state = seeded_state(now);
    state.blur();
    assert_eq!(state, NativePointerInputState::default());
    state.blur();
    assert_eq!(state, NativePointerInputState::default());
    assert!(
        translate(
            &mut state,
            wheel(MouseScrollDelta::LineDelta(1.0, 1.0), TouchPhase::Moved),
            2.0,
            now,
        )
        .is_empty(),
    );
    assert!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 12.0, 8.0),
            2.0,
            now,
        )
        .is_empty(),
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, 12.0, 8.0),
            2.0,
            now,
        ),
        [expected_down(MouseButton::Left, dip(6.0, 4.0), 1)],
    );
}

#[test]
fn blur_cancellation_preserves_last_position_buttons_and_modifiers_then_clears() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    translate(
        &mut state,
        button(NativeMouseButton::Left, ElementState::Pressed, 300.0, 150.0),
        1.5,
        now,
    );
    let mut events = Vec::new();
    state.cancel_on_blur(MODIFIERS, |event| events.push(event));
    assert_eq!(
        events,
        [Event::PointerCancel(PointerCancelEvent {
            pointer_id: PointerId(0),
            position: Some(dip(200.0, 100.0)),
            buttons: MouseButtons {
                left: true,
                ..Default::default()
            },
            modifiers: MODIFIERS,
            pointer_type: PointerType::Mouse,
            reason: PointerCancelReason::WindowBlurred,
        })]
    );
    assert_eq!(state, NativePointerInputState::default());
    assert!(
        translate(
            &mut state,
            button(
                NativeMouseButton::Left,
                ElementState::Released,
                300.0,
                150.0
            ),
            1.5,
            now,
        )
        .is_empty()
    );
    events.clear();
    state.blur();
    state.cancel_on_blur(MODIFIERS, |event| events.push(event));
    assert!(matches!(&events[0], Event::PointerCancel(cancel)
        if cancel.position.is_none() && cancel.buttons == MouseButtons::default()));
}

#[test]
fn scale_change_preserves_buttons_and_physical_position_but_invalidates_clicks() {
    let now = Instant::now();
    let mut state = seeded_state(now);
    for phase in [ElementState::Pressed, ElementState::Released] {
        translate(
            &mut state,
            button(NativeMouseButton::Middle, phase, 12.0, 8.0),
            2.0,
            now,
        );
    }
    assert_eq!(
        translate(
            &mut state,
            wheel(MouseScrollDelta::LineDelta(0.0, -1.0), TouchPhase::Moved),
            4.0,
            now,
        ),
        [expected_wheel(dip(3.0, 2.0), dip(0.0, -20.0))],
    );
    assert_eq!(
        translate(&mut state, entered(12.0, 8.0), 4.0, now),
        [expected_move(
            dip(3.0, 2.0),
            MouseButtons {
                left: true,
                right: true,
                middle: false,
            },
        )],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Middle, ElementState::Pressed, 12.0, 8.0),
            4.0,
            now,
        ),
        [expected_down(MouseButton::Middle, dip(3.0, 2.0), 1)],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 12.0, 8.0),
            4.0,
            now,
        ),
        [expected_up(MouseButton::Left, dip(3.0, 2.0), 2, false)],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Pressed, 12.0, 8.0),
            4.0,
            now,
        ),
        [expected_down(MouseButton::Left, dip(3.0, 2.0), 1)],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Right, ElementState::Released, 12.0, 8.0),
            4.0,
            now,
        ),
        [expected_up(MouseButton::Right, dip(3.0, 2.0), 1, false)],
    );
}

#[test]
fn wheel_lines_keep_both_axes_signs_and_twenty_dip_in_every_phase() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    translate(
        &mut state,
        button(NativeMouseButton::Left, ElementState::Pressed, -40.0, 60.0),
        2.0,
        now,
    );
    let mut output = Vec::new();
    for phase in [
        TouchPhase::Started,
        TouchPhase::Moved,
        TouchPhase::Ended,
        TouchPhase::Cancelled,
    ] {
        output.extend(translate(
            &mut state,
            wheel(MouseScrollDelta::LineDelta(0.5, -1.25), phase),
            2.0,
            now,
        ));
    }
    assert_eq!(
        output,
        vec![expected_wheel(dip(-20.0, 30.0), dip(10.0, -25.0)); 4],
    );
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, -40.0, 60.0),
            2.0,
            now,
        ),
        [expected_up(MouseButton::Left, dip(-20.0, 30.0), 1, true)],
    );
}

#[test]
fn wheel_pixels_divide_once_and_zero_or_unknown_position_produces_no_output() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    assert!(
        translate(
            &mut state,
            wheel(MouseScrollDelta::LineDelta(1.0, -1.0), TouchPhase::Moved),
            2.0,
            now,
        )
        .is_empty(),
    );
    translate(&mut state, moved(-40.0, 60.0), 2.0, now);
    assert_eq!(
        translate(
            &mut state,
            wheel(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(-8.0, 12.0)),
                TouchPhase::Moved,
            ),
            4.0,
            now,
        ),
        [expected_wheel(dip(-10.0, 15.0), dip(-2.0, 3.0))],
    );
    for delta in [
        MouseScrollDelta::LineDelta(-0.0, 0.0),
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -0.0)),
    ] {
        assert!(translate(&mut state, wheel(delta, TouchPhase::Ended), 4.0, now).is_empty(),);
    }
}

#[test]
fn multiple_native_devices_share_one_logical_mouse_per_state() {
    let mut state = NativePointerInputState::default();
    let now = Instant::now();
    let down = WindowEvent::PointerButton {
        device_id: Some(DeviceId::from_raw(1)),
        state: ElementState::Pressed,
        position: PhysicalPosition::new(4.0, 8.0),
        primary: false,
        button: ButtonSource::Mouse(NativeMouseButton::Left),
    };
    let movement = WindowEvent::PointerMoved {
        device_id: Some(DeviceId::from_raw(2)),
        position: PhysicalPosition::new(6.0, 10.0),
        primary: false,
        source: PointerSource::Mouse,
    };
    assert_eq!(
        translate(&mut state, down, 2.0, now),
        [expected_down(MouseButton::Left, dip(2.0, 4.0), 1)],
    );
    assert_eq!(
        translate(&mut state, movement, 2.0, now),
        [expected_move(
            dip(3.0, 5.0),
            MouseButtons {
                left: true,
                ..MouseButtons::default()
            },
        )],
    );
}

#[test]
fn unsupported_sources_and_extra_buttons_are_recognized_without_any_mutation() {
    let now = Instant::now();
    let mut state = seeded_state(now);
    let before = state.clone();
    let finger = FingerId::from_raw(7);
    for kind in [
        PointerKind::Touch(finger),
        PointerKind::TabletTool(TabletToolKind::Pen),
        PointerKind::Unknown,
    ] {
        for event in [
            WindowEvent::PointerEntered {
                device_id: None,
                position: PhysicalPosition::new(f64::NAN, f64::INFINITY),
                primary: true,
                kind,
            },
            WindowEvent::PointerLeft {
                device_id: None,
                position: None,
                primary: true,
                kind,
            },
        ] {
            assert!(translate(&mut state, event, f64::NAN, now).is_empty());
            assert_eq!(state, before);
        }
    }
    for source in [
        PointerSource::Touch {
            finger_id: finger,
            force: Some(Force::Normalized(f64::NAN)),
        },
        PointerSource::TabletTool {
            kind: TabletToolKind::Pen,
            data: TabletToolData::default(),
        },
        PointerSource::Unknown,
    ] {
        let event = WindowEvent::PointerMoved {
            device_id: None,
            position: PhysicalPosition::new(f64::NAN, f64::INFINITY),
            primary: true,
            source,
        };
        assert!(translate(&mut state, event, f64::NAN, now).is_empty());
        assert_eq!(state, before);
    }
    for source in [
        ButtonSource::Touch {
            finger_id: finger,
            force: None,
        },
        ButtonSource::TabletTool {
            kind: TabletToolKind::Pen,
            button: TabletToolButton::Contact,
            data: TabletToolData::default(),
        },
        ButtonSource::Unknown(0),
        ButtonSource::Mouse(NativeMouseButton::Back),
        ButtonSource::Mouse(NativeMouseButton::Forward),
        ButtonSource::Mouse(NativeMouseButton::Button6),
        ButtonSource::Mouse(NativeMouseButton::Button32),
    ] {
        for phase in [ElementState::Pressed, ElementState::Released] {
            let event = WindowEvent::PointerButton {
                device_id: None,
                state: phase,
                position: PhysicalPosition::new(f64::NAN, f64::INFINITY),
                primary: true,
                button: source.clone(),
            };
            assert!(translate(&mut state, event, 4.0, now).is_empty());
            assert_eq!(state, before);
        }
    }
}

#[test]
fn unrelated_callbacks_including_focus_are_left_to_the_caller() {
    let now = Instant::now();
    let mut state = seeded_state(now);
    let before = state.clone();
    for event in [
        WindowEvent::Focused(false),
        WindowEvent::Focused(true),
        WindowEvent::RedrawRequested,
        WindowEvent::CloseRequested,
    ] {
        let mut output = Vec::new();
        assert_eq!(
            state.translate(&event, f64::NAN, MODIFIERS, now, |event| output.push(event)),
            Ok(false),
        );
        assert!(output.is_empty());
        assert_eq!(state, before);
    }
}

fn seeded_state(now: Instant) -> NativePointerInputState {
    let mut state = NativePointerInputState::default();
    for (native, phase) in [
        (NativeMouseButton::Left, ElementState::Pressed),
        (NativeMouseButton::Left, ElementState::Released),
        (NativeMouseButton::Left, ElementState::Pressed),
        (NativeMouseButton::Right, ElementState::Pressed),
    ] {
        translate(&mut state, button(native, phase, 12.0, 8.0), 2.0, now);
    }
    state
}

fn assert_rejected_without_mutation(
    state: &mut NativePointerInputState,
    event: WindowEvent,
    scale: f64,
    now: Instant,
) {
    let before = state.clone();
    let mut queue = vec![Event::WindowFocusChanged(true)];
    assert_eq!(
        state.translate(&event, scale, MODIFIERS, now, |event| queue.push(event)),
        Err(()),
        "event={event:?}, scale={scale}",
    );
    assert_eq!(*state, before, "event={event:?}, scale={scale}");
    assert_eq!(queue, [Event::WindowFocusChanged(true)]);
}

#[test]
fn invalid_scale_never_changes_state_or_output_for_supported_callbacks() {
    let now = Instant::now();
    let mut state = seeded_state(now);
    for scale in [0.0, -0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for event in [
            entered(12.0, 8.0),
            moved(12.0, 8.0),
            button(NativeMouseButton::Left, ElementState::Pressed, 12.0, 8.0),
            button(NativeMouseButton::Left, ElementState::Released, 12.0, 8.0),
            leave(None),
            wheel(MouseScrollDelta::LineDelta(0.0, 0.0), TouchPhase::Ended),
            wheel(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(1.0, 2.0)),
                TouchPhase::Moved,
            ),
        ] {
            assert_rejected_without_mutation(&mut state, event, scale, now);
        }
    }
}

#[test]
fn invalid_payloads_reject_before_scale_change_press_release_or_queue_mutation() {
    let now = Instant::now();
    let mut state = seeded_state(now);
    for event in [
        entered(f64::NAN, 1.0),
        moved(1.0, f64::INFINITY),
        moved(f64::NEG_INFINITY, 1.0),
        button(
            NativeMouseButton::Middle,
            ElementState::Pressed,
            f64::NAN,
            0.0,
        ),
        button(
            NativeMouseButton::Left,
            ElementState::Pressed,
            0.0,
            f64::NAN,
        ),
        button(
            NativeMouseButton::Left,
            ElementState::Released,
            f64::MAX,
            0.0,
        ),
        leave(Some((f64::INFINITY, 0.0))),
        wheel(
            MouseScrollDelta::LineDelta(f32::NAN, 1.0),
            TouchPhase::Started,
        ),
        wheel(
            MouseScrollDelta::LineDelta(1.0, f32::INFINITY),
            TouchPhase::Ended,
        ),
        wheel(
            MouseScrollDelta::LineDelta(f32::MAX, 0.0),
            TouchPhase::Cancelled,
        ),
        wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, f64::NAN)),
            TouchPhase::Moved,
        ),
        wheel(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::MAX, 0.0)),
            TouchPhase::Moved,
        ),
    ] {
        assert_rejected_without_mutation(&mut state, event, 4.0, now);
    }
    assert_eq!(
        translate(
            &mut state,
            button(NativeMouseButton::Left, ElementState::Released, 12.0, 8.0),
            2.0,
            now,
        ),
        [expected_up(MouseButton::Left, dip(6.0, 4.0), 2, true)],
    );
}

#[test]
fn invalid_wheel_is_rejected_even_without_a_position_target() {
    let now = Instant::now();
    let mut state = NativePointerInputState::default();
    for delta in [
        MouseScrollDelta::LineDelta(f32::MAX, 0.0),
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::INFINITY, 0.0)),
    ] {
        assert_rejected_without_mutation(&mut state, wheel(delta, TouchPhase::Cancelled), 2.0, now);
    }
}

#[test]
fn large_physical_coordinates_and_scale_divide_in_f64_before_f32_narrowing() {
    let now = Instant::now();
    let mut state = NativePointerInputState::default();
    assert_eq!(
        translate(&mut state, entered(-f64::MAX, f64::MAX), f64::MAX, now),
        [expected_move(dip(-1.0, 1.0), MouseButtons::default())],
    );
    assert_eq!(
        translate(
            &mut state,
            wheel(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::MAX, -f64::MAX)),
                TouchPhase::Moved,
            ),
            f64::MAX,
            now,
        ),
        [expected_wheel(dip(-1.0, 1.0), dip(1.0, -1.0))],
    );
    assert_eq!(
        translate(&mut state, leave(None), f64::MAX, now),
        [expected_cancel(
            Some(dip(-1.0, 1.0)),
            MouseButtons::default()
        )],
    );
}

#[test]
fn invalid_reprojected_position_rejects_even_a_zero_wheel_or_positionless_leave() {
    let now = Instant::now();
    let mut state = NativePointerInputState::default();
    translate(
        &mut state,
        button(
            NativeMouseButton::Left,
            ElementState::Pressed,
            f64::MAX,
            -f64::MAX,
        ),
        f64::MAX,
        now,
    );
    for scale in [1.0, f64::MIN_POSITIVE] {
        for event in [
            leave(None),
            wheel(MouseScrollDelta::LineDelta(0.0, 0.0), TouchPhase::Ended),
            wheel(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(1.0, 0.0)),
                TouchPhase::Moved,
            ),
        ] {
            assert_rejected_without_mutation(&mut state, event, scale, now);
        }
    }
    assert_eq!(
        translate(
            &mut state,
            button(
                NativeMouseButton::Left,
                ElementState::Released,
                f64::MAX,
                -f64::MAX,
            ),
            f64::MAX,
            now,
        ),
        [expected_up(MouseButton::Left, dip(1.0, -1.0), 1, true)],
    );
}
