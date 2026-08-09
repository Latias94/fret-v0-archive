use fret_ui::StatelessActionCx;

pub fn allocation_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.try_new_entity(1_u32);
}
