use fret_ui::StatelessActionCx;

pub fn task_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.task::<()>("forbidden");
}
