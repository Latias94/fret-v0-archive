use fret_vnext_coherence_contract::{ComponentCx, IntoElement, RenderOnce, Text};

pub struct ConflictingElement;

impl RenderOnce for ConflictingElement {
    fn render_once(self, _cx: &mut ComponentCx) -> impl IntoElement + use<> {
        Text("render-once")
    }
}

impl IntoElement for ConflictingElement {
    type Element = Text;

    fn into_element(self) -> Self::Element {
        Text("advanced")
    }
}
