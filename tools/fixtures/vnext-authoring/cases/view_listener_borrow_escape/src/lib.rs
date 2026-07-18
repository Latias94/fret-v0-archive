use fret_ui::ViewCx;

pub struct ExampleView;

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    let mut escaped: Option<&'static mut ExampleView> = None;
    let _ = cx.listener(move |view, (), _| escaped = Some(view));
}
