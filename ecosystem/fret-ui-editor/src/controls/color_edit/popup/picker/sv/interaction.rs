use std::sync::Arc;

use fret_core::Color;
use fret_runtime::Model;
use fret_ui::action::PointerActionCx;

use super::super::super::super::model::{hsv_from_color, hsv_with_sv_from_local_position};
use super::super::apply_hsv_color;

pub(super) fn apply_sv_picker_position(
    action_cx: &mut PointerActionCx<'_>,
    model: &Model<Color>,
    draft: &Model<String>,
    error: &Model<Option<Arc<str>>>,
    show_alpha: bool,
    x: f32,
    y: f32,
) {
    let bounds = action_cx.bounds();
    let current = action_cx
        .read_model(model, |color| *color)
        .unwrap_or(Color::TRANSPARENT);
    let current_hsv = hsv_from_color(current);
    let next_hsv = hsv_with_sv_from_local_position(
        current_hsv,
        x,
        y,
        bounds.size.width.0,
        bounds.size.height.0,
    );
    apply_hsv_color(
        action_cx.as_action(),
        model,
        draft,
        error,
        show_alpha,
        current,
        next_hsv,
    );
}
