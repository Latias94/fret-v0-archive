use fret_ui::StatelessActionCx;

pub fn payload_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.record_pending_action_payload(todo!(), Box::new(()));
}
