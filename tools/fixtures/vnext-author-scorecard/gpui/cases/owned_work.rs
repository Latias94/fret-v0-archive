// Adapted from examples/move_entity_between_windows.rs and examples/ownership_post.rs.
use gpui::{Context, Subscription, Task};

pub struct OwnedWorkState {
    pub tasks: Vec<Task<()>>,
    pub subscription: Option<Subscription>,
}

pub fn start_owned_work(
    state: &mut OwnedWorkState,
    subscription: Subscription,
    cx: &mut Context<OwnedWorkState>,
) -> Result<(), ()> {
    let task = cx.spawn(async move |_state, _cx| {});
    state.tasks.push(task);
    state.subscription = Some(subscription);
    Ok(())
}
