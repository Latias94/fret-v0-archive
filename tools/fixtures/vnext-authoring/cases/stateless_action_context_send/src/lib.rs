use fret_ui::StatelessActionCx;

fn require_send<T: Send>() {}

pub fn stateless_action_context_is_main_thread_bound() {
    require_send::<StatelessActionCx<'static>>();
}
