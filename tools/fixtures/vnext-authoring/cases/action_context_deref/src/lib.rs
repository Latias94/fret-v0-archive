use fret_runtime::Application;
use fret_ui::action::ActionCx;

pub fn action_context_does_not_deref_to_application(cx: &mut ActionCx<'_>) {
    let _: &mut Application = &mut **cx;
}
