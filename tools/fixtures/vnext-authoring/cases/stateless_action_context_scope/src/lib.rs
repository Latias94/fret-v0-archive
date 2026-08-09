use fret_ui::StatelessActionCx;

pub fn raw_scope_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.scope();
}
