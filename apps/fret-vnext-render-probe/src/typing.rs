use anyhow::{Result, ensure};
use fret_core::{Event, ImeEvent, KeyCode, Modifiers};

use crate::report::TypingSnapshot;

pub(crate) const CYCLE_REQUESTS: u64 = 8;

/// Fixed portable inputs; expected values are never used to author the Workbench.
pub(crate) struct TypingRequest {
    pub step: &'static str,
    pub expected: TypingSnapshot,
    pub events: Vec<Event>,
}

pub(crate) fn request(sequence: u64) -> Result<TypingRequest> {
    ensure!(sequence > 0, "typing request sequence starts at one");
    let completed_cycles = (sequence - 1) / CYCLE_REQUESTS;
    let index = (sequence - 1) % CYCLE_REQUESTS;
    let key = |key, modifiers| Event::KeyDown {
        key,
        modifiers,
        repeat: false,
    };
    let preedit = |text: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: text.into(),
            cursor: (!text.is_empty()).then_some((0, text.len())),
        })
    };
    let (step, draft, edits, events) = match index {
        0 => ("type", "a😀z", 1, vec![Event::TextInput("a😀z".into())]),
        1 => (
            "reverse_selection",
            "a😀z",
            1,
            vec![
                Event::SetTextSelection {
                    anchor: 6,
                    focus: 1,
                },
                key(
                    KeyCode::ArrowRight,
                    Modifiers {
                        shift: true,
                        ..Default::default()
                    },
                ),
            ],
        ),
        2 => (
            "preedit",
            "a😀z",
            1,
            vec![preedit("文"), Event::TextInput("uncommitted".into())],
        ),
        3 => (
            "commit_echo",
            "a😀文",
            2,
            vec![
                Event::Ime(ImeEvent::Commit("文".into())),
                Event::TextInput("文".into()),
            ],
        ),
        4 => (
            "preedit_for_cancel",
            "a😀文",
            2,
            vec![preedit("候"), Event::TextInput("uncommitted".into())],
        ),
        5 => ("cancel", "a😀文", 2, vec![preedit("")]),
        6 => (
            "post_cancel_input",
            "a😀文!",
            3,
            vec![Event::TextInput("!".into())],
        ),
        7 => (
            "clear",
            "",
            4,
            vec![
                Event::SetTextSelection {
                    anchor: 0,
                    focus: 9,
                },
                key(KeyCode::Backspace, Modifiers::default()),
            ],
        ),
        _ => unreachable!("the cycle has exactly eight requests"),
    };
    let edits = completed_cycles
        .checked_mul(4)
        .and_then(|total| total.checked_add(edits))
        .ok_or_else(|| anyhow::anyhow!("typing edit count exhausted"))?;
    Ok(TypingRequest {
        step,
        expected: TypingSnapshot {
            draft: draft.into(),
            mirror: draft.into(),
            edits,
        },
        events,
    })
}
