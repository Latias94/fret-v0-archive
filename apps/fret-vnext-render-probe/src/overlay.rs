use anyhow::{Result, ensure};
use fret_core::{Event, KeyCode, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};

use crate::report::{OverlayDismissal, OverlaySnapshot};

pub(crate) const CYCLE_REQUESTS: u64 = 16;

pub(crate) struct OverlayRequest {
    pub step: &'static str,
    pub expected: OverlaySnapshot,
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

/// Portable input values and independent expected state; expectations never author the View.
pub(crate) fn request(sequence: u64) -> Result<OverlayRequest> {
    ensure!(sequence > 0, "overlay request sequence starts at one");
    let cycle = (sequence - 1) / CYCLE_REQUESTS;
    let index = (sequence - 1) % CYCLE_REQUESTS;
    let enter = || {
        vec![
            Event::KeyDown {
                key: KeyCode::Enter,
                modifiers: Default::default(),
                repeat: false,
            },
            Event::KeyUp {
                key: KeyCode::Enter,
                modifiers: Default::default(),
            },
        ]
    };
    let escape = || {
        vec![Event::KeyDown {
            key: KeyCode::Escape,
            modifiers: Default::default(),
            repeat: false,
        }]
    };
    let (step, events) = match index {
        0 => ("open_parent_pointer", click(20.0, 60.0)),
        1 => ("activate_parent_focus", enter()),
        2 => ("open_child_pointer", click(20.0, 60.0)),
        3 => ("activate_child_focus", enter()),
        4 => ("escape_child", escape()),
        5 => ("reopen_child_restored_focus", enter()),
        6 => ("outside_child_blocks_parent_action", click(200.0, 20.0)),
        7 => ("reopen_child_after_outside", enter()),
        8 => ("close_child_control", click(20.0, 60.0)),
        9 => ("reopen_child_after_close", enter()),
        10 => ("escape_child_again", escape()),
        11 => ("escape_parent", escape()),
        12 => ("reopen_parent_restored_focus", enter()),
        13 => ("outside_parent_blocks_underlay", click(300.0, 20.0)),
        14 => ("reopen_parent_after_outside", enter()),
        15 => ("close_parent_control", click(20.0, 100.0)),
        _ => unreachable!("fixed sixteen-request overlay cycle"),
    };
    let count = |per_cycle: u64, delta: u64| {
        cycle
            .checked_mul(per_cycle)
            .and_then(|n| n.checked_add(delta))
            .ok_or_else(|| anyhow::anyhow!("overlay counter exhausted"))
    };
    let expected = OverlaySnapshot {
        parent_open: !matches!(index, 11 | 13 | 15),
        child_open: matches!(index, 2 | 3 | 5 | 7 | 9),
        parent_actions: count(1, u64::from(index >= 1))?,
        child_actions: count(1, u64::from(index >= 3))?,
        parent_dismissals: count(
            2,
            if index >= 13 {
                2
            } else {
                u64::from(index >= 11)
            },
        )?,
        child_dismissals: count(
            3,
            if index >= 10 {
                3
            } else if index >= 6 {
                2
            } else {
                u64::from(index >= 4)
            },
        )?,
        parent_closes: count(1, u64::from(index == 15))?,
        child_closes: count(1, u64::from(index >= 8))?,
        parent_last_dismissal: if index >= 13 || cycle > 0 && index < 11 {
            Some(OverlayDismissal::OutsidePress)
        } else if index >= 11 {
            Some(OverlayDismissal::Escape)
        } else {
            None
        },
        child_last_dismissal: if (6..10).contains(&index) {
            Some(OverlayDismissal::OutsidePress)
        } else if index >= 4 || cycle > 0 {
            Some(OverlayDismissal::Escape)
        } else {
            None
        },
    };
    Ok(OverlayRequest {
        step,
        expected,
        events,
    })
}
