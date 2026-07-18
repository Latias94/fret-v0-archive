use fret_ui::ViewCx;

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    let _ = cx.install_extension();
}
