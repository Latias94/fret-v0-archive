//! Fixed two-cycle lifecycle inputs and independent state checks for native CLI receipts.
//!
//! Validate a pair only after the input Window and then its sibling have completed their frames.
//! These observations do not certify pixels, native presentation, or a physical device reset.

use anyhow::{Context, Result, ensure};
use fret_runtime::entity::EntityId;

use crate::workload::window_transfer::{ScopeStamp, Signals, Snapshot};

pub(crate) const RECEIPT_SCHEMA_VERSION: u32 = 11;
pub(crate) const WORKLOAD_VERSION: u32 = 10;
pub(crate) const SCRIPT_VERSION: u32 = 1;

pub(crate) const INPUTS: [(&str, usize, f32, f32); 8] = [
    ("child_A", 0, 20.0, 140.0),
    ("local_A", 0, 20.0, 100.0),
    ("move_A_to_B", 0, 20.0, 60.0),
    ("empty_source_A", 0, 20.0, 140.0),
    ("child_B", 1, 20.0, 140.0),
    ("scope_A_only", 0, 180.0, 60.0),
    ("local_B", 1, 20.0, 100.0),
    ("move_B_to_A", 1, 20.0, 60.0),
];

// Active side, child count, Local counts, A scope, move revision, last-authored scopes.
// Every entry is literal contract data, independent of Signals and the authoring model.
type ExpectedState = (usize, u64, [u64; 2], u64, u64, [Option<u64>; 2]);
const SETUP_STATE: ExpectedState = (0, 0, [0, 0], 11, 0, [Some(11), None]);
const PAIR_STATES: [ExpectedState; 16] = [
    (0, 1, [0, 0], 11, 0, [Some(11), None]),
    (0, 1, [1, 0], 11, 0, [Some(11), None]),
    (1, 1, [1, 0], 11, 1, [Some(11), Some(22)]),
    (1, 1, [1, 0], 11, 1, [Some(11), Some(22)]),
    (1, 2, [1, 0], 11, 1, [Some(11), Some(22)]),
    (1, 2, [1, 0], 12, 1, [Some(11), Some(22)]),
    (1, 2, [1, 1], 12, 1, [Some(11), Some(22)]),
    (0, 2, [1, 1], 12, 2, [Some(12), Some(22)]),
    (0, 3, [1, 1], 12, 2, [Some(12), Some(22)]),
    (0, 3, [2, 1], 12, 2, [Some(12), Some(22)]),
    (1, 3, [2, 1], 12, 3, [Some(12), Some(22)]),
    (1, 3, [2, 1], 12, 3, [Some(12), Some(22)]),
    (1, 4, [2, 1], 12, 3, [Some(12), Some(22)]),
    (1, 4, [2, 1], 13, 3, [Some(12), Some(22)]),
    (1, 4, [2, 2], 13, 3, [Some(12), Some(22)]),
    (0, 4, [2, 2], 13, 4, [Some(13), Some(22)]),
];

// Last actual child-handler scope persists across moves, Local edits, and empty-source inputs.
const PAIR_HANDLER_SCOPES: [(usize, u64); 16] = [
    (0, 11),
    (0, 11),
    (0, 11),
    (0, 11),
    (1, 22),
    (1, 22),
    (1, 22),
    (1, 22),
    (0, 12),
    (0, 12),
    (0, 12),
    (0, 12),
    (1, 22),
    (1, 22),
    (1, 22),
    (1, 22),
];
const POST_CLOSE_STATE: ExpectedState = (0, 5, [2, 2], 13, 4, [Some(13), Some(22)]);

pub(crate) fn snapshots(signals: &Signals) -> [Snapshot; 2] {
    [signals.snapshot(0), signals.snapshot(1)]
}

/// Freeze immediately after the exact requested frame, before any later input or redraw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Observation {
    pub snapshots: [Snapshot; 2],
    pub child_id: Option<EntityId>,
    pub child_drops: u64,
    pub local_drops: [u64; 2],
}

pub(crate) fn capture(signals: &Signals) -> Observation {
    Observation {
        snapshots: snapshots(signals),
        child_id: signals.child_id.get(),
        child_drops: signals.child_drops.get(),
        local_drops: signals.local_drops.each_ref().map(|drops| drops.get()),
    }
}

fn stamp(side: usize, value: u64) -> ScopeStamp {
    ScopeStamp { side, value }
}

fn validate_state(
    observed: &[Snapshot; 2],
    expected: ExpectedState,
    handler: Option<ScopeStamp>,
) -> Result<()> {
    let (active, child, locals, scope_a, moves, authored) = expected;
    for (side, snapshot) in observed.iter().enumerate() {
        ensure!(
            snapshot.initialized,
            "Window {side} Local is not initialized"
        );
        ensure!(
            snapshot.movable_present == (side == active),
            "Window {side} movable presence differs: {snapshot:?}"
        );
        ensure!(
            snapshot.child_count == child && snapshot.local_count == locals[side],
            "Window {side} child/Local counts differ: {snapshot:?}"
        );
        ensure!(
            snapshot.move_revision == moves,
            "Window {side} move revision differs: {snapshot:?}"
        );
        ensure!(
            snapshot.local_scope == Some(stamp(side, [scope_a, 22][side])),
            "Window {side} Local resolved the wrong Window Resource: {snapshot:?}"
        );
        ensure!(
            snapshot.last_authored_movable_scope == authored[side].map(|value| stamp(side, value)),
            "Window {side} last authored child scope differs: {snapshot:?}"
        );
        ensure!(
            snapshot.last_movable_action_scope == handler,
            "Window {side} last actual child handler scope differs: {snapshot:?}"
        );
        ensure!(
            snapshot.root_renders > 0 && snapshot.local_renders > 0,
            "Window {side} has no completed setup authoring observations"
        );
        if authored[side].is_some() {
            ensure!(
                snapshot.movable_renders > 0,
                "Window {side} child was never authored"
            );
        }
    }
    Ok(())
}

fn validate_custody(observed: &Observation, child: EntityId, local_drops: [u64; 2]) -> Result<()> {
    ensure!(
        observed.child_id == Some(child),
        "the original child Entity changed"
    );
    ensure!(
        observed.child_drops == 0,
        "the child was dropped before recovery"
    );
    ensure!(
        observed.local_drops == local_drops,
        "Local Drop counts differ from the exact close disposition"
    );
    Ok(())
}

/// Call after both real initial frames and both setup frames, before the first scripted input.
#[cfg(test)]
pub(crate) fn validate_setup(signals: &Signals) -> Result<()> {
    validate_setup_observation(&capture(signals))
}

/// The caller preserves the original child ID from the exact A setup observation.
pub(crate) fn validate_setup_observation(observed: &Observation) -> Result<()> {
    let child = observed
        .child_id
        .context("setup did not create the child Entity")?;
    validate_custody(observed, child, [0, 0])?;
    validate_state(&observed.snapshots, SETUP_STATE, None).context("lifecycle setup")
}

fn validate_pair_snapshots(action_index: usize, observed: &[Snapshot; 2]) -> Result<()> {
    let expected = *PAIR_STATES
        .get(action_index)
        .context("lifecycle action index must be in the fixed two-cycle range 0..16")?;
    let (side, value) = PAIR_HANDLER_SCOPES[action_index];
    validate_state(observed, expected, Some(stamp(side, value))).with_context(|| {
        format!(
            "lifecycle action {action_index}: {}",
            INPUTS[action_index % 8].0
        )
    })
}

/// Zero-based action index across exactly two eight-input cycles, after both completed frames.
#[cfg(test)]
pub(crate) fn validate_pair(action_index: usize, signals: &Signals, child: EntityId) -> Result<()> {
    validate_pair_observation(action_index, &capture(signals), child)
}

pub(crate) fn validate_pair_observation(
    action_index: usize,
    observed: &Observation,
    original_child: EntityId,
) -> Result<()> {
    validate_pair_snapshots(action_index, &observed.snapshots)?;
    validate_custody(observed, original_child, [0, 0])
}

/// Call after B has closed exactly once and A's surviving child click has completed.
#[cfg(test)]
pub(crate) fn validate_after_close(signals: &Signals, child: EntityId) -> Result<()> {
    validate_after_close_observation(&capture(signals), child)
}

pub(crate) fn validate_after_close_observation(
    observed: &Observation,
    original_child: EntityId,
) -> Result<()> {
    validate_custody(observed, original_child, [0, 1])?;
    validate_state(&observed.snapshots, POST_CLOSE_STATE, Some(stamp(0, 13)))
        .context("lifecycle after B close")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independent observation samples for validator tests; never used to author the fixture.
    fn first_pair() -> [Snapshot; 2] {
        [
            Snapshot {
                initialized: true,
                movable_present: true,
                root_renders: 2,
                local_renders: 1,
                movable_renders: 2,
                local_count: 0,
                child_count: 1,
                local_scope: Some(ScopeStamp { side: 0, value: 11 }),
                last_authored_movable_scope: Some(ScopeStamp { side: 0, value: 11 }),
                last_movable_action_scope: Some(ScopeStamp { side: 0, value: 11 }),
                move_revision: 0,
            },
            Snapshot {
                initialized: true,
                movable_present: false,
                root_renders: 2,
                local_renders: 1,
                movable_renders: 0,
                local_count: 0,
                child_count: 1,
                local_scope: Some(ScopeStamp { side: 1, value: 22 }),
                last_authored_movable_scope: None,
                last_movable_action_scope: Some(ScopeStamp { side: 0, value: 11 }),
                move_revision: 0,
            },
        ]
    }

    #[test]
    fn pair_validation_rejects_extra_cycles_and_out_of_order_state() {
        let observed = first_pair();
        validate_pair_snapshots(0, &observed).expect("the first child action matches");
        assert!(
            validate_pair_snapshots(1, &observed).is_err(),
            "Local A has not been clicked"
        );
        assert!(
            validate_pair_snapshots(8, &observed).is_err(),
            "the second cycle has not run"
        );
        assert!(
            validate_pair_snapshots(16, &observed).is_err(),
            "a third cycle is invalid"
        );
        assert!(validate_pair_snapshots(usize::MAX, &observed).is_err());
    }

    #[test]
    fn correct_counts_do_not_mask_wrong_authored_or_handler_scope() {
        let mut observed = first_pair();
        observed[0].last_authored_movable_scope = Some(ScopeStamp { side: 1, value: 22 });
        assert!(validate_pair_snapshots(0, &observed).is_err());
        observed = first_pair();
        observed[0].last_movable_action_scope = Some(ScopeStamp { side: 1, value: 22 });
        assert!(validate_pair_snapshots(0, &observed).is_err());
        observed = first_pair();
        observed[1].local_scope = Some(ScopeStamp { side: 0, value: 11 });
        assert!(validate_pair_snapshots(0, &observed).is_err());
    }

    #[test]
    fn correct_scopes_do_not_mask_wrong_counts_or_duplicate_presence() {
        let mut observed = first_pair();
        observed[0].child_count = 2;
        assert!(validate_pair_snapshots(0, &observed).is_err());
        observed = first_pair();
        observed[1].local_count = 1;
        assert!(validate_pair_snapshots(0, &observed).is_err());
        observed = first_pair();
        observed[1].movable_present = true;
        assert!(validate_pair_snapshots(0, &observed).is_err());
    }

    #[test]
    fn empty_source_input_cannot_claim_a_new_child_handler_scope() {
        let mut observed = first_pair();
        observed[0].movable_present = false;
        observed[0].local_count = 1;
        observed[0].move_revision = 1;
        observed[1].movable_present = true;
        observed[1].movable_renders = 1;
        observed[1].last_authored_movable_scope = Some(ScopeStamp { side: 1, value: 22 });
        observed[1].move_revision = 1;
        validate_pair_snapshots(2, &observed).expect("the child has moved without acting in B");
        validate_pair_snapshots(3, &observed).expect("the empty A coordinate changes nothing");

        for snapshot in &mut observed {
            snapshot.last_movable_action_scope = Some(ScopeStamp { side: 1, value: 22 });
        }
        assert!(validate_pair_snapshots(3, &observed).is_err());
    }

    #[test]
    fn close_custody_requires_the_original_child_and_exact_local_drop() {
        let mut app = fret_runtime::Application::new();
        let child = app.new_entity(()).expect("real child identity");
        let replacement = app.new_entity(()).expect("distinct replacement identity");
        let signals = Signals::default();
        signals.child_id.set(Some(child.id()));
        validate_custody(&capture(&signals), child.id(), [0, 0])
            .expect("both Local owners are live");
        assert!(validate_custody(&capture(&signals), child.id(), [0, 1]).is_err());
        signals.local_drops[1].set(1);
        validate_custody(&capture(&signals), child.id(), [0, 1]).expect("only B has closed once");
        signals.child_id.set(Some(replacement.id()));
        assert!(validate_custody(&capture(&signals), child.id(), [0, 1]).is_err());
        signals.child_id.set(Some(child.id()));
        signals.child_drops.set(1);
        assert!(validate_custody(&capture(&signals), child.id(), [0, 1]).is_err());
    }

    #[test]
    fn captured_observation_keeps_its_identity_and_counts_after_live_signals_change() {
        let mut app = fret_runtime::Application::new();
        let child = app.new_entity(()).expect("original runtime Entity");
        let replacement = app.new_entity(()).expect("replacement runtime Entity");
        let signals = Signals::default();
        signals.child_id.set(Some(child.id()));
        let frozen = capture(&signals);
        signals.child_id.set(Some(replacement.id()));
        signals.child_count.set(99);
        signals.local_counts[0].set(7);
        signals.child_drops.set(1);
        signals.local_drops[1].set(1);
        assert_eq!(frozen.child_id, Some(child.id()));
        assert_eq!(frozen.snapshots[0].child_count, 0);
        assert_eq!(frozen.snapshots[0].local_count, 0);
        assert_eq!(frozen.child_drops, 0);
        assert_eq!(frozen.local_drops, [0, 0]);
        assert_ne!(capture(&signals), frozen);
    }

    #[test]
    fn pair_observation_rejects_a_new_entity_even_when_every_state_field_matches() {
        let mut app = fret_runtime::Application::new();
        let child = app.new_entity(()).expect("original runtime Entity");
        let replacement = app.new_entity(()).expect("replacement runtime Entity");
        let mut frozen = Observation {
            snapshots: first_pair(),
            child_id: Some(child.id()),
            child_drops: 0,
            local_drops: [0, 0],
        };
        validate_pair_observation(0, &frozen, child.id())
            .expect("original exact-frame observation");
        frozen.child_id = Some(replacement.id());
        assert!(validate_pair_observation(0, &frozen, child.id()).is_err());
    }
}
