use std::sync::Arc;

use fret_core::Color;
use fret_runtime::Model;
use fret_ui::action::{ActionCx, PointerActionCx};

use super::super::super::super::model::format_hex;
use super::{alpha_from_local_x, alpha_from_local_y};

pub(super) fn apply_alpha_bar_position(
    action_cx: &mut PointerActionCx<'_>,
    model: &Model<Color>,
    draft: &Model<String>,
    error: &Model<Option<Arc<str>>>,
    x: f32,
) {
    let width = action_cx.bounds().size.width.0;
    let alpha = alpha_from_local_x(x, width);
    apply_alpha_value(action_cx.as_action(), model, draft, error, alpha);
}

pub(super) fn apply_vertical_alpha_bar_position(
    action_cx: &mut PointerActionCx<'_>,
    model: &Model<Color>,
    draft: &Model<String>,
    error: &Model<Option<Arc<str>>>,
    y: f32,
) {
    let height = action_cx.bounds().size.height.0;
    let alpha = alpha_from_local_y(y, height);
    apply_alpha_value(action_cx.as_action(), model, draft, error, alpha);
}

fn apply_alpha_value(
    action_cx: &mut ActionCx<'_>,
    model: &Model<Color>,
    draft: &Model<String>,
    error: &Model<Option<Arc<str>>>,
    alpha: f32,
) {
    let mut next = action_cx
        .read_model(model, |color| *color)
        .unwrap_or(Color::TRANSPARENT);
    next.a = alpha;
    let formatted = format_hex(next, true);

    let _ = action_cx.update_model(model, |c| *c = next);
    let _ = action_cx.update_model(draft, |s| *s = formatted.as_ref().to_string());
    let _ = action_cx.update_model(error, |e| *e = None);
    action_cx.request_redraw();
}
