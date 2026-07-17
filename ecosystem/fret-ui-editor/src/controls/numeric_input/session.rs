use std::sync::Arc;

use fret_runtime::Model;
use fret_ui::ElementContext;

#[track_caller]
pub(super) fn draft_model(cx: &mut ElementContext<'_>) -> Model<String> {
    cx.local_model(String::new)
}

#[track_caller]
pub(super) fn error_model(cx: &mut ElementContext<'_>) -> Model<Option<Arc<str>>> {
    cx.local_model(|| None::<Arc<str>>)
}
