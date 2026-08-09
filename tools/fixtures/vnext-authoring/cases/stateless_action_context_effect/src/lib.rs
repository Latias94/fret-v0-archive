use fret_ui::StatelessActionCx;

pub fn raw_effect_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    cx.emit_effect(todo!());
}
