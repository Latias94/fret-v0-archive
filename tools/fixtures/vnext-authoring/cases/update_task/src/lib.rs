use std::rc::Rc;

use fret_runtime::task::TaskError;
use fret_runtime::{Task, UpdateCx};

pub struct ExampleState {
    pub task: Option<Task<u32>>,
    pub value: u32,
}

pub struct LocalExampleState {
    pub task: Option<Task<Rc<String>>>,
    pub value: Option<Rc<String>>,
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
