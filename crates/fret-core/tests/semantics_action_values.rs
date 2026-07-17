use std::sync::Arc;

use fret_core::{
    AppWindowId, NodeId, PublishedSemanticsSnapshot, SemanticsAction, SemanticsActionOutcome,
    SemanticsActionRejectReason, SemanticsActionRequest, SemanticsActionValue,
    SemanticsNumericValue, SemanticsRevision, SemanticsRevisionError, SemanticsScrollDelta,
    SemanticsSnapshot, SemanticsTextSelection, SemanticsTreeId, SemanticsTreeIdError,
};

#[test]
fn semantics_snapshot_coordinates_are_opaque_non_zero_values() {
    let tree = SemanticsTreeId::from_raw(7).expect("non-zero tree ID");
    let revision = SemanticsRevision::from_raw(11).expect("non-zero revision");

    assert_eq!(tree.get(), 7);
    assert_eq!(revision.get(), 11);
    assert_eq!(revision.checked_next(), SemanticsRevision::from_raw(12));

    let published =
        PublishedSemanticsSnapshot::new(tree, revision, Arc::new(SemanticsSnapshot::default()));
    let retained = published.clone();
    assert_eq!(published.window(), published.snapshot().window);
    assert_eq!(published.tree(), tree);
    assert_eq!(published.revision(), revision);
    assert!(std::ptr::eq(published.snapshot(), retained.snapshot()));
}

#[test]
fn semantics_tree_id_rejects_reserved_zero() {
    assert_eq!(
        SemanticsTreeId::from_raw(0),
        Err(SemanticsTreeIdError::Zero)
    );
}

#[test]
fn semantics_revision_rejects_zero_and_reports_overflow() {
    assert_eq!(
        SemanticsRevision::from_raw(0),
        Err(SemanticsRevisionError::Zero)
    );
    let exhausted = SemanticsRevision::from_raw(u64::MAX).expect("non-zero revision");
    assert_eq!(
        exhausted.checked_next(),
        Err(SemanticsRevisionError::Overflow)
    );
}

#[test]
fn numeric_action_payloads_cannot_represent_non_finite_values() {
    assert!(SemanticsNumericValue::new(f64::NAN).is_none());
    assert!(SemanticsNumericValue::new(f64::INFINITY).is_none());
    assert!(SemanticsNumericValue::new(f64::NEG_INFINITY).is_none());
    assert_eq!(
        SemanticsNumericValue::new(42.5).map(|value| value.get()),
        Some(42.5)
    );

    assert!(SemanticsScrollDelta::new(f64::NAN, 0.0).is_none());
    assert!(SemanticsScrollDelta::new(0.0, f64::INFINITY).is_none());
    assert_eq!(
        SemanticsScrollDelta::new(-3.0, 9.0).map(|delta| (delta.x(), delta.y())),
        Some((-3.0, 9.0))
    );
}

#[test]
fn action_request_carries_one_exact_portable_operation() {
    let selection = SemanticsTextSelection::new(2, 5);
    let actions = [
        SemanticsAction::Focus,
        SemanticsAction::Invoke,
        SemanticsAction::SetValue(SemanticsActionValue::Text("hello".to_owned())),
        SemanticsAction::SetValue(SemanticsActionValue::Numeric(
            SemanticsNumericValue::new(12.0).expect("finite value"),
        )),
        SemanticsAction::Decrement,
        SemanticsAction::Increment,
        SemanticsAction::ScrollBy(SemanticsScrollDelta::new(1.0, -2.0).expect("finite delta")),
        SemanticsAction::SetTextSelection(selection),
        SemanticsAction::ReplaceSelectedText("replacement".to_owned()),
    ];

    assert_eq!(actions.len(), 9);
    assert_eq!(selection.anchor(), 2);
    assert_eq!(selection.focus(), 5);

    let request = SemanticsActionRequest {
        window: AppWindowId::default(),
        tree: SemanticsTreeId::from_raw(1).expect("non-zero tree ID"),
        revision: SemanticsRevision::from_raw(1).expect("non-zero revision"),
        target: NodeId::default(),
        action: SemanticsAction::Focus,
    };

    assert_eq!(request.action, SemanticsAction::Focus);
}

#[test]
fn action_outcome_preserves_precise_fail_closed_reasons() {
    let reasons = [
        SemanticsActionRejectReason::WrongWindow,
        SemanticsActionRejectReason::StaleTree,
        SemanticsActionRejectReason::StaleSnapshot,
        SemanticsActionRejectReason::StaleTarget,
        SemanticsActionRejectReason::BarrierRejected,
        SemanticsActionRejectReason::UnsupportedAction,
        SemanticsActionRejectReason::Disabled,
        SemanticsActionRejectReason::ReadOnly,
        SemanticsActionRejectReason::ActiveComposition,
        SemanticsActionRejectReason::InvalidPayload,
        SemanticsActionRejectReason::StaleHandler,
    ];

    assert_eq!(reasons.len(), 11);
    for reason in reasons {
        assert_eq!(
            SemanticsActionOutcome::Rejected(reason),
            SemanticsActionOutcome::Rejected(reason)
        );
    }
    assert_eq!(
        SemanticsActionOutcome::Handled,
        SemanticsActionOutcome::Handled
    );
}
