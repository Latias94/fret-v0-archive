use fret_core::Px;
use fret_runtime::{DragKindId, DragPhase, DragSessionId, Model};
use fret_ui::{ElementContext, GlobalElementId};

use super::super::super::{ActiveColorDrag, ColorDragDropStore};
use super::color_drag_threshold_exceeded;
use crate::controls::color_edit::ColorEditDragDropPayload;

enum MoveResult {
    Pending,
    Active(DragSessionId),
    Canceled(DragSessionId),
}

pub(super) fn install_color_drag_pointer_move(
    cx: &mut ElementContext<'_>,
    source_id: GlobalElementId,
    store: Model<ColorDragDropStore>,
    payload: ColorEditDragDropPayload,
    threshold: Px,
    kind: DragKindId,
) {
    cx.pressable_add_on_pointer_move(std::sync::Arc::new(move |action_cx, mv| {
        let window = action_cx.window();
        let result = {
            let Some(drag) = action_cx.drag_mut(mv.pointer_id) else {
                return false;
            };
            if drag.kind != kind || drag.source_window != window {
                return false;
            }

            drag.current_window = window;
            drag.position = mv.position;

            if !mv.buttons.left {
                drag.phase = DragPhase::Canceled;
                MoveResult::Canceled(drag.session_id)
            } else if drag.dragging {
                drag.phase = DragPhase::Dragging;
                MoveResult::Active(drag.session_id)
            } else if color_drag_threshold_exceeded(drag.start_position, drag.position, threshold) {
                drag.dragging = true;
                drag.phase = DragPhase::Dragging;
                MoveResult::Active(drag.session_id)
            } else {
                MoveResult::Pending
            }
        };

        match result {
            MoveResult::Pending => false,
            MoveResult::Active(session_id) => {
                let _ = action_cx.update_model(&store, |st| {
                    let hovered_target = st
                        .active
                        .get(&session_id)
                        .and_then(|active| active.hovered_target);
                    st.active.insert(
                        session_id,
                        ActiveColorDrag {
                            pointer_id: mv.pointer_id,
                            kind,
                            source_id,
                            hovered_target,
                            payload,
                        },
                    );
                });
                action_cx.request_redraw();
                false
            }
            MoveResult::Canceled(session_id) => {
                let _ = action_cx.update_model(&store, |st| {
                    st.active.remove(&session_id);
                });
                action_cx.cancel_drag(mv.pointer_id);
                action_cx.request_redraw();
                false
            }
        }
    }));
}
