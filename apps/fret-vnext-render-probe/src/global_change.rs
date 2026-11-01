use anyhow::{Result, ensure};

use crate::report::GlobalSnapshot;

pub(crate) const CYCLE_REQUESTS: u64 = 4;
pub(crate) const WIDE_SIZE: (u32, u32) = (960, 640);
pub(crate) const NARROW_SIZE: (u32, u32) = (800, 560);

pub(crate) enum Input {
    ThemeClick,
    Resize((u32, u32)),
}

pub(crate) struct Request {
    pub step: &'static str,
    pub expected: GlobalSnapshot,
    pub expected_size: (u32, u32),
    pub input: Input,
}

/// Expected values are independent data; only real controls and size requests change the UI.
pub(crate) fn request(sequence: u64) -> Result<Request> {
    ensure!(sequence > 0, "global request sequence starts at one");
    let cycle = (sequence - 1) / CYCLE_REQUESTS;
    let index = (sequence - 1) % CYCLE_REQUESTS;
    let large = index < 2;
    let updates = cycle
        .checked_mul(2)
        .and_then(|n| n.checked_add(if large { 1 } else { 2 }))
        .ok_or_else(|| anyhow::anyhow!("global update count exhausted"))?;
    let revision = updates
        .checked_add(2)
        .ok_or_else(|| anyhow::anyhow!("Theme revision exhausted"))?;
    let (step, input, expected_size) = match index {
        0 => ("theme_large", Input::ThemeClick, WIDE_SIZE),
        1 => ("resize_narrow", Input::Resize(NARROW_SIZE), NARROW_SIZE),
        2 => ("theme_base", Input::ThemeClick, NARROW_SIZE),
        3 => ("resize_wide", Input::Resize(WIDE_SIZE), WIDE_SIZE),
        _ => unreachable!("four-request global change cycle"),
    };
    Ok(Request {
        step,
        input,
        expected_size,
        expected: GlobalSnapshot {
            theme_revision: revision,
            theme_name: if large { "probe-large" } else { "probe-base" }.into(),
            font_size: if large { 19.0 } else { 13.0 },
            line_height: if large { 26.0 } else { 16.0 },
            foreground_srgb: if large { 0xf4cd82 } else { 0xd7dee9 },
            surface_srgb: if large { 0x34304b } else { 0x171b24 },
            control_updates: updates,
        },
    })
}
