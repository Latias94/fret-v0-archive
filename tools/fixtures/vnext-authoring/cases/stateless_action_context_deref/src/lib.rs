use fret_runtime::Application;
use fret_ui::StatelessActionCx;

pub fn stateless_action_context_does_not_deref_to_application(cx: &mut StatelessActionCx<'_>) {
    let _: &mut Application = &mut **cx;
}
