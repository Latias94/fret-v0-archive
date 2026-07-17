use super::*;

pub(in crate::editor) fn copy_selection(action_cx: &mut ActionCx<'_>, st: &CodeEditorState) {
    let range = st.selection.normalized();
    if range.is_empty() {
        return;
    }
    let start = range.start.min(st.buffer.len_bytes());
    let end = range.end.min(st.buffer.len_bytes());
    let Some(text) = st.buffer.slice_to_string(start..end) else {
        return;
    };
    let _ = action_cx.write_clipboard_text(text);
}

pub(in crate::editor) fn request_paste(action_cx: &mut ActionCx<'_>) {
    let _ = action_cx.read_clipboard_text();
}

pub(in crate::editor) fn cut_selection(
    action_cx: &mut ActionCx<'_>,
    st: &mut CodeEditorState,
) -> bool {
    let range = st.selection.normalized();
    if range.is_empty() {
        return false;
    }
    copy_selection(action_cx, st);
    let start = range.start.min(st.buffer.len_bytes());
    let end = range.end.min(st.buffer.len_bytes());
    let out = apply_and_record_edit(
        st,
        UndoGroupKind::Cut,
        Edit::Delete { range: start..end },
        Selection {
            anchor: start,
            focus: start,
        },
    )
    .is_some();
    if out {
        st.caret_preferred_x = None;
    }
    out
}
