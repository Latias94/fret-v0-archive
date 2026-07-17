use std::sync::Arc;

use fret_core::Color;
use fret_runtime::Model;
use fret_ui::action::{ActivateReason, OnActivate};

use super::super::super::super::model::{color_from_rgb_preserving_alpha, format_hex};

pub(super) struct PresetSwatchActivateArgs {
    pub(super) model: Model<Color>,
    pub(super) draft: Model<String>,
    pub(super) error: Model<Option<Arc<str>>>,
    pub(super) open: Model<bool>,
    pub(super) color: Color,
    pub(super) rgb: u32,
    pub(super) show_alpha: bool,
}

#[allow(clippy::arc_with_non_send_sync)]
pub(super) fn preset_swatch_on_activate(args: PresetSwatchActivateArgs) -> OnActivate {
    let PresetSwatchActivateArgs {
        model,
        draft,
        error,
        open,
        color,
        rgb,
        show_alpha,
    } = args;

    Arc::new(move |action_cx, _reason: ActivateReason| {
        let current = action_cx
            .read_model(&model, |color| *color)
            .unwrap_or(color);
        let color = color_from_rgb_preserving_alpha(rgb, current.a);
        let formatted = format_hex(color, show_alpha);
        let _ = action_cx.update_model(&model, |c| *c = color);
        let _ = action_cx.update_model(&draft, |s| *s = formatted.as_ref().to_string());
        let _ = action_cx.update_model(&error, |e| *e = None);
        let _ = action_cx.update_model(&open, |v| *v = false);
        action_cx.request_redraw();
    })
}
