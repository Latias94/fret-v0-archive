use fret_ui::{ElementContext, ViewCx};

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    let _: &mut ElementContext<'_> = cx.as_mut();
}
