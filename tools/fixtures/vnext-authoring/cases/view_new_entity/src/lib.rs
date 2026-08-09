use fret_ui::ViewCx;

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    let _ = cx.try_new_entity(1_u32);
}
