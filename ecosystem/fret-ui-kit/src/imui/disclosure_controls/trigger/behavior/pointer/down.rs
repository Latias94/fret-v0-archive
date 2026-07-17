use std::sync::Arc;

use fret_ui::ElementContext;
use fret_ui::action::PressablePointerDownResult;

pub(super) fn install_disclosure_trigger_pointer_down(cx: &mut ElementContext<'_>) {
    cx.pressable_on_pointer_down(Arc::new(|_action_cx, _down| {
        PressablePointerDownResult::Continue
    }));
}
