use fret_ui::ElementContext;

pub fn forbidden(cx: &mut ElementContext<'_>) {
    cx.with_state(|| 0_u32, |_| {});
}
