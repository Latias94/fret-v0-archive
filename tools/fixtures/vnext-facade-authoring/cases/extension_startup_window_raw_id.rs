use fret::application::{StartupCx, WindowKey};
use fret::extension::ExtensionId;
use fret::{IntoElement, View, ViewCx};

struct Root;

impl View for Root {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        "root"
    }
}

fn invalid(cx: &mut StartupCx<'_>) {
    let _window = cx.extension_window(
        ExtensionId::from_u128(1),
        WindowKey::new("extension"),
        Root,
    );
}

fn main() {}
