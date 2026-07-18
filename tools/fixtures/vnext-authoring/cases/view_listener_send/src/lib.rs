use fret_ui::ViewCx;

pub struct ExampleView;

fn require_send<T: Send>(_: T) {}

pub fn forbidden(cx: &mut ViewCx<ExampleView>) {
    require_send(cx.listener(|_, (), _| {}));
}
