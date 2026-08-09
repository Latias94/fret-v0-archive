use fret_ui::StatelessActionCx;

pub fn clipboard_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.read_clipboard_text();
}
