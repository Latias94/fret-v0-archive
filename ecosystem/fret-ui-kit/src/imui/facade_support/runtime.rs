use fret_authoring::mark_immediate_render_frame;
use fret_ui::ElementContext;

pub(in crate::imui) fn prepare_imui_runtime_for_frame(cx: &mut ElementContext<'_>) {
    let _ = mark_immediate_render_frame(cx);
}
