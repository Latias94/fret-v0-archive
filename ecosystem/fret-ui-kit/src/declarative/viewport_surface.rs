//! Viewport surface helpers (Tier A embedding).
//!
//! This module provides a reusable declarative wrapper that:
//! - composites an app-owned `RenderTargetId` into the UI tree (ADR 0007),
//! - forwards pointer + wheel input as `Effect::ViewportInput` (ADR 0132),
//! - keeps mapping semantics consistent with `ViewportMapping` (contain/cover/stretch).

use std::sync::Arc;

use fret_core::{
    MouseButton, RenderTargetId, ViewportFit, ViewportInputEvent, ViewportInputKind,
    ViewportMapping,
};
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::action::{OnPointerCancel, OnPointerDown, OnPointerMove, OnPointerUp, OnWheel};
use fret_ui::element::{AnyElement, Length, PointerRegionProps};

use super::controllable_state::use_controllable_model;

#[derive(Debug, Clone, Copy)]
pub struct ViewportSurfacePanelProps {
    pub target: RenderTargetId,
    pub target_px_size: (u32, u32),
    pub fit: ViewportFit,
    pub opacity: f32,
    /// When enabled, forwards pointer + wheel events as `Effect::ViewportInput`.
    pub forward_input: bool,
}

impl Default for ViewportSurfacePanelProps {
    fn default() -> Self {
        Self {
            target: RenderTargetId::default(),
            target_px_size: (1, 1),
            fit: ViewportFit::Stretch,
            opacity: 1.0,
            forward_input: true,
        }
    }
}

fn mapping_for(host_bounds: fret_core::Rect, props: ViewportSurfacePanelProps) -> ViewportMapping {
    ViewportMapping {
        content_rect: host_bounds,
        target_px_size: props.target_px_size,
        fit: props.fit,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_viewport_input(
    action_cx: &mut fret_ui::action::PointerActionCx<'_>,
    props: ViewportSurfacePanelProps,
    pixels_per_point: f32,
    pointer_id: fret_core::PointerId,
    pointer_type: fret_core::PointerType,
    position: fret_core::Point,
    kind: ViewportInputKind,
    clamped: bool,
) -> bool {
    let mapping = mapping_for(action_cx.bounds(), props);
    let Some(event) = ViewportInputEvent::from_mapping_window_point_maybe_clamped(
        action_cx.window(),
        props.target,
        &mapping,
        pixels_per_point,
        pointer_id,
        pointer_type,
        position,
        kind,
        clamped,
    ) else {
        return false;
    };

    action_cx.emit_viewport_input(event);
    true
}

#[track_caller]
pub fn viewport_surface_panel(
    cx: &mut ElementContext<'_>,
    props: ViewportSurfacePanelProps,
) -> AnyElement {
    let capture_button: Model<Option<MouseButton>> =
        use_controllable_model(cx, None::<Model<Option<MouseButton>>>, || None).model();
    let last_position: Model<Option<fret_core::Point>> =
        use_controllable_model(cx, None::<Model<Option<fret_core::Point>>>, || None).model();

    let props_c = props;
    let capture_button_c = capture_button.clone();
    let last_position_c = last_position.clone();
    let on_down: OnPointerDown = Arc::new(
        move |action_cx: &mut fret_ui::action::PointerActionCx<'_>,
              down: fret_ui::action::PointerDownCx| {
            if !props_c.forward_input {
                return false;
            }

            let _ = action_cx.update_model(&last_position_c, |p| *p = Some(down.position));
            let ok = push_viewport_input(
                action_cx,
                props_c,
                down.pixels_per_point,
                down.pointer_id,
                down.pointer_type,
                down.position,
                ViewportInputKind::PointerDown {
                    button: down.button,
                    modifiers: down.modifiers,
                    click_count: down.click_count,
                },
                false,
            );
            if !ok {
                return false;
            }

            action_cx.capture_pointer();
            let _ = action_cx.update_model(&capture_button_c, |b| *b = Some(down.button));
            action_cx.request_redraw();
            true
        },
    );

    let props_c = props;
    let capture_button_c = capture_button.clone();
    let last_position_c = last_position.clone();
    let on_move: OnPointerMove = Arc::new(
        move |action_cx: &mut fret_ui::action::PointerActionCx<'_>,
              mv: fret_ui::action::PointerMoveCx| {
            if !props_c.forward_input {
                return false;
            }

            let _ = action_cx.update_model(&last_position_c, |p| *p = Some(mv.position));
            let captured = action_cx
                .update_model(&capture_button_c, |b| *b)
                .flatten()
                .is_some();

            push_viewport_input(
                action_cx,
                props_c,
                mv.pixels_per_point,
                mv.pointer_id,
                mv.pointer_type,
                mv.position,
                ViewportInputKind::PointerMove {
                    buttons: mv.buttons,
                    modifiers: mv.modifiers,
                },
                captured,
            )
        },
    );

    let props_c = props;
    let capture_button_c = capture_button.clone();
    let last_position_c = last_position.clone();
    let on_up: OnPointerUp = Arc::new(
        move |action_cx: &mut fret_ui::action::PointerActionCx<'_>,
              up: fret_ui::action::PointerUpCx| {
            if !props_c.forward_input {
                return false;
            }

            let _ = action_cx.update_model(&last_position_c, |p| *p = Some(up.position));
            let captured_button = action_cx.update_model(&capture_button_c, |b| *b).flatten();

            let clamped = captured_button.is_some();
            let ok = push_viewport_input(
                action_cx,
                props_c,
                up.pixels_per_point,
                up.pointer_id,
                up.pointer_type,
                up.position,
                ViewportInputKind::PointerUp {
                    button: up.button,
                    modifiers: up.modifiers,
                    is_click: up.is_click,
                    click_count: up.click_count,
                },
                clamped,
            );

            if clamped {
                action_cx.release_pointer_capture();
            }
            let _ = action_cx.update_model(&capture_button_c, |b| *b = None);
            if clamped {
                action_cx.request_redraw();
            }
            ok
        },
    );

    let props_c = props;
    let on_wheel: OnWheel = Arc::new(
        move |action_cx: &mut fret_ui::action::PointerActionCx<'_>,
              wheel: fret_ui::action::WheelCx| {
            if !props_c.forward_input {
                return false;
            }

            push_viewport_input(
                action_cx,
                props_c,
                wheel.pixels_per_point,
                wheel.pointer_id,
                wheel.pointer_type,
                wheel.position,
                ViewportInputKind::Wheel {
                    delta: wheel.delta,
                    modifiers: wheel.modifiers,
                },
                false,
            )
        },
    );

    let props_c = props;
    let capture_button_c = capture_button.clone();
    let last_position_c = last_position.clone();
    let on_cancel: OnPointerCancel = Arc::new(
        move |action_cx: &mut fret_ui::action::PointerActionCx<'_>,
              cancel: fret_ui::action::PointerCancelCx| {
            if !props_c.forward_input {
                return false;
            }

            let position = cancel
                .position
                .or_else(|| action_cx.update_model(&last_position_c, |p| *p).flatten())
                .unwrap_or_else(|| action_cx.bounds().origin);

            let captured = action_cx
                .update_model(&capture_button_c, |b| *b)
                .flatten()
                .is_some();

            let ok = push_viewport_input(
                action_cx,
                props_c,
                cancel.pixels_per_point,
                cancel.pointer_id,
                cancel.pointer_type,
                position,
                ViewportInputKind::PointerCancel {
                    buttons: cancel.buttons,
                    modifiers: cancel.modifiers,
                    reason: cancel.reason,
                },
                captured,
            );

            let _ = action_cx.update_model(&capture_button_c, |b| *b = None);
            let _ = action_cx.update_model(&last_position_c, |p| *p = None);
            if captured {
                action_cx.release_pointer_capture();
                action_cx.request_redraw();
            }

            ok
        },
    );

    let mut region = PointerRegionProps::default();
    region.layout.size.width = Length::Fill;
    region.layout.size.height = Length::Fill;

    cx.pointer_region(region, |cx| {
        cx.pointer_region_on_pointer_down(on_down);
        cx.pointer_region_on_pointer_move(on_move);
        cx.pointer_region_on_pointer_up(on_up);
        cx.pointer_region_on_pointer_cancel(on_cancel);
        cx.pointer_region_on_wheel(on_wheel);

        let mut props2 = fret_ui::element::ViewportSurfaceProps::new(props.target);
        props2.layout.size.width = Length::Fill;
        props2.layout.size.height = Length::Fill;
        props2.target_px_size = props.target_px_size;
        props2.fit = props.fit;
        props2.opacity = props.opacity;
        vec![cx.viewport_surface_props(props2)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use fret_core::scene::SceneOp;
    use fret_core::{
        AppWindowId, Event, FrameId, Modifiers, MouseButton, PathConstraints, PathId, PathMetrics,
        PathService, Point, PointerEvent, PointerId, PointerType, Px, Rect, Scene, Size, SvgId,
        SvgService, TextBlobId, TextConstraints, TextInput, TextMetrics, TextService,
    };
    use fret_runtime::Application;
    use fret_ui::UiTree;

    #[derive(Default)]
    struct FakeServices;

    impl TextService for FakeServices {
        fn prepare(
            &mut self,
            _input: &TextInput,
            _constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            (
                TextBlobId::default(),
                TextMetrics {
                    size: Size::default(),
                    baseline: Px(0.0),
                },
            )
        }

        fn release(&mut self, _blob: TextBlobId) {}
    }

    impl PathService for FakeServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: PathConstraints,
        ) -> (PathId, PathMetrics) {
            (PathId::default(), PathMetrics::default())
        }

        fn release(&mut self, _path: PathId) {}
    }

    impl SvgService for FakeServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
            SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: SvgId) -> bool {
            true
        }
    }

    impl fret_core::MaterialService for FakeServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            Err(fret_core::MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            true
        }
    }

    #[test]
    fn viewport_surface_panel_fills_pointer_region_and_paints_surface() {
        let window = AppWindowId::default();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(200.0)),
        );
        let target = fret_core::RenderTargetId::default();
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let mut ui = UiTree::new();
        ui.set_window(window);
        let mut services = FakeServices;

        let root = fret_ui::declarative::render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "viewport-surface-panel-test",
            |cx| {
                vec![viewport_surface_panel(
                    cx,
                    ViewportSurfacePanelProps {
                        target,
                        target_px_size: (640, 360),
                        fit: ViewportFit::Contain,
                        opacity: 0.5,
                        forward_input: true,
                    },
                )]
            },
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut services, bounds, 1.0);

        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

        let viewport = scene.ops().iter().find_map(|op| match op {
            SceneOp::ViewportSurface {
                rect,
                target: op_target,
                opacity,
                ..
            } => Some((*rect, *op_target, *opacity)),
            _ => None,
        });
        let (rect, op_target, opacity) =
            viewport.expect("viewport surface panel should emit a surface scene op");
        assert_eq!(op_target, target);
        assert_eq!(opacity, 0.5);
        assert!(
            rect.size.width.0 > 0.0,
            "viewport surface width should be non-zero"
        );
        assert!(
            rect.size.height.0 > 0.0,
            "viewport surface height should be non-zero"
        );

        let pointer_region = ui.children(root)[0];
        let viewport_surface = ui.children(pointer_region)[0];
        assert_eq!(
            ui.debug_declarative_instance_kind(&mut app, window, pointer_region),
            Some("PointerRegion")
        );
        assert_eq!(
            ui.debug_declarative_instance_kind(&mut app, window, viewport_surface),
            Some("ViewportSurface")
        );
        assert_eq!(ui.debug_node_bounds(pointer_region), Some(bounds));
        assert_eq!(ui.debug_node_bounds(viewport_surface), Some(bounds));

        let _ = app.flush_effects();
        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::Pointer(PointerEvent::Down {
                position: Point::new(Px(10.0), Px(10.0)),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
                pointer_id: PointerId(7),
                pointer_type: PointerType::Mouse,
            }),
        );

        assert!(app.flush_effects().into_iter().any(|effect| {
            matches!(
                effect,
                fret_runtime::Effect::ViewportInput(ViewportInputEvent {
                    target: effect_target,
                    kind: ViewportInputKind::PointerDown { .. },
                    ..
                }) if effect_target == target
            )
        }));
    }
}
