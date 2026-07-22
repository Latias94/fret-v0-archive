// Adapted from crates/gpui/src/element.rs Render and examples/view_example/example_tests.rs.
use gpui::{Context, Entity, IntoElement, ParentElement, Render, Window, div};

pub struct ChildView {
    label: &'static str,
}

impl Render for ChildView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.label
    }
}

pub struct ParentView {
    pub first: Entity<ChildView>,
    pub second: Entity<ChildView>,
}

impl Render for ParentView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.first.clone())
            .child(self.second.clone())
    }
}
