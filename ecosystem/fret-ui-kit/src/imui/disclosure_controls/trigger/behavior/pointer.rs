use fret_core::{MouseButton, Point};
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::action::PressablePointerUpResult;

mod context;
mod double_click;
mod down;

pub(super) fn install_disclosure_trigger_pointer(
    cx: &mut ElementContext<'_>,
    context_anchor_model: Model<Option<Point>>,
) {
    down::install_disclosure_trigger_pointer_down(cx);
    cx.pressable_on_pointer_up(std::sync::Arc::new(move |host, up| {
        if up.is_click && up.button == MouseButton::Right {
            context::record_disclosure_trigger_context_menu(host, &context_anchor_model, up);
            return PressablePointerUpResult::SkipActivate;
        }

        if up.is_click && up.button == MouseButton::Left && up.click_count == 2 {
            double_click::record_disclosure_trigger_double_click(host);
        }

        PressablePointerUpResult::Continue
    }));
}
