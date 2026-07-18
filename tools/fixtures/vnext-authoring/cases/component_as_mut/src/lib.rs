use fret_ui::{ComponentCx, ElementContext};

pub fn forbidden(cx: &mut ComponentCx<'_>) {
    let _: &mut ElementContext<'_> = cx.as_mut();
}
