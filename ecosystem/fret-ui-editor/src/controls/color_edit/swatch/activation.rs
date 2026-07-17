//! Color-edit swatch popup activation owner.

use std::sync::Arc;

use fret_core::Color;
use fret_runtime::Model;
use fret_ui::action::{ActionCx, ActivateReason, OnActivate};

use super::super::ColorEditPopupOptions;

pub(super) struct ColorSwatchActivateInput {
    pub(super) model: Model<Color>,
    pub(super) open: Model<bool>,
    pub(super) copy_menu_open: Model<bool>,
    pub(super) reference: Model<Option<Color>>,
    pub(super) popup_has_visible_content: bool,
    pub(super) popup_options: ColorEditPopupOptions,
}

#[allow(clippy::arc_with_non_send_sync)]
pub(super) fn color_swatch_activate(input: ColorSwatchActivateInput) -> OnActivate {
    let ColorSwatchActivateInput {
        model,
        open,
        copy_menu_open,
        reference,
        popup_has_visible_content,
        popup_options,
    } = input;

    Arc::new(move |action_cx, _reason: ActivateReason| {
        if !popup_has_visible_content {
            return;
        }
        let prev = action_cx.read_model(&open, |value| *value).unwrap_or(false);
        let opening = !prev;
        if opening && popup_options.side_preview.shows_original() {
            let current = action_cx
                .read_model(&model, |color| *color)
                .unwrap_or(Color::TRANSPARENT);
            let _ = action_cx.update_model(&reference, |reference| *reference = Some(current));
        }
        let _ = action_cx.update_model(&open, |v| *v = opening);
        close_copy_menu_if_open(action_cx, &copy_menu_open);
        action_cx.request_redraw();
    })
}

fn close_copy_menu_if_open(action_cx: &mut ActionCx<'_>, copy_menu_open: &Model<bool>) -> bool {
    if !action_cx
        .read_model(copy_menu_open, |value| *value)
        .unwrap_or(false)
    {
        return false;
    }

    action_cx
        .update_model(copy_menu_open, |value| *value = false)
        .is_some()
}

#[cfg(test)]
mod tests {
    use fret_core::{AppWindowId, Color};
    use fret_runtime::Application;
    use fret_ui::action::ActivateReason;
    use fret_ui::{GlobalElementId, UiTree};

    use super::*;

    #[test]
    fn swatch_activate_does_not_reclose_closed_copy_menu_model() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let model = app
            .models_mut()
            .insert(Color::from_srgb_hex_rgb(0x33_66_99));
        let open = app.models_mut().insert(false);
        let copy_menu_open = app.models_mut().insert(false);
        let reference = app.models_mut().insert(None::<Color>);
        let copy_revision = copy_menu_open.revision(&app);
        let activate = color_swatch_activate(ColorSwatchActivateInput {
            model,
            open,
            copy_menu_open: copy_menu_open.clone(),
            reference,
            popup_has_visible_content: true,
            popup_options: ColorEditPopupOptions::default(),
        });

        let mut ui = UiTree::new();
        ui.set_window(window);
        ui.invoke_action(&mut app, window, GlobalElementId(7), |action_cx| {
            activate(action_cx, ActivateReason::Pointer);
        });

        assert_eq!(copy_menu_open.revision(&app), copy_revision);
        assert_eq!(app.models_mut().get_copied(&copy_menu_open), Some(false));
    }

    #[test]
    fn swatch_activate_closes_open_copy_menu_model() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let model = app
            .models_mut()
            .insert(Color::from_srgb_hex_rgb(0x33_66_99));
        let open = app.models_mut().insert(false);
        let copy_menu_open = app.models_mut().insert(true);
        let reference = app.models_mut().insert(None::<Color>);
        let copy_revision = copy_menu_open.revision(&app);
        let activate = color_swatch_activate(ColorSwatchActivateInput {
            model,
            open,
            copy_menu_open: copy_menu_open.clone(),
            reference,
            popup_has_visible_content: true,
            popup_options: ColorEditPopupOptions::default(),
        });

        let mut ui = UiTree::new();
        ui.set_window(window);
        ui.invoke_action(&mut app, window, GlobalElementId(7), |action_cx| {
            activate(action_cx, ActivateReason::Pointer);
        });

        assert_ne!(copy_menu_open.revision(&app), copy_revision);
        assert_eq!(app.models_mut().get_copied(&copy_menu_open), Some(false));
    }
}
