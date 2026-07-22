use std::rc::Rc;

use fret_runtime::task::TaskError;
use fret_runtime::{Task, UpdateCx};

pub struct ExampleState {
    pub task: Option<Task>,
    pub value: u32,
}

pub struct LocalExampleState {
    pub task: Option<Task>,
    pub value: Option<Rc<String>>,
}

pub struct MixedTaskState {
    pub tasks: Vec<Task>,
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

pub fn start_local(
    state: &mut LocalExampleState,
    cx: &mut UpdateCx<'_, LocalExampleState>,
) -> Result<(), TaskError> {
    let input = Rc::new("local".to_owned());
    let task = cx.task_local(
        "load local value",
        async move { input },
        |state, value, _cx| state.value = Some(value),
    )?;
    state.task = Some(task);
    Ok(())
}

pub fn start_mixed(
    state: &mut MixedTaskState,
    cx: &mut UpdateCx<'_, MixedTaskState>,
) -> Result<(), TaskError> {
    let send = cx.task("send output", async { 42_u32 }, |_state, _value, _cx| {})?;
    let input = Rc::new("local".to_owned());
    let local = cx.task_local(
        "local output",
        async move { input },
        |_state, _value, _cx| {},
    )?;
    state.tasks.extend([send, local]);
    Ok(())
}
