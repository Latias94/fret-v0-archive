use std::sync::Arc;

use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::action::ActionCx;

use super::model::{AxisDragValueOutcome, OnAxisDragValueOutcome};

pub(super) fn emit_axis_drag_value_outcome(
    host: &mut ActionCx<'_>,
    on_outcome: Option<&OnAxisDragValueOutcome>,
    outcome: AxisDragValueOutcome,
) {
    if let Some(cb) = on_outcome {
        cb(host, outcome);
    }
}

#[track_caller]
pub(super) fn draft_model(cx: &mut ElementContext<'_>) -> Model<String> {
    cx.local_model(String::new)
}

#[track_caller]
pub(super) fn error_model(cx: &mut ElementContext<'_>) -> Model<Option<Arc<str>>> {
    cx.local_model(|| None::<Arc<str>>)
}
