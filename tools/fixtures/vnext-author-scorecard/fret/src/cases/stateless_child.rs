use fret::authoring::{Fragment, ParentElement};
use fret::{ComponentCx, IntoElement, RenderOnce};

pub struct Badge {
    label: &'static str,
}

impl Badge {
    pub fn new(label: &'static str) -> Self {
        Self { label }
    }
}

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.label
    }
}

pub fn badge_row() -> impl IntoElement {
    Fragment::new().child(Badge::new("ready"))
}
