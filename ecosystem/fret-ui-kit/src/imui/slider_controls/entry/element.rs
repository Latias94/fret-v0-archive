use std::sync::Arc;

use fret_runtime::Model;
use fret_ui::action::ActionCx;
use fret_ui::{ElementContext, GlobalElementId};

use super::super::{a11y, interaction, props, visual};
use crate::declarative::chrome::control_chrome_pressable_with_id_props;
use crate::imui::interaction_runtime::ImUiLifecycleSessionState;
use crate::imui::{
    KEY_CHANGED, ResponseExt, SliderOptions, UiWriterImUiFacadeExt, control_chrome,
    imui_is_disabled, install_hover_query_hooks_for_pressable, mark_lifecycle_edit,
    populate_pressable_response, slider_clamp_and_snap, slider_step_or_default,
};

#[derive(Clone, Copy)]
enum SliderAccessibilityUpdate {
    Set(f64),
    Step(f32),
}

fn apply_slider_accessibility_update(
    action_cx: &mut ActionCx<'_>,
    target: GlobalElementId,
    model: &Model<f32>,
    lifecycle_model: &Model<ImUiLifecycleSessionState>,
    min: f32,
    max: f32,
    step: f32,
    update: SliderAccessibilityUpdate,
) {
    let step = slider_step_or_default(step);
    let changed = action_cx
        .update_model(model, |value| {
            let current = slider_clamp_and_snap(*value, min, max, step);
            let requested = match update {
                SliderAccessibilityUpdate::Set(requested) => {
                    requested.clamp(f32::MIN as f64, f32::MAX as f64) as f32
                }
                SliderAccessibilityUpdate::Step(direction) => {
                    let requested = current as f64 + step as f64 * direction as f64;
                    requested.clamp(f32::MIN as f64, f32::MAX as f64) as f32
                }
            };
            let next = slider_clamp_and_snap(requested, min, max, step);
            if (current - next).abs() <= f32::EPSILON {
                return false;
            }
            *value = next;
            true
        })
        .unwrap_or(false);

    if changed {
        mark_lifecycle_edit(action_cx, lifecycle_model);
        action_cx.record_transient_event_for(target, KEY_CHANGED);
        action_cx.notify();
    }
}

fn install_slider_accessibility_actions(
    cx: &mut ElementContext<'_>,
    target: GlobalElementId,
    enabled: bool,
    model: Model<f32>,
    min: f32,
    max: f32,
    step: f32,
) {
    cx.accessibility_clear_numeric_actions_for(target);
    if !enabled {
        return;
    }

    let lifecycle_model = crate::imui::lifecycle_session_model_for(cx, target);

    let model_for_set = model.clone();
    let lifecycle_for_set = lifecycle_model.clone();
    cx.accessibility_on_set_numeric_value_for(
        target,
        Arc::new(move |action_cx, value| {
            apply_slider_accessibility_update(
                action_cx,
                target,
                &model_for_set,
                &lifecycle_for_set,
                min,
                max,
                step,
                SliderAccessibilityUpdate::Set(value.get()),
            );
        }),
    );

    let model_for_increment = model.clone();
    let lifecycle_for_increment = lifecycle_model.clone();
    cx.accessibility_on_increment_for(
        target,
        Arc::new(move |action_cx| {
            apply_slider_accessibility_update(
                action_cx,
                target,
                &model_for_increment,
                &lifecycle_for_increment,
                min,
                max,
                step,
                SliderAccessibilityUpdate::Step(1.0),
            );
        }),
    );

    cx.accessibility_on_decrement_for(
        target,
        Arc::new(move |action_cx| {
            apply_slider_accessibility_update(
                action_cx,
                target,
                &model,
                &lifecycle_model,
                min,
                max,
                step,
                SliderAccessibilityUpdate::Step(-1.0),
            );
        }),
    );
}

pub(super) fn slider_f32_model_element<H, W: UiWriterImUiFacadeExt<H> + ?Sized>(
    ui: &mut W,
    label: Arc<str>,
    model: &fret_runtime::Model<f32>,
    options: SliderOptions,
) -> ResponseExt {
    let model = model.clone();
    let mut response = ResponseExt::default();

    let min = options.min;
    let max = options.max;
    let step = options.step;

    let element = ui.with_cx_mut(|cx| {
        let response = &mut response;
        let enabled = options.enabled && !imui_is_disabled(cx);
        let props = props::slider_pressable_props(enabled, label.clone(), &options);

        let slider_a11y = a11y::resolve(cx, &model, min, max, step);
        let current = slider_a11y.current;
        let a11y_min = slider_a11y.min;
        let a11y_max = slider_a11y.max;
        let semantics = slider_a11y.decoration;

        let label_for_visuals = label.clone();
        let model_for_accessibility = model.clone();
        let element =
            control_chrome_pressable_with_id_props::<_, _, _, _>(cx, move |cx, state, id| {
                let active_item_model = interaction::install_slider_handlers(
                    cx,
                    id,
                    enabled,
                    model.clone(),
                    min,
                    max,
                    step,
                );
                let progress = visual::slider_progress(current, a11y_min, a11y_max);

                let changed = cx.take_transient_for(id, KEY_CHANGED);
                let hover_delay =
                    install_hover_query_hooks_for_pressable(cx, id, state.hovered_raw, None);
                populate_pressable_response(
                    cx,
                    id,
                    state,
                    hover_delay,
                    &active_item_model,
                    false,
                    changed,
                    state.pressed,
                    changed,
                    enabled,
                    response,
                );

                let (palette, chrome) = control_chrome::field_chrome(cx, enabled, state);
                (props, chrome, move |cx| {
                    visual::slider_children(cx, label_for_visuals, current, progress, palette)
                })
            });
        install_slider_accessibility_actions(
            cx,
            element.id,
            enabled,
            model_for_accessibility,
            min,
            max,
            step,
        );
        element.attach_semantics(semantics)
    });

    ui.add(element);
    response
}
