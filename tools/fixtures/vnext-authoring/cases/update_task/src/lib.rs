use fret_runtime::task::TaskError;
use fret_runtime::{Task, UpdateCx};

pub struct ExampleState {
    pub task: Option<Task<u32>>,
    pub value: u32,
}

pub fn start(state: &mut ExampleState, cx: &mut UpdateCx<'_, ExampleState>) -> Result<(), TaskError> {
    let task = cx.task(
        "load value",
        async { 42 },
        |state, value, _cx| state.value = value,
    )?;
    state.task = Some(task);
    Ok(())
}
