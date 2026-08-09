use fret_ui::action::ActionCx;

pub fn forbidden(cx: &mut ActionCx<'_>) {
    let _ = cx.try_new_entity(1_u32);
}
