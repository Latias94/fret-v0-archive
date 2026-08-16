use fret::application::{self, WindowKey};
use fret::{IntoElement, View, ViewCx};

struct Root;

impl View for Root {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        "root"
    }
}

fn main() {
    let _spec = application::new(|cx| vec![cx.window(WindowKey::new("main"), Root)]);
}
