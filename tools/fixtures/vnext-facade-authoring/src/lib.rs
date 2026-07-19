use fret::authoring::{AuthoringError, Fragment, ParentElement};
use fret::{
    ComponentCx, Entity, Extension, ExtensionPoint, IntoElement, RenderOnce, Resource,
    Subscription, Task, UpdateCx, View, ViewCx,
};

pub struct ExampleView;

impl View for ExampleView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        "view"
    }
}

pub struct ResourceView {
    resource: Resource<String>,
}

impl View for ResourceView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let label = cx.read_resource(self.resource, Clone::clone)?;
        Ok(label)
    }
}

pub struct Badge;

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        "badge"
    }
}

#[allow(dead_code)]
type RuntimeVocabulary<'a> = (
    Entity<ExampleView>,
    Extension,
    ExtensionPoint<&'static str>,
    Resource<String>,
    Subscription,
    Task<()>,
    UpdateCx<'a, ExampleView>,
);

#[allow(dead_code)]
fn entity_view_is_direct_element(entity: Entity<ExampleView>) -> impl IntoElement {
    entity
}

#[allow(dead_code)]
fn facade_only_composition(entity: Entity<ExampleView>) -> impl IntoElement {
    Fragment::new()
        .child(entity)
        .child(Badge)
        .keyed_child("footer", "fragment leaf")
}

#[allow(dead_code)]
fn authoring_error_is_nameable(result: Result<(), AuthoringError>) -> bool {
    match result {
        Ok(()) => false,
        Err(AuthoringError::ComponentOutsideView) => true,
        Err(_) => false,
    }
}
