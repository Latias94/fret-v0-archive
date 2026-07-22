use fret::authoring::{Fragment, ParentElement};
use fret::{Entity, IntoElement, View, ViewCx};

pub struct ChildView {
    label: &'static str,
}

impl View for ChildView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.label
    }
}

pub struct ParentView {
    pub first: Entity<ChildView>,
    pub second: Entity<ChildView>,
}

impl View for ParentView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        Fragment::new()
            .child(self.first.clone())
            .child(self.second.clone())
    }
}
