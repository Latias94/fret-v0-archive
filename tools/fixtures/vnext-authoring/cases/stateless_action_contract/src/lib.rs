use fret_runtime::Entity;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes};
use fret_ui::authoring::pressable;
use fret_ui::element::PressableProps;
use fret_ui::{ActivateOutcome, ComponentCx, IntoElement};

const STATUS: Resource<u32> = Resource::transient(
    ResourceId::from_u128(0x8a10_0001),
    "fixture.stateless-action-status",
    ResourceScopes::ALL,
);

pub fn stateless_action_contract(
    cx: &mut ComponentCx<'_>,
    counter: Entity<u32>,
) -> impl IntoElement + use<> {
    pressable(PressableProps::default()).on_activate(cx.listener(move |_reason, action_cx| {
        let _ = action_cx.read_optional_resource(STATUS, |status| *status)?;
        action_cx.update_entity(&counter, |counter, _cx| *counter += 1)?;
        action_cx.dispatch("fixture.stateless-action");
        action_cx.focus_self();
        Ok(ActivateOutcome::none())
    }))
}
