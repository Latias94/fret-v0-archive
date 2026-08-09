use fret_runtime::resource::{Resource, ResourceId, ResourceScopes};
use fret_runtime::task::TaskError;
use fret_runtime::Task;
use fret_ui::authoring::pressable;
use fret_ui::element::PressableProps;
use fret_ui::{ActionFailure, ActivateOutcome, IntoElement, View, ViewCx};

const STATUS: Resource<u32> = Resource::transient(
    ResourceId::from_u128(0x8a10_0002),
    "fixture.stateful-action-status",
    ResourceScopes::ALL,
);

pub struct StatefulActionView {
    pub tasks: Vec<Task>,
}

impl View for StatefulActionView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        pressable(PressableProps::default()).on_activate(cx.listener(|view, _reason, cx| {
            cx.update_resource(STATUS, |status| *status += 1)
                .map_err(ActionFailure::from_resource_error)?;
            let task = cx
                .task("fixture.stateful-action", async {}, |_view, (), _cx| {})
                .map_err(ActionFailure::from_task_error)?;
            view.tasks.push(task);
            Ok(ActivateOutcome::dispatch("fixture.stateful-action").focus_self())
        }))
    }
}

#[allow(dead_code)]
fn task_failure_is_typed(error: TaskError) -> ActionFailure {
    ActionFailure::from_task_error(error)
}

#[allow(dead_code)]
fn subscription_failure_is_typed(
    error: fret_runtime::subscription::SubscriptionError,
) -> ActionFailure {
    ActionFailure::from_subscription_error(error)
}
