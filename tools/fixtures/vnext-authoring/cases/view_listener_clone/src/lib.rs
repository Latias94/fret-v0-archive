use fret_ui::ViewCx;

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    let listener = cx.listener(|_, (), _| {});
    let _ = listener.clone();
}
