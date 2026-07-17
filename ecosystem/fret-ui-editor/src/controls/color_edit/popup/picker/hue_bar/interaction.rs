use std::sync::Arc;

use fret_core::Color;
use fret_runtime::Model;
use fret_ui::action::PointerActionCx;

use super::super::super::super::model::{hsv_from_color, hue_from_local_y};
use super::super::apply_hsv_color;

pub(super) fn apply_hue_bar_position(
    action_cx: &mut PointerActionCx<'_>,
    model: &Model<Color>,
    draft: &Model<String>,
    error: &Model<Option<Arc<str>>>,
    show_alpha: bool,
    y: f32,
) {
    let height = action_cx.bounds().size.height.0;
    let current = action_cx
        .read_model(model, |color| *color)
        .unwrap_or(Color::TRANSPARENT);
    let mut next_hsv = hsv_from_color(current);
    next_hsv.hue = hue_from_local_y(y, height);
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
