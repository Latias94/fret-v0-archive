use fret_vnext_coherence_contract::{ComponentCx, IntoElement, Text, View};

pub struct InvalidMultipleRootView;

impl View for InvalidMultipleRootView {
    fn render(self, _cx: &mut ComponentCx) -> impl IntoElement + use<> {
        (Text("first"), Text("second"))
    }
}
