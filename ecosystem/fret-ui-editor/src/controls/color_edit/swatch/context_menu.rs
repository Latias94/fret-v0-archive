use std::sync::Arc;

use fret_core::{KeyCode, MouseButton};
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::action::PressablePointerDownResult;

pub(super) fn install_context_menu_pointer_handler(
    cx: &mut ElementContext<'_>,
    enabled: bool,
    open: Model<bool>,
    tooltip_open: Model<bool>,
    copy_menu_open: Model<bool>,
) {
    if !enabled {
        return;
    }

    cx.pressable_add_on_pointer_down(Arc::new(move |action_cx, down| {
        let is_context_menu = down.button == MouseButton::Right
            || (cfg!(target_os = "macos")
                && down.button == MouseButton::Left
                && down.modifiers.ctrl);
        if !is_context_menu {
            return PressablePointerDownResult::Continue;
        }

        let _ = action_cx.update_model(&open, |value| *value = false);
        let _ = action_cx.update_model(&tooltip_open, |value| *value = false);
        let _ = action_cx.update_model(&copy_menu_open, |value| *value = true);
        action_cx.request_focus_self();
        action_cx.request_redraw();
        PressablePointerDownResult::SkipDefaultAndStopPropagation
    }));
}

pub(super) fn install_context_menu_keyboard_handler(
    cx: &mut ElementContext<'_>,
    swatch_id: fret_ui::elements::GlobalElementId,
    enabled: bool,
    open: Model<bool>,
    tooltip_open: Model<bool>,
    copy_menu_open: Model<bool>,
) {
    if !enabled {
        return;
    }

    cx.key_on_key_down_for(
        swatch_id,
        Arc::new(move |action_cx, down| {
            if down.repeat {
                return false;
            }

            let no_extra_modifiers = !down.modifiers.ctrl
                && !down.modifiers.alt
                && !down.modifiers.meta
                && !down.modifiers.alt_gr;
            let is_shift_f10 =
                down.key == KeyCode::F10 && down.modifiers.shift && no_extra_modifiers;
            let is_context_menu_key =
                down.key == KeyCode::ContextMenu && !down.modifiers.shift && no_extra_modifiers;
            if !is_shift_f10 && !is_context_menu_key {
                return false;
            }

            let _ = action_cx.update_model(&open, |value| *value = false);
            let _ = action_cx.update_model(&tooltip_open, |value| *value = false);
            let _ = action_cx.update_model(&copy_menu_open, |value| *value = true);
            action_cx.request_redraw();
            true
        }),
    );
}
