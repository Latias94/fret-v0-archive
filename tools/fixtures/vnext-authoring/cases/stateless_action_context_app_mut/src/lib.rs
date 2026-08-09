use fret_ui::StatelessActionCx;

pub fn raw_application_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.app_mut();
}
