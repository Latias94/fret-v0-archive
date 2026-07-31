use fret_runtime::Task;

pub fn detach_is_not_an_authoring_escape(task: Task) {
    task.detach();
}
