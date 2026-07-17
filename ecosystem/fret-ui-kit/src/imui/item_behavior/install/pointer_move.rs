use std::sync::Arc;

use fret_ui::ElementContext;

use crate::imui::interaction_runtime::{ImUiActiveItemState, LongPressSignalState};

pub(super) fn install_pointer_move(
    cx: &mut ElementContext<'_>,
    active_item_model: fret_runtime::Model<ImUiActiveItemState>,
    long_press_signal_model: fret_runtime::Model<LongPressSignalState>,
) {
    let drag_threshold = crate::imui::drag_threshold_for(cx);
    cx.pressable_on_pointer_move(Arc::new(move |host, mv| {
        let drag_kind = crate::imui::drag_kind_for_element(host.target());
        crate::imui::handle_pressable_drag_move_with_threshold(
            host,
            mv,
            &active_item_model,
            &long_press_signal_model,
            drag_kind,
            drag_threshold,
        )
    }));
}
