use std::sync::Arc;

use fret_core::KeyCode;
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::elements::GlobalElementId;

#[cfg(test)]
mod tests;

pub(super) fn install_text_field_escape_clear_handler(
    cx: &mut ElementContext<'_>,
    entry_id: GlobalElementId,
    model: Model<String>,
) {
    cx.key_add_on_key_down_capture_for(
        entry_id,
        Arc::new(move |host, down| {
            if !text_field_escape_clear_should_handle_key(down.key) {
                return false;
            }

            let _ = host.update_model(&model, |s| s.clear());
            host.request_redraw();
            true
        }),
    );
}

fn text_field_escape_clear_should_handle_key(key: KeyCode) -> bool {
    key == KeyCode::Escape
}
