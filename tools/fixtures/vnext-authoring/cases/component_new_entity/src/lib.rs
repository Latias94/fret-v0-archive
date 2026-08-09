use fret_ui::ComponentCx;

pub fn forbidden(cx: &mut ComponentCx<'_>) {
    let _ = cx.try_new_entity(1_u32);
}
