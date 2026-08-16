use fret::application::{self, WindowKey};
use fret::{Entity, IntoElement, View, ViewCx};

struct Root;

impl View for Root {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        "root"
    }
}

fn reject_prebuilt_root(root: Entity<Root>) {
    let _spec = application::new(|cx| cx.window(WindowKey::new("main"), root));
}

fn main() {}
