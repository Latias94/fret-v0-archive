use fret_core::{
    Axis, Color, Corners, DrawOrder, Event, KeyCode, MouseButton, Point, PointerId, Px, Rect, Size,
};
use fret_runtime::{Application, ModelId, ModelUpdateError};

use super::{
    ResizablePanelGroupStyle, apply_handle_delta, compute_resizable_panel_group_layout,
    fractions_from_sizes, layout,
};
use crate::element::{RingPlacement, RingStyle};
use crate::resize_handle::ResizeHandle;
use crate::widget::{EventCx, LayoutCx, PaintCx, SemanticsCx};
use crate::{Invalidation, Theme};

type LayoutResult = (usize, bool, Vec<Rect>, Vec<Rect>, Vec<f32>, Vec<f32>, f32);

fn alpha_mul(mut c: Color, mul: f32) -> Color {
    c.a = (c.a * mul).clamp(0.0, 1.0);
    c
}

#[derive(Debug, Clone, Copy)]
struct DragState {
    pointer_id: PointerId,
    handle_ix: usize,
    grab_offset: f32,
}

pub struct BoundResizablePanelGroup {
    axis: Axis,
    model: ModelId,
    binding_stale: bool,
    enabled: bool,
    min_px: Vec<Px>,
    style: ResizablePanelGroupStyle,
    dragging: Option<DragState>,
    pending_capture_release: Option<PointerId>,
    hovered_handle_ix: Option<usize>,
    last_bounds: Rect,
    last_panel_count: usize,
    last_has_handle_children: bool,
    last_sizes: Vec<f32>,
    last_handle_rects: Vec<Rect>,
    last_handle_centers: Vec<f32>,
}

impl BoundResizablePanelGroup {
    /// Creates a non-owning binding from a stable model identity.
    pub fn new(axis: Axis, model: ModelId) -> Self {
        Self::from_model_id(axis, model)
    }

    pub(crate) fn from_model_id(axis: Axis, model: ModelId) -> Self {
        Self {
            axis,
            model,
            binding_stale: false,
            enabled: true,
            min_px: Vec::new(),
            style: ResizablePanelGroupStyle::default(),
            dragging: None,
            pending_capture_release: None,
            hovered_handle_ix: None,
            last_bounds: Rect::default(),
            last_panel_count: 0,
            last_has_handle_children: false,
            last_sizes: Vec::new(),
            last_handle_rects: Vec::new(),
            last_handle_centers: Vec::new(),
        }
    }

    pub(crate) fn set_model_id(&mut self, model: ModelId) {
        if self.model == model {
            return;
        }
        self.model = model;
        self.binding_stale = false;
        self.reset_binding_state();
    }

    pub fn model_id(&self) -> ModelId {
        self.model
    }

    pub fn set_axis(&mut self, axis: Axis) {
        if self.axis == axis {
            return;
        }
        self.axis = axis;
        self.reset_binding_state();
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.reset_interaction_state();
        }
    }

    pub fn set_min_px(&mut self, min_px: Vec<Px>) {
        self.min_px = min_px;
    }

    pub fn set_style(&mut self, style: ResizablePanelGroupStyle) {
        self.style = style;
    }

    pub fn cleanup_resources(&mut self, _services: &mut dyn fret_core::UiServices) {}

    fn effective_min_px(&self, count: usize, avail: f32) -> Vec<f32> {
        layout::effective_min_px_static(count, avail, &self.min_px)
    }

    fn read_model(&mut self, app: &Application) -> Option<Vec<f32>> {
        if self.binding_stale {
            return None;
        }
        match app.models().try_get_cloned_by_id::<Vec<f32>>(self.model) {
            Ok(Some(fractions)) => Some(fractions),
            Ok(None) => {
                self.mark_binding_stale();
                None
            }
            Err(ModelUpdateError::AlreadyLeased) => None,
            Err(err) => {
                #[cfg(debug_assertions)]
                tracing::warn!(
                    err = ?err,
                    model_id = ?self.model,
                    "resizable_panel_group: failed to read fractions model"
                );
                self.mark_binding_stale();
                None
            }
        }
    }

    fn compute_layout(&self, bounds: Rect, children_len: usize, raw: Vec<f32>) -> LayoutResult {
        // `ResizablePanelGroup` can optionally include per-handle children (for semantics or
        // additional decorations) in the pattern:
        // `[panel0, handle0, panel1, handle1, ..., panelN]`.
        //
        // Infer the intended panel count from the fractions model when available; this avoids
        // ambiguity when `children_len == 3` (either 3 panels, or 2 panels + 1 handle child).
        let mut panel_count = if raw.len() >= 2 {
            raw.len()
        } else {
            children_len
        };
        let has_handle_children = children_len == panel_count.saturating_mul(2).saturating_sub(1);
        if !has_handle_children && children_len != panel_count {
            panel_count = children_len;
        }

        let layout = compute_resizable_panel_group_layout(
            self.axis,
            bounds,
            panel_count,
            raw,
            self.style.gap,
            self.style.hit_thickness,
            &self.min_px,
        );
        (
            panel_count,
            has_handle_children,
            layout.panel_rects,
            layout.handle_hit_rects,
            layout.handle_centers,
            layout.sizes,
            layout.avail,
        )
    }

    fn update_model_sizes(&mut self, app: &mut Application, sizes: &[f32], avail: f32) -> bool {
        let next = fractions_from_sizes(sizes, avail);
        match app
            .models_mut()
            .update_by_id::<Vec<f32>, _>(self.model, move |value| *value = next)
        {
            Ok(()) => true,
            Err(ModelUpdateError::AlreadyLeased) => false,
            Err(err) => {
                #[cfg(debug_assertions)]
                tracing::warn!(
                    err = ?err,
                    model_id = ?self.model,
                    "resizable_panel_group: failed to update fractions model"
                );
                self.mark_binding_stale();
                false
            }
        }
    }

    fn ensure_model_live(&mut self, app: &Application) -> bool {
        if self.binding_stale {
            return false;
        }
        if app.models().revision_by_id(self.model).is_some() {
            return true;
        }
        self.mark_binding_stale();
        false
    }

    fn mark_binding_stale(&mut self) {
        if !self.binding_stale {
            self.binding_stale = true;
            self.reset_binding_state();
        }
    }

    fn reset_binding_state(&mut self) {
        self.reset_interaction_state();
        self.last_bounds = Rect::default();
        self.last_panel_count = 0;
        self.last_has_handle_children = false;
        self.last_sizes.clear();
        self.last_handle_rects.clear();
        self.last_handle_centers.clear();
    }

    fn reset_interaction_state(&mut self) {
        if let Some(drag) = self.dragging.take() {
            self.pending_capture_release = Some(drag.pointer_id);
        }
        self.hovered_handle_ix = None;
    }

    fn release_pending_capture(&mut self, cx: &mut EventCx<'_>) -> bool {
        let Some(pointer_id) = self.pending_capture_release else {
            return false;
        };
        if cx.pointer_id != Some(pointer_id) {
            return false;
        }
        if cx.captured == Some(cx.node) {
            cx.release_pointer_capture();
        }
        self.pending_capture_release = None;
        true
    }

    fn finish_drag(&mut self, cx: &mut EventCx<'_>, clear_hover: bool) {
        if cx.captured == Some(cx.node) {
            cx.release_pointer_capture();
        }
        self.dragging = None;
        if clear_hover {
            self.hovered_handle_ix = None;
        }
        cx.invalidate_self(Invalidation::Paint);
        cx.request_redraw();
    }
}

impl BoundResizablePanelGroup {
    pub(crate) fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        let live = self.ensure_model_live(cx.app);
        cx.set_disabled(!self.enabled || !live);
    }

    pub(crate) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        if self.release_pending_capture(cx) {
            return;
        }

        match event {
            Event::Pointer(fret_core::PointerEvent::Up {
                pointer_id,
                button: MouseButton::Left,
                ..
            }) if self
                .dragging
                .is_some_and(|drag| drag.pointer_id == *pointer_id) =>
            {
                self.finish_drag(cx, false);
                cx.stop_propagation();
                return;
            }
            Event::PointerCancel(cancel)
                if self
                    .dragging
                    .is_some_and(|drag| drag.pointer_id == cancel.pointer_id) =>
            {
                self.finish_drag(cx, true);
                return;
            }
            _ => {}
        }

        let Some(raw) = self.read_model(cx.app) else {
            self.release_pending_capture(cx);
            return;
        };

        match event {
            Event::KeyDown { key, modifiers, .. } => {
                if !self.enabled {
                    return;
                }

                let step = if modifiers.shift {
                    32.0
                } else if modifiers.alt {
                    1.0
                } else {
                    8.0
                };

                let desired_delta = match (self.axis, *key) {
                    (Axis::Horizontal, KeyCode::ArrowLeft) => Some(-step),
                    (Axis::Horizontal, KeyCode::ArrowRight) => Some(step),
                    (Axis::Vertical, KeyCode::ArrowUp) => Some(-step),
                    (Axis::Vertical, KeyCode::ArrowDown) => Some(step),
                    _ => None,
                };
                let Some(desired_delta) = desired_delta else {
                    return;
                };

                self.last_bounds = cx.bounds;
                let children_len = cx.children.len();
                if children_len < 2 || self.style.hit_thickness.0 <= 0.0 {
                    return;
                }

                let (
                    panel_count,
                    has_handle_children,
                    _panel_rects,
                    handle_rects,
                    handle_centers,
                    sizes,
                    avail,
                ) = self.compute_layout(cx.bounds, children_len, raw);
                self.last_panel_count = panel_count;
                self.last_has_handle_children = has_handle_children;
                self.last_handle_rects = handle_rects;
                self.last_handle_centers = handle_centers;
                self.last_sizes = sizes;

                if !has_handle_children || panel_count < 2 {
                    return;
                }

                let Some(focus) = cx.focus else {
                    return;
                };

                let mut focused_handle_ix = None;
                for handle_ix in 0..panel_count.saturating_sub(1) {
                    let child_ix = handle_ix.saturating_mul(2).saturating_add(1);
                    if cx.children.get(child_ix).copied() == Some(focus) {
                        focused_handle_ix = Some(handle_ix);
                        break;
                    }
                }
                let Some(handle_ix) = focused_handle_ix else {
                    return;
                };

                let mins = self.effective_min_px(panel_count, avail);
                let mut sizes = self.last_sizes.clone();
                let actual = apply_handle_delta(handle_ix, desired_delta, &mut sizes, &mins);
                if actual.abs() > 1.0e-6 {
                    if !self.update_model_sizes(cx.app, &sizes, avail) {
                        self.release_pending_capture(cx);
                        return;
                    }
                    cx.invalidate_self(Invalidation::Layout);
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                } else {
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }

                cx.stop_propagation();
            }
            Event::Pointer(pe) => {
                if self.pending_capture_release.is_some() {
                    return;
                }
                self.last_bounds = cx.bounds;
                let children_len = cx.children.len();
                if children_len < 2 || self.style.hit_thickness.0 <= 0.0 {
                    return;
                }

                let (
                    panel_count,
                    has_handle_children,
                    _panel_rects,
                    handle_rects,
                    handle_centers,
                    sizes,
                    avail,
                ) = self.compute_layout(cx.bounds, children_len, raw);
                self.last_panel_count = panel_count;
                self.last_has_handle_children = has_handle_children;
                self.last_handle_rects = handle_rects;
                self.last_handle_centers = handle_centers;
                self.last_sizes = sizes;

                if panel_count < 2 {
                    return;
                }

                let mins = self.effective_min_px(panel_count, avail);

                match pe {
                    fret_core::PointerEvent::Move {
                        position,
                        pointer_id,
                        ..
                    } => {
                        if let Some(drag) = self.dragging {
                            if drag.pointer_id != *pointer_id {
                                return;
                            }
                            let Some(&old_center) = self.last_handle_centers.get(drag.handle_ix)
                            else {
                                return;
                            };
                            let desired_center =
                                layout::axis_pos(*position, self.axis) - drag.grab_offset;
                            let desired_delta = desired_center - old_center;

                            let mut sizes = self.last_sizes.clone();
                            let actual = apply_handle_delta(
                                drag.handle_ix,
                                desired_delta,
                                &mut sizes,
                                &mins,
                            );
                            if actual.abs() > 1.0e-6 {
                                if !self.update_model_sizes(cx.app, &sizes, avail) {
                                    self.release_pending_capture(cx);
                                    return;
                                }
                                cx.invalidate_self(Invalidation::Layout);
                                cx.invalidate_self(Invalidation::Paint);
                                cx.request_redraw();
                            }

                            cx.set_cursor_icon(
                                ResizeHandle {
                                    axis: self.axis,
                                    hit_thickness: self.style.hit_thickness,
                                    paint_device_px: self.style.paint_device_px,
                                }
                                .cursor_icon(),
                            );
                            cx.stop_propagation();
                            return;
                        }

                        if !self.enabled {
                            return;
                        }

                        let mut hovered = None;
                        for (i, rect) in self.last_handle_rects.iter().enumerate() {
                            if rect.contains(*position) {
                                hovered = Some(i);
                                break;
                            }
                        }
                        if hovered != self.hovered_handle_ix {
                            self.hovered_handle_ix = hovered;
                            cx.invalidate_self(Invalidation::Paint);
                            cx.request_redraw();
                        }

                        if self.hovered_handle_ix.is_some() {
                            cx.set_cursor_icon(
                                ResizeHandle {
                                    axis: self.axis,
                                    hit_thickness: self.style.hit_thickness,
                                    paint_device_px: self.style.paint_device_px,
                                }
                                .cursor_icon(),
                            );
                        }
                    }
                    fret_core::PointerEvent::Down {
                        position,
                        pointer_id,
                        button: MouseButton::Left,
                        ..
                    } => {
                        if !self.enabled {
                            return;
                        }
                        let mut picked = None;
                        for (i, rect) in self.last_handle_rects.iter().enumerate() {
                            if rect.contains(*position) {
                                picked = Some(i);
                                break;
                            }
                        }
                        let Some(handle_ix) = picked else {
                            return;
                        };
                        let Some(&center) = self.last_handle_centers.get(handle_ix) else {
                            return;
                        };

                        if has_handle_children {
                            let child_ix = handle_ix.saturating_mul(2).saturating_add(1);
                            if let Some(&child) = cx.children.get(child_ix) {
                                cx.request_focus(child);
                            }
                        }

                        cx.capture_pointer(cx.node);
                        self.dragging = Some(DragState {
                            pointer_id: *pointer_id,
                            handle_ix,
                            grab_offset: layout::axis_pos(*position, self.axis) - center,
                        });
                        self.hovered_handle_ix = Some(handle_ix);
                        cx.invalidate_self(Invalidation::Paint);
                        cx.request_redraw();
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(crate) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        cx.observe_model_id(self.model, Invalidation::Layout);

        self.last_bounds = cx.bounds;
        let children_len = cx.children.len();
        let raw = self.read_model(cx.app).unwrap_or_default();
        let (
            panel_count,
            has_handle_children,
            panel_rects,
            handle_rects,
            handle_centers,
            sizes,
            _avail,
        ) = self.compute_layout(cx.bounds, children_len, raw);
        self.last_panel_count = panel_count;
        self.last_has_handle_children = has_handle_children;
        self.last_handle_rects = handle_rects;
        self.last_handle_centers = handle_centers;
        self.last_sizes = sizes;

        if panel_count < 1 {
            return cx.available;
        }

        // Avoid registering viewport roots during "probe" layout passes (important for
        // scroll/virtualized descendants).
        if cx.pass_kind == crate::layout_pass::LayoutPassKind::Final {
            for (panel_ix, &rect) in panel_rects.iter().enumerate() {
                let child_ix = if has_handle_children {
                    panel_ix.saturating_mul(2)
                } else {
                    panel_ix
                };
                let Some(&child) = cx.children.get(child_ix) else {
                    continue;
                };
                let _ = cx.layout_viewport_root(child, rect);
            }

            if has_handle_children {
                for (handle_ix, &rect) in self.last_handle_rects.iter().enumerate() {
                    let child_ix = handle_ix.saturating_mul(2).saturating_add(1);
                    let Some(&child) = cx.children.get(child_ix) else {
                        continue;
                    };
                    let _ = cx.layout_in(child, rect);
                }
            }
            return cx.available;
        }

        for (panel_ix, &rect) in panel_rects.iter().enumerate() {
            let child_ix = if has_handle_children {
                panel_ix.saturating_mul(2)
            } else {
                panel_ix
            };
            let Some(&child) = cx.children.get(child_ix) else {
                continue;
            };
            let _ = cx.layout_in(child, rect);
        }

        if has_handle_children {
            for (handle_ix, &rect) in self.last_handle_rects.iter().enumerate() {
                let child_ix = handle_ix.saturating_mul(2).saturating_add(1);
                let Some(&child) = cx.children.get(child_ix) else {
                    continue;
                };
                let _ = cx.layout_in(child, rect);
            }
        }

        cx.available
    }

    pub(crate) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !self.ensure_model_live(cx.app) {
            return;
        }

        if self.last_has_handle_children {
            for panel_ix in 0..self.last_panel_count {
                let child_ix = panel_ix.saturating_mul(2);
                let Some(&child) = cx.children.get(child_ix) else {
                    continue;
                };
                if let Some(bounds) = cx.child_bounds(child) {
                    cx.paint(child, bounds);
                } else {
                    cx.paint(child, cx.bounds);
                }
            }
        } else {
            for &child in cx.children {
                if let Some(bounds) = cx.child_bounds(child) {
                    cx.paint(child, bounds);
                } else {
                    cx.paint(child, cx.bounds);
                }
            }
        }

        let theme = Theme::global(&*cx.app).snapshot();
        if self.style.handle_color.a <= 0.0 {
            self.style.handle_color = theme
                .color_by_key("border")
                .or_else(|| theme.color_by_key("input"))
                .unwrap_or(theme.colors.panel_border);
        }

        let handle = ResizeHandle {
            axis: self.axis,
            hit_thickness: self.style.hit_thickness,
            paint_device_px: self.style.paint_device_px,
        };

        let focus_visible = crate::focus_visible::is_focus_visible(cx.app, cx.window);
        for (i, center) in self.last_handle_centers.iter().copied().enumerate() {
            if focus_visible
                && self.last_has_handle_children
                && cx.focus.is_some_and(|focus| {
                    let child_ix = i.saturating_mul(2).saturating_add(1);
                    cx.children.get(child_ix).copied() == Some(focus)
                })
            {
                let ring = RingStyle {
                    placement: RingPlacement::Outset,
                    width: Px(1.0),
                    offset: Px(1.0),
                    color: theme
                        .color_by_key("ring")
                        .unwrap_or(theme.colors.focus_ring),
                    offset_color: Some(
                        theme
                            .color_by_key("ring-offset-background")
                            .unwrap_or_else(|| theme.color_token("background")),
                    ),
                    corner_radii: Corners::all(Px(0.0)),
                };
                let paint_rect = handle.paint_rect(cx.bounds, center, cx.scale_factor);
                let paint_thickness = match self.axis {
                    Axis::Horizontal => paint_rect.size.width,
                    Axis::Vertical => paint_rect.size.height,
                };
                let min_thickness = self.style.hit_thickness.min(Px(4.0));
                let thickness = Px(paint_thickness.0.max(min_thickness.0));
                let ring_rect = match self.axis {
                    Axis::Horizontal => Rect {
                        origin: Point::new(Px(center - thickness.0 * 0.5), cx.bounds.origin.y),
                        size: Size::new(thickness, cx.bounds.size.height),
                    },
                    Axis::Vertical => Rect {
                        origin: Point::new(cx.bounds.origin.x, Px(center - thickness.0 * 0.5)),
                        size: Size::new(cx.bounds.size.width, thickness),
                    },
                };
                crate::paint::paint_focus_ring(cx.scene, DrawOrder(9_990), ring_rect, ring);
            }

            let alpha = if let Some(drag) = self.dragging {
                if drag.handle_ix == i {
                    self.style.handle_drag_alpha
                } else {
                    self.style.handle_alpha
                }
            } else if self.hovered_handle_ix == Some(i) {
                self.style.handle_hover_alpha
            } else {
                self.style.handle_alpha
            };
            let color = alpha_mul(self.style.handle_color, alpha);
            handle.paint(
                cx.scene,
                DrawOrder(10_000),
                cx.bounds,
                center,
                cx.scale_factor,
                color,
            );
        }

        if self.last_has_handle_children {
            // Ensure handle children (e.g. shadcn `withHandle` grip chrome) paint over the handle
            // line, mirroring upstream `z-10` behavior.
            let handle_count = self.last_panel_count.saturating_sub(1);
            for handle_ix in 0..handle_count {
                let child_ix = handle_ix.saturating_mul(2).saturating_add(1);
                let Some(&child) = cx.children.get(child_ix) else {
                    continue;
                };
                if let Some(bounds) = cx.child_bounds(child) {
                    cx.paint(child, bounds);
                } else {
                    cx.paint(child, cx.bounds);
                }
            }
        }
    }
}

#[cfg(test)]
mod test_behavior {
    use super::*;
    use crate::widget::TestNodeBehavior;

    impl TestNodeBehavior for BoundResizablePanelGroup {
        fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
            BoundResizablePanelGroup::semantics(self, cx);
        }

        fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
            BoundResizablePanelGroup::event(self, cx, event);
        }

        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            BoundResizablePanelGroup::layout(self, cx)
        }

        fn paint(&mut self, cx: &mut PaintCx<'_>) {
            BoundResizablePanelGroup::paint(self, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leased_model_does_not_make_panel_binding_stale() {
        let mut app = Application::new();
        let fractions = app.models_mut().insert(vec![0.5_f32, 0.5_f32]);
        let mut group = BoundResizablePanelGroup::new(Axis::Horizontal, fractions.id());

        fractions
            .update(&mut app, |_value, cx| {
                assert_eq!(group.read_model(cx.app()), None);
                assert!(!group.binding_stale);

                assert!(!group.update_model_sizes(cx.app(), &[60.0, 40.0], 100.0));
                assert!(!group.binding_stale);
            })
            .expect("outer lease should complete");

        assert_eq!(group.read_model(&app), Some(vec![0.5, 0.5]));
        assert!(!group.binding_stale);
    }
}
