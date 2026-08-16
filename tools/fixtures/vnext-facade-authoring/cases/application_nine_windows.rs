use fret::application::{self, WindowKey};
use fret::{IntoElement, View, ViewCx};

struct Root;

impl View for Root {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        "root"
    }
}

fn main() {
    let _spec = application::new(|cx| {
        (
            cx.window(WindowKey::new("one"), Root),
            cx.window(WindowKey::new("two"), Root),
            cx.window(WindowKey::new("three"), Root),
            cx.window(WindowKey::new("four"), Root),
            cx.window(WindowKey::new("five"), Root),
            cx.window(WindowKey::new("six"), Root),
            cx.window(WindowKey::new("seven"), Root),
            cx.window(WindowKey::new("eight"), Root),
            cx.window(WindowKey::new("nine"), Root),
        )
    });
}
