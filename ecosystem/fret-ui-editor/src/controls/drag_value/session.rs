use fret_ui::action::ActionCx;

use super::{DragValueOutcome, OnDragValueOutcome};
use crate::controls::numeric_input::NumericInputOutcome;

pub(super) fn drag_value_outcome_from_numeric_input(
    outcome: NumericInputOutcome,
) -> DragValueOutcome {
    match outcome {
        NumericInputOutcome::Committed => DragValueOutcome::Committed,
        NumericInputOutcome::Canceled => DragValueOutcome::Canceled,
    }
}

pub(super) fn emit_drag_value_outcome(
    host: &mut ActionCx<'_>,
    on_outcome: Option<&OnDragValueOutcome>,
    outcome: DragValueOutcome,
) {
    if let Some(cb) = on_outcome {
        cb(host, outcome);
    }
}
