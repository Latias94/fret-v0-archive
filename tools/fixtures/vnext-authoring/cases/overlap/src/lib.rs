use fret_ui::element::TextProps;
use fret_ui::{ComponentCx, IntoElement, RenderOnce};

pub struct ConflictingElement;

impl RenderOnce for ConflictingElement {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        TextProps::new("render-once")
    }
}

impl IntoElement for ConflictingElement {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new("advanced")
    }
}
