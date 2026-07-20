use fret_ui::ComponentCx;

pub fn forbidden(cx: &mut ComponentCx<'_>) {
    let _ = cx.subscription("forbidden");
}
