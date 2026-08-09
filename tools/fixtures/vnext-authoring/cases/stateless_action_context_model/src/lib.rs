use fret_ui::StatelessActionCx;

pub fn model_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.model_context();
}
