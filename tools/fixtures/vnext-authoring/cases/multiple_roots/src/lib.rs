use fret_ui::element::TextProps;
use fret_ui::{IntoElement, View, ViewCx};

pub struct InvalidMultipleRootView;

impl View for InvalidMultipleRootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        (TextProps::new("first"), TextProps::new("second"))
    }
}
