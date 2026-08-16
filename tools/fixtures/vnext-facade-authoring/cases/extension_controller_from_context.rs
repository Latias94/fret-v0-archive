use fret::application::StartupCx;
use fret::{UpdateCx, View, ViewCx};

struct State;

impl View for State {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl fret::IntoElement + use<> {
        "state"
    }
}

fn controller_from_update(cx: &mut UpdateCx<'_, State>) {
    let _ = cx.extension_controller();
}

fn controller_from_view(cx: &mut ViewCx<State>) {
    let _ = cx.extension_controller();
}

fn controller_from_startup(cx: &mut StartupCx<'_>) {
    let _ = cx.extension_controller();
}

fn main() {}
