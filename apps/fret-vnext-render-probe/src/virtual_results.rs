use anyhow::{Result, ensure};
use fret_core::{Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};

pub(crate) const CYCLE_REQUESTS: u64 = 8;

pub(crate) struct Request {
    pub step: &'static str,
    pub expected_offset_y: f32,
    pub expected_panel_updates: u64,
    pub events: Vec<Event>,
}

fn click(x: f32, y: f32) -> Vec<Event> {
    let position = Point::new(Px(x), Px(y));
    vec![
        Event::Pointer(PointerEvent::Down {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
        Event::Pointer(PointerEvent::Up {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
    ]
}

fn wheel(delta_y: f32) -> Vec<Event> {
    vec![Event::Pointer(PointerEvent::Wheel {
        pointer_id: PointerId(1),
        position: Point::new(Px(20.0), Px(180.0)),
        delta: Point::new(Px(0.0), Px(delta_y)),
        modifiers: Default::default(),
        pointer_type: PointerType::Mouse,
    })]
}

pub(crate) fn request(sequence: u64, logical_rows: usize) -> Result<Request> {
    ensure!(
        sequence > 0 && matches!(logical_rows, 100 | 1000 | 10000),
        "virtual results requires a positive request and frozen logical scale"
    );
    let cycle = (sequence - 1) / CYCLE_REQUESTS;
    let index = (sequence - 1) % CYCLE_REQUESTS;
    let max = logical_rows as f32 * 22.0 - 440.0;
    let (step, expected_offset_y, edits, events) = match index {
        0 => ("wheel_down_220", 220.0, 0, wheel(-220.0)),
        1 => ("local_edit_scrolled", 220.0, 1, click(20.0, 60.0)),
        2 => ("jump_end_control", max, 1, click(20.0, 100.0)),
        3 => ("wheel_up_from_end_220", max - 220.0, 1, wheel(220.0)),
        4 => ("jump_start_control", 0.0, 1, click(180.0, 100.0)),
        5 => ("wheel_down_220_again", 220.0, 1, wheel(-220.0)),
        6 => ("local_edit_again", 220.0, 2, click(20.0, 60.0)),
        7 => ("wheel_up_to_start_220", 0.0, 2, wheel(220.0)),
        _ => unreachable!("eight-request virtual results cycle"),
    };
    Ok(Request {
        step,
        expected_offset_y,
        expected_panel_updates: cycle
            .checked_mul(2)
            .and_then(|n| n.checked_add(edits))
            .ok_or_else(|| anyhow::anyhow!("virtual panel count exhausted"))?,
        events,
    })
}
