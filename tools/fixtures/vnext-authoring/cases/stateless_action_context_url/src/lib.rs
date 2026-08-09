use fret_ui::StatelessActionCx;

pub fn url_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    cx.open_url("https://example.invalid", None, None);
}
