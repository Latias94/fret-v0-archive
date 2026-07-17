use std::sync::Arc;

use fret::app::AppRenderDataExt as _;
use fret_core::Color;
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::element::AnyElement;
use fret_ui_editor::composites::{
    GradientEditor, GradientEditorOptions, GradientStopBinding, InspectorPanelCx, OnGradientAction,
    OnGradientStopAction, PropertyGroup, PropertyGroupOptions,
};
use fret_ui_kit::IntoUiElement as _;

use super::editor_state::{
    GradientDemoStop, editor_demo_gradient_angle_model, editor_demo_gradient_next_id_model,
    editor_demo_gradient_stops_model,
};

#[derive(Clone)]
pub(super) struct EditorGradientModels {
    pub(super) angle_degrees: Model<f64>,
    pub(super) stops: Model<Vec<GradientDemoStop>>,
    pub(super) next_id: Model<u64>,
}

pub struct EditorGradientSurface {
    pub element: Option<AnyElement>,
    pub any_match: bool,
}

fn editor_gradient_models(cx: &mut ElementContext<'_>) -> EditorGradientModels {
    EditorGradientModels {
        angle_degrees: editor_demo_gradient_angle_model(cx),
        stops: editor_demo_gradient_stops_model(cx),
        next_id: editor_demo_gradient_next_id_model(cx),
    }
}

#[derive(Clone, Copy)]
struct EditorGradientVisibility {
    gradient: bool,
    angle: bool,
    stops: bool,
    color: bool,
    add_stop: bool,
    remove_stop: bool,
}

impl EditorGradientVisibility {
    fn from_panel(panel_cx: &InspectorPanelCx) -> Self {
        let gradient_show_all = panel_cx.matches("gradient");
        Self {
            gradient: gradient_show_all,
            angle: gradient_show_all || panel_cx.matches("angle"),
            stops: gradient_show_all || panel_cx.matches("stop") || panel_cx.matches("stops"),
            color: gradient_show_all || panel_cx.matches("color") || panel_cx.matches("swatch"),
            add_stop: gradient_show_all || panel_cx.matches("add"),
            remove_stop: gradient_show_all || panel_cx.matches("remove"),
        }
    }

    fn any_match(self) -> bool {
        self.gradient || self.angle || self.stops || self.color || self.add_stop || self.remove_stop
    }
}

pub(super) fn render_editor_gradient_surface(
    cx: &mut ElementContext<'_>,
    panel_cx: &InspectorPanelCx,
) -> EditorGradientSurface {
    let visibility = EditorGradientVisibility::from_panel(panel_cx);
    let any_match = visibility.any_match();
    let element = if any_match {
        let models = editor_gradient_models(cx);
        Some(
            PropertyGroup::new("Gradient")
                .options(PropertyGroupOptions {
                    collapsible: false,
                    test_id: Some(Arc::from("imui-editor-proof.editor.group.gradient")),
                    header_test_id: Some(Arc::from(
                        "imui-editor-proof.editor.group.gradient.header",
                    )),
                    ..Default::default()
                })
                .into_element(
                    cx,
                    |_cx| None,
                    move |cx| vec![render_gradient_editor(cx, models)],
                ),
        )
    } else {
        None
    };

    EditorGradientSurface { element, any_match }
}

fn render_gradient_editor(
    cx: &mut ElementContext<'_>,
    models: EditorGradientModels,
) -> fret_ui::element::AnyElement {
    let stops = cx.data().selector_model_paint(&models.stops, |stops| stops);
    let next_id = cx
        .data()
        .selector_model_paint(&models.next_id, |next_id| next_id);
    let next_stop = GradientDemoStop {
        id: next_id,
        position: cx.local_model_keyed(("editor-gradient-stop-position", next_id), || 0.5_f64),
        color: cx.local_model_keyed(("editor-gradient-stop-color", next_id), || Color {
            r: 0.85,
            g: 0.85,
            b: 0.85,
            a: 1.0,
        }),
    };
    let on_remove = remove_gradient_stop_action(models.stops.clone());
    let on_add = add_gradient_stop_action(models.stops.clone(), models.next_id.clone(), next_stop);
    let bindings = gradient_stop_bindings(stops, on_remove);

    GradientEditor::new(bindings)
        .angle_degrees(Some(models.angle_degrees.clone()))
        .on_add_stop(Some(on_add))
        .options(GradientEditorOptions {
            id_source: Some(Arc::from("imui_editor_proof_demo.gradient")),
            test_id: Some(Arc::from("imui-editor-proof.editor.gradient")),
            preview_test_id: Some(Arc::from("imui-editor-proof.editor.gradient.preview")),
            stops_test_id: Some(Arc::from("imui-editor-proof.editor.gradient.stops")),
            add_stop_test_id: Some(Arc::from("imui-editor-proof.editor.gradient.add-stop")),
            ..Default::default()
        })
        .into_element(cx)
}

fn remove_gradient_stop_action(stops_model: Model<Vec<GradientDemoStop>>) -> OnGradientStopAction {
    Arc::new(move |action_cx, stop_id| {
        let _ = action_cx.update_model(&stops_model, |stops| {
            stops.retain(|stop| stop.id != stop_id)
        });
        action_cx.request_redraw();
    })
}

fn add_gradient_stop_action(
    stops_model: Model<Vec<GradientDemoStop>>,
    next_id_model: Model<u64>,
    next_stop: GradientDemoStop,
) -> OnGradientAction {
    Arc::new(move |action_cx| {
        let inserted = action_cx
            .update_model(&stops_model, |stops| {
                if stops.iter().any(|stop| stop.id == next_stop.id) {
                    false
                } else {
                    stops.push(next_stop.clone());
                    true
                }
            })
            .unwrap_or(false);
        if inserted {
            let _ = action_cx.update_model(&next_id_model, |next_id| {
                *next_id = (*next_id).max(next_stop.id.saturating_add(1));
            });
            action_cx.request_redraw();
        }
    })
}

fn gradient_stop_bindings(
    stops: Vec<GradientDemoStop>,
    on_remove: OnGradientStopAction,
) -> Arc<[GradientStopBinding]> {
    stops
        .into_iter()
        .map(|s| GradientStopBinding {
            id: s.id,
            position: s.position,
            color: s.color,
            remove: Some(on_remove.clone()),
        })
        .collect::<Vec<_>>()
        .into()
}
