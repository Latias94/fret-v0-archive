use fret_runtime::Model;
use fret_ui::ElementContext;

use super::ImUiTableColumnVisibilityState;

pub fn table_column_visibility_use_model(
    cx: &mut ElementContext<'_>,
    controlled: Option<Model<ImUiTableColumnVisibilityState>>,
    default_value: impl FnOnce() -> ImUiTableColumnVisibilityState,
) -> crate::primitives::controllable_state::ControllableModel<ImUiTableColumnVisibilityState> {
    crate::primitives::controllable_state::use_controllable_model(cx, controlled, default_value)
}
