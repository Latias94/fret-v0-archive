use fret::sources::{ByteChannelSender, byte_channel};
use fret::{Subscription, Task, UpdateCx};

pub struct OwnedWorkState {
    pub tasks: Vec<Task>,
    pub subscription: Option<Subscription>,
    pub sender: Option<ByteChannelSender>,
}

pub fn start_owned_work(
    state: &mut OwnedWorkState,
    cx: &mut UpdateCx<'_, OwnedWorkState>,
) -> Result<(), ()> {
    let task = cx
        .task("scorecard task", async { 42_u32 }, |_state, _value, _cx| {})
        .map_err(|_| ())?;
    let (sender, source) = byte_channel();
    let subscription = cx
        .subscribe("scorecard source", source, |_state, _event, _cx| {})
        .map_err(|_| ())?;

    state.tasks.push(task);
    state.subscription = Some(subscription);
    state.sender = Some(sender);
    Ok(())
}
