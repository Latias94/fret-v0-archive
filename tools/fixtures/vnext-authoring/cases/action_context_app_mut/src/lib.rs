use fret_ui::action::ActionCx;

pub fn raw_application_is_not_an_action_capability(cx: &mut ActionCx<'_>) {
    let _ = cx.app_mut();
}
