use fret::authoring::{
    ActionFailure, ActivateOutcome, AuthoringError, EitherElement, ElementKey, Fragment,
    ParentElement,
};
use fret::sources::{ByteChannelSender, byte_channel};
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
    Task,
    UpdateCx<'a, ExampleView>,
);

#[allow(dead_code)]
fn entity_view_is_direct_element(entity: Entity<ExampleView>) -> impl IntoElement {
    entity
}

#[allow(dead_code)]
fn facade_only_composition(entity: Entity<ExampleView>) -> impl IntoElement {
    let branch: EitherElement<&'static str, &'static str> = EitherElement::left("conditional leaf");
    Fragment::new()
        .child(entity)
        .child(Badge)
        .children(("fixed one", "fixed two"))
        .keyed_child(
            ElementKey::from_stable_bytes("fixture.facade", b"footer"),
            "fragment leaf",
        )
        .optional_child(Some("optional leaf"))
        .child(branch)
}

#[allow(dead_code)]
fn authoring_error_is_nameable(result: Result<(), AuthoringError>) -> bool {
    match result {
        Ok(()) => false,
        Err(AuthoringError::ComponentOutsideView) => true,
        Err(_) => false,
    }
}

#[allow(dead_code)]
fn typed_activation_outcome_is_available_from_the_focused_facade_support()
-> Result<ActivateOutcome, ActionFailure> {
    Ok(ActivateOutcome::dispatch("fixture.facade-action").focus_self())
}

pub struct OwnedWorkState {
    pub tasks: Vec<Task>,
    pub subscription: Option<Subscription>,
    pub sender: Option<ByteChannelSender>,
    pub events: Vec<std::sync::Arc<[u8]>>,
}

pub fn start_owned_work(
    state: &mut OwnedWorkState,
    cx: &mut UpdateCx<'_, OwnedWorkState>,
) -> Result<(), Box<dyn std::error::Error>> {
    let task = cx.task("facade task", async { 42_u32 }, |_state, _value, _cx| {})?;
    let (sender, source) = byte_channel();
    let subscription = cx.subscribe("facade source", source, |state, event, _cx| {
        state.events.push(event)
    })?;
    state.tasks.push(task);
    state.subscription = Some(subscription);
    state.sender = Some(sender);
    Ok(())
}
