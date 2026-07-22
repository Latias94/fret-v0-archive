// Adapted from crates/gpui/src/element.rs RenderOnce and the image example at the pinned revision.
use gpui::{App, IntoElement, ParentElement, RenderOnce, Window, div};

#[derive(IntoElement)]
pub struct Badge {
    label: &'static str,
}

impl Badge {
    pub fn new(label: &'static str) -> Self {
        Self { label }
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().child(self.label)
    }
}

pub fn badge_row() -> impl IntoElement {
    div().child(Badge::new("ready"))
}
