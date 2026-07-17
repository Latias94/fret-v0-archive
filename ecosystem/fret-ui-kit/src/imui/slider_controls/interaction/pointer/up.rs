use std::sync::Arc;

use fret_core::MouseButton;
use fret_runtime::Model;
use fret_ui::action::PressablePointerUpResult;
use fret_ui::{ElementContext, GlobalElementId};

use crate::imui::interaction_runtime::{ImUiActiveItemState, ImUiLifecycleSessionState};
use crate::imui::mark_lifecycle_deactivated_on_left_pointer_up;

pub(super) fn install_slider_pointer_up_handler(
    cx: &mut ElementContext<'_>,
    id: GlobalElementId,
    active_item_model: Model<ImUiActiveItemState>,
    lifecycle_model: Model<ImUiLifecycleSessionState>,
) {
    cx.pressable_on_pointer_up(Arc::new(move |host, up| {
        if up.button == MouseButton::Left {
            mark_lifecycle_deactivated_on_left_pointer_up(
                host.as_action(),
                up.button,
                &lifecycle_model,
            );
            host.release_pointer_capture();
            let _ = host.update_model(&active_item_model, |st| {
                if st.active == Some(id) {
                    st.active = None;
                }
            });
        }
        PressablePointerUpResult::Continue
    }));
}
