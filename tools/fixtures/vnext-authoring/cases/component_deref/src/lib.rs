use fret_ui::{ComponentCx, ElementContext};

pub fn forbidden(cx: &mut ComponentCx<'_>) {
    let _: &mut ElementContext<'_> = &mut **cx;
}
