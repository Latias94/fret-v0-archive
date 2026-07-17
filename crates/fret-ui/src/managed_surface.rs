use std::any::Any;
use std::sync::Arc;

use fret_core::{AppWindowId, NodeId, Point, Rect, Size, UiServices};
use fret_runtime::{Application, CommandId};

use crate::Theme;
use crate::layout_constraints::LayoutConstraints;
use crate::layout_pass::LayoutPassKind;
use crate::widget::{
    CommandAvailability, CommandAvailabilityCx, CommandCx, EventCx, Invalidation, LayoutCx,
    PaintCx, PrepaintCx,
};

pub type OnManagedSurfaceLayout =
    Arc<dyn for<'a, 'b> Fn(&mut ManagedSurfaceLayoutCx<'a, 'b>) + 'static>;
pub type OnManagedSurfacePrepaint =
    Arc<dyn for<'a, 'b> Fn(&mut ManagedSurfacePrepaintCx<'a, 'b>) + 'static>;
pub type OnManagedSurfacePaint =
    Arc<dyn for<'a, 'b> Fn(&mut ManagedSurfacePaintCx<'a, 'b>) + 'static>;
pub type OnManagedSurfaceEvent =
    Arc<dyn for<'a, 'b> Fn(&mut ManagedSurfaceEventCx<'a, 'b>, &fret_core::Event) + 'static>;
pub type OnManagedSurfaceCommand =
    Arc<dyn for<'a, 'b> Fn(&mut ManagedSurfaceCommandCx<'a, 'b>, &CommandId) -> bool + 'static>;
pub type OnManagedSurfaceCommandAvailability = Arc<
    dyn for<'a, 'b> Fn(
            &mut ManagedSurfaceCommandAvailabilityCx<'a, 'b>,
            &CommandId,
        ) -> CommandAvailability
        + 'static,
>;

#[derive(Default)]
pub(crate) struct ManagedSurfaceHooks {
    pub on_layout: Option<OnManagedSurfaceLayout>,
    pub on_prepaint: Option<OnManagedSurfacePrepaint>,
    pub on_paint: Option<OnManagedSurfacePaint>,
    pub on_event: Option<OnManagedSurfaceEvent>,
    pub on_command: Option<OnManagedSurfaceCommand>,
    pub on_command_availability: Option<OnManagedSurfaceCommandAvailability>,
}

pub struct ManagedSurfaceLayoutCx<'a, 'b> {
    cx: &'a mut LayoutCx<'b>,
    laid_out: Vec<NodeId>,
    hit_test_rects: Option<Vec<Rect>>,
}

impl<'a, 'b> ManagedSurfaceLayoutCx<'a, 'b> {
    pub(crate) fn new(cx: &'a mut LayoutCx<'b>) -> Self {
        Self {
            cx,
            laid_out: Vec::new(),
            hit_test_rects: None,
        }
    }

    pub fn app(&mut self) -> &mut Application {
        self.cx.app
    }

    pub fn node(&self) -> NodeId {
        self.cx.node
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.cx.window
    }

    pub fn bounds(&self) -> Rect {
        self.cx.bounds
    }

    pub fn available(&self) -> Size {
        self.cx.available
    }

    pub fn children(&self) -> &[NodeId] {
        self.cx.children
    }

    pub fn theme(&mut self) -> &Theme {
        self.cx.theme()
    }

    pub fn layout_child(&mut self, child: NodeId, bounds: Rect) -> Size {
        let size = self.cx.layout_in(child, bounds);
        self.laid_out.push(child);
        size
    }

    pub fn layout_child_root(&mut self, child: NodeId, bounds: Rect) -> Size {
        let size = self.cx.layout_viewport_root(child, bounds);
        self.laid_out.push(child);
        size
    }

    pub fn measure_child(&mut self, child: NodeId, constraints: LayoutConstraints) -> Size {
        self.cx.measure_in(child, constraints)
    }

    pub fn layout_unplaced_children(&mut self, bounds: Rect) {
        let child_count = self.cx.children.len();
        for idx in 0..child_count {
            let child = self.cx.children[idx];
            if self.laid_out.contains(&child) {
                continue;
            }
            let _ = self.layout_child(child, bounds);
        }
    }

    pub fn focus_in_subtree(&mut self) -> bool {
        self.cx
            .tree
            .focus_or_pending_focus_target_in_subtree(self.cx.node)
    }

    pub fn focus(&self) -> Option<NodeId> {
        self.cx.focus
    }

    pub fn request_focus(&mut self, node: NodeId) {
        self.cx.tree.set_focus(Some(node));
    }

    pub fn request_focus_element(&mut self, element: crate::GlobalElementId) {
        self.cx.tree.request_focus_element(self.cx.app, element);
    }

    pub fn set_hit_test_rects(&mut self, rects: impl IntoIterator<Item = Rect>) {
        let rects: Vec<Rect> = rects.into_iter().collect();
        self.hit_test_rects = Some(rects);
    }

    pub(crate) fn take_hit_test_rects(self) -> Option<Vec<Rect>> {
        self.hit_test_rects
    }

    pub fn set_output<T: Any>(&mut self, value: T) {
        if self.cx.pass_kind == LayoutPassKind::Final {
            self.cx.tree.set_prepaint_output(self.cx.node, value);
        }
    }

    pub fn output<T: Any>(&mut self) -> Option<&T> {
        self.cx.tree.prepaint_output(self.cx.node)
    }

    pub fn output_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.cx.tree.prepaint_output_mut(self.cx.node)
    }

    pub fn observe_global<T: Any>(&mut self, invalidation: Invalidation) {
        self.cx.observe_global::<T>(invalidation);
    }

    pub fn request_redraw(&mut self) {
        self.cx.request_redraw();
    }

    pub fn request_animation_frame(&mut self) {
        self.cx.request_animation_frame();
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ManagedSurfaceHitTestMask {
    rects: Vec<Rect>,
}

impl ManagedSurfaceHitTestMask {
    pub(crate) fn new(rects: Vec<Rect>) -> Self {
        Self { rects }
    }

    pub(crate) fn hit_test(&self, position: Point) -> bool {
        self.rects.iter().any(|rect| rect.contains(position))
    }
}

pub struct ManagedSurfacePrepaintCx<'a, 'b> {
    cx: &'a mut PrepaintCx<'b>,
}

impl<'a, 'b> ManagedSurfacePrepaintCx<'a, 'b> {
    pub(crate) fn new(cx: &'a mut PrepaintCx<'b>) -> Self {
        Self { cx }
    }

    pub fn app(&mut self) -> &mut Application {
        self.cx.app
    }

    pub fn node(&self) -> NodeId {
        self.cx.node
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.cx.window
    }

    pub fn bounds(&self) -> Rect {
        self.cx.bounds
    }

    pub fn theme(&self) -> &Theme {
        self.cx.theme()
    }

    pub fn set_output<T: Any>(&mut self, value: T) {
        self.cx.set_output(value);
    }

    pub fn output<T: Any>(&mut self) -> Option<&T> {
        self.cx.output()
    }

    pub fn output_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.cx.output_mut()
    }

    pub fn invalidate_self(&mut self, invalidation: Invalidation) {
        self.cx.invalidate_self(invalidation);
    }

    pub fn request_redraw(&mut self) {
        self.cx.request_redraw();
    }

    pub fn request_animation_frame(&mut self) {
        self.cx.request_animation_frame();
    }
}

pub struct ManagedSurfaceEventCx<'a, 'b> {
    cx: &'a mut EventCx<'b>,
}

impl<'a, 'b> ManagedSurfaceEventCx<'a, 'b> {
    pub(crate) fn new(cx: &'a mut EventCx<'b>) -> Self {
        Self { cx }
    }

    pub fn app(&mut self) -> &mut Application {
        self.cx.app
    }

    pub fn node(&self) -> NodeId {
        self.cx.node
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.cx.window
    }

    pub fn pointer_id(&self) -> Option<fret_core::PointerId> {
        self.cx.pointer_id
    }

    pub fn pointer_position_window(&self, event: &fret_core::Event) -> Option<fret_core::Point> {
        self.cx.pointer_position_window(event)
    }

    pub fn bounds(&self) -> Rect {
        self.cx.bounds
    }

    pub fn children(&self) -> &[NodeId] {
        self.cx.children
    }

    pub fn theme(&self) -> &Theme {
        self.cx.theme()
    }

    pub fn request_focus(&mut self, node: NodeId) {
        self.cx.request_focus(node);
    }

    pub fn request_focus_element(&mut self, element: crate::GlobalElementId) {
        self.cx.request_focus_element(element);
    }

    pub fn capture_pointer(&mut self, node: NodeId) {
        self.cx.capture_pointer(node);
    }

    pub fn release_pointer_capture(&mut self) {
        self.cx.release_pointer_capture();
    }

    pub fn set_cursor_icon(&mut self, icon: fret_core::CursorIcon) {
        self.cx.set_cursor_icon(icon);
    }

    pub fn invalidate_self(&mut self, invalidation: Invalidation) {
        self.cx.invalidate_self(invalidation);
    }

    pub fn request_redraw(&mut self) {
        self.cx.request_redraw();
    }

    pub fn notify(&mut self) {
        self.cx.notify();
    }

    pub fn push_effect(&mut self, effect: fret_runtime::Effect) {
        self.cx.app.push_effect(effect);
    }

    pub fn stop_propagation(&mut self) {
        self.cx.stop_propagation();
    }
}

pub struct ManagedSurfaceCommandCx<'a, 'b> {
    cx: &'a mut CommandCx<'b>,
}

impl<'a, 'b> ManagedSurfaceCommandCx<'a, 'b> {
    pub(crate) fn new(cx: &'a mut CommandCx<'b>) -> Self {
        Self { cx }
    }

    pub fn app(&mut self) -> &mut Application {
        self.cx.app
    }

    pub fn node(&self) -> NodeId {
        self.cx.node
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.cx.window
    }

    pub fn focus(&self) -> Option<NodeId> {
        self.cx.focus
    }

    pub fn request_focus(&mut self, node: NodeId) {
        self.cx.request_focus(node);
    }

    pub fn request_focus_element(&mut self, element: crate::GlobalElementId) {
        let Some(node) = self.cx.tree.resolve_live_attached_node_for_element(
            self.cx.app,
            self.cx.window,
            element,
        ) else {
            return;
        };
        self.cx.request_focus(node);
    }

    pub fn invalidate_self(&mut self, invalidation: Invalidation) {
        self.cx.invalidate_self(invalidation);
    }

    pub fn request_redraw(&mut self) {
        self.cx.request_redraw();
    }

    pub fn notify(&mut self) {
        self.cx.notify();
    }

    pub fn stop_propagation(&mut self) {
        self.cx.stop_propagation();
    }
}

pub struct ManagedSurfaceCommandAvailabilityCx<'a, 'b> {
    cx: &'a mut CommandAvailabilityCx<'b>,
}

impl<'a, 'b> ManagedSurfaceCommandAvailabilityCx<'a, 'b> {
    pub(crate) fn new(cx: &'a mut CommandAvailabilityCx<'b>) -> Self {
        Self { cx }
    }

    pub fn app(&mut self) -> &mut Application {
        self.cx.app
    }

    pub fn node(&self) -> NodeId {
        self.cx.node
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.cx.window
    }

    pub fn focus(&self) -> Option<NodeId> {
        self.cx.focus
    }

    pub fn focus_in_subtree(&self) -> bool {
        self.cx
            .focus
            .map(|focus| self.cx.tree.is_descendant(self.cx.node, focus))
            .unwrap_or(false)
    }
}

pub struct ManagedSurfacePaintCx<'a, 'b> {
    cx: &'a mut PaintCx<'b>,
}

impl<'a, 'b> ManagedSurfacePaintCx<'a, 'b> {
    pub(crate) fn new(cx: &'a mut PaintCx<'b>) -> Self {
        Self { cx }
    }

    pub fn app(&mut self) -> &mut Application {
        self.cx.app
    }

    pub fn node(&self) -> NodeId {
        self.cx.node
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.cx.window
    }

    pub fn bounds(&self) -> Rect {
        self.cx.bounds
    }

    pub fn scale_factor(&self) -> f32 {
        self.cx.scale_factor
    }

    pub fn children(&self) -> &[NodeId] {
        self.cx.children
    }

    pub fn theme(&mut self) -> &Theme {
        self.cx.theme()
    }

    pub fn services(&mut self) -> &mut dyn UiServices {
        self.cx.services
    }

    /// Keep a paint-time text blob alive until this managed surface is repainted or cleaned up.
    ///
    /// This is for transient text emitted directly by managed-surface paint hooks. The blob remains
    /// valid for the scene that references it, but the hook does not need to store resource ids in
    /// its own cross-frame output.
    pub fn release_text_blob_on_next_paint(&mut self, blob: fret_core::TextBlobId) {
        self.cx.release_text_blob_on_next_paint(blob);
    }

    pub fn child_bounds(&self, child: NodeId) -> Option<Rect> {
        self.cx.child_bounds(child)
    }

    pub fn scene(&mut self) -> &mut fret_core::Scene {
        self.cx.scene
    }

    pub fn paint_child(&mut self, child: NodeId, bounds: Rect) {
        self.cx.paint(child, bounds);
    }

    pub fn output<T: Any>(&mut self) -> Option<&T> {
        self.cx.prepaint_output()
    }

    pub fn output_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.cx.prepaint_output_mut()
    }

    pub fn observe_global<T: Any>(&mut self, invalidation: Invalidation) {
        self.cx.observe_global::<T>(invalidation);
    }

    pub fn request_redraw(&mut self) {
        self.cx.request_redraw();
    }

    pub fn request_animation_frame(&mut self) {
        self.cx.request_animation_frame();
    }

    pub fn request_animation_frame_paint_only(&mut self) {
        self.cx.request_animation_frame_paint_only();
    }
}
