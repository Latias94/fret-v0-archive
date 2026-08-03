mod state;

pub(crate) use state::{
    AccessibilityActionKind, AccessibilityActionOperation, AccessibilityBinding,
    AccessibilityBindingKey, AccessibilityState,
};

use crate::action::{ActionCx, FocusActionCx};
use crate::elements::GlobalElementId;
use crate::widget::{Invalidation, ScrollByCx, ScrollByResult, UiSourceLocation};
use fret_core::{
    AppWindowId, NodeId, Point, Px, Rect, SemanticsAction, SemanticsActionValue, SemanticsActions,
};
use fret_runtime::Application;

/// Value shape accepted by one widget's direct `SetValue` operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Numeric direct bindings are supplied by component crates.
pub enum AccessibilityValueKind {
    Text,
    Numeric,
}

/// Exact direct operations implemented by a widget.
///
/// Returning a capability is a contract that the node kernel handles that exact operation without
/// synthesizing an input event or searching another target.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AccessibilityActionCapabilities {
    pub focus: bool,
    pub invoke: bool,
    pub set_value: Option<AccessibilityValueKind>,
    pub decrement: bool,
    pub increment: bool,
    pub scroll_by: bool,
    pub set_text_selection: bool,
    pub replace_selected_text: bool,
}

impl AccessibilityActionCapabilities {
    pub(crate) fn operation_for(
        self,
        kind: AccessibilityActionKind,
    ) -> Option<AccessibilityActionOperation> {
        match kind {
            AccessibilityActionKind::Focus if self.focus => {
                Some(AccessibilityActionOperation::Focus)
            }
            AccessibilityActionKind::Invoke if self.invoke => {
                Some(AccessibilityActionOperation::WidgetInvoke)
            }
            AccessibilityActionKind::SetValue => self
                .set_value
                .map(AccessibilityActionOperation::WidgetSetValue),
            AccessibilityActionKind::Decrement if self.decrement => {
                Some(AccessibilityActionOperation::WidgetDecrement)
            }
            AccessibilityActionKind::Increment if self.increment => {
                Some(AccessibilityActionOperation::WidgetIncrement)
            }
            AccessibilityActionKind::ScrollBy if self.scroll_by => {
                Some(AccessibilityActionOperation::WidgetScrollBy)
            }
            AccessibilityActionKind::SetTextSelection if self.set_text_selection => {
                Some(AccessibilityActionOperation::WidgetSetTextSelection)
            }
            AccessibilityActionKind::ReplaceSelectedText if self.replace_selected_text => {
                Some(AccessibilityActionOperation::WidgetReplaceSelectedText)
            }
            _ => None,
        }
    }

    pub(crate) fn retain_advertised(self, advertised: &mut SemanticsActions) {
        advertised.focus &= self.focus;
        advertised.invoke &= self.invoke;
        advertised.set_value &= self.set_value.is_some();
        advertised.decrement &= self.decrement;
        advertised.increment &= self.increment;
        advertised.scroll_by &= self.scroll_by;
        advertised.set_text_selection &= self.set_text_selection;
        advertised.replace_selected_text &= self.replace_selected_text;
    }
}

impl AccessibilityActionOperation {
    pub(crate) fn value_matches(self, action: &SemanticsAction) -> bool {
        match (self, action) {
            (
                Self::WidgetSetValue(AccessibilityValueKind::Text),
                SemanticsAction::SetValue(SemanticsActionValue::Text(_)),
            )
            | (
                Self::WidgetSetValue(AccessibilityValueKind::Numeric),
                SemanticsAction::SetValue(SemanticsActionValue::Numeric(_)),
            ) => true,
            (Self::WidgetSetValue(_), _) => false,
            _ => true,
        }
    }
}

/// Pure capability-query context used while publishing a semantics snapshot.
#[allow(dead_code)] // Read-only getters support internal semantics integrations.
pub struct AccessibilityActionQueryCx<'a> {
    pub(crate) app: &'a mut Application,
    pub(crate) node: NodeId,
    pub(crate) phase: crate::window_phase::WindowUiPhase<'a>,
    pub(crate) window: AppWindowId,
    pub(crate) element: Option<GlobalElementId>,
    pub(crate) bounds: Rect,
    pub(crate) activation_handler: Option<crate::authoring::UiHandlerBinding>,
}

#[allow(dead_code)]
impl AccessibilityActionQueryCx<'_> {
    pub fn node(&self) -> NodeId {
        self.node
    }

    pub fn window(&self) -> AppWindowId {
        self.window
    }

    pub fn element(&self) -> Option<GlobalElementId> {
        self.element
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub(crate) fn has_activation_handler(&self) -> bool {
        self.activation_handler.is_some()
    }
}

/// Narrow mutation context for one already-validated accessibility action.
pub struct AccessibilityActionCx<'a> {
    pub(crate) app: &'a mut Application,
    pub(crate) node: NodeId,
    pub(crate) phase: crate::window_phase::WindowUiPhase<'a>,
    pub(crate) window: AppWindowId,
    pub(crate) element: Option<GlobalElementId>,
    pub(crate) bounds: Rect,
    effects: AccessibilityActionEffects,
}

#[allow(dead_code)] // Read-only getters support internal semantics integrations.
impl<'a> AccessibilityActionCx<'a> {
    pub(crate) fn new(
        app: &'a mut Application,
        node: NodeId,
        window: AppWindowId,
        element: Option<GlobalElementId>,
        bounds: Rect,
    ) -> Self {
        Self::new_in_phase(
            app,
            crate::window_phase::WindowUiPhase::legacy(Some(window)),
            node,
            window,
            element,
            bounds,
        )
    }

    pub(crate) fn new_in_phase(
        app: &'a mut Application,
        phase: crate::window_phase::WindowUiPhase<'a>,
        node: NodeId,
        window: AppWindowId,
        element: Option<GlobalElementId>,
        bounds: Rect,
    ) -> Self {
        Self {
            app,
            node,
            phase,
            window,
            element,
            bounds,
            effects: AccessibilityActionEffects::default(),
        }
    }

    pub fn invalidate(&mut self, node: NodeId, kind: Invalidation) {
        self.effects.invalidations.push((node, kind));
    }

    pub fn node(&self) -> NodeId {
        self.node
    }

    pub fn window(&self) -> AppWindowId {
        self.window
    }

    pub fn element(&self) -> Option<GlobalElementId> {
        self.element
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn request_focus(&mut self, target: GlobalElementId) {
        self.effects.requested_focus_target = Some(target);
    }

    pub fn invalidate_self(&mut self, kind: Invalidation) {
        self.invalidate(self.node, kind);
    }

    pub fn request_redraw(&mut self) {
        self.effects.redraw_requested = true;
    }

    pub(crate) fn with_action_cx<R>(
        &mut self,
        target: GlobalElementId,
        invoke: impl FnOnce(&mut ActionCx<'_>) -> R,
    ) -> R {
        let mut action_cx = ActionCx::new_in_phase(
            self.app,
            self.phase.reborrow(),
            self.window,
            target,
            None,
            Some(&mut self.effects.notify_requested),
            Some(&mut self.effects.notify_requested_location),
        );
        invoke(&mut action_cx)
    }

    pub(crate) fn with_focus_action_cx<R>(
        &mut self,
        target: GlobalElementId,
        invoke: impl FnOnce(&mut FocusActionCx<'_>) -> R,
    ) -> R {
        let mut action_cx = FocusActionCx::new_in_phase(
            self.app,
            self.phase.reborrow(),
            self.window,
            target,
            None,
            Some(&mut self.effects.notify_requested),
            Some(&mut self.effects.notify_requested_location),
            &mut self.effects.requested_focus_target,
            None,
        );
        invoke(&mut action_cx)
    }

    pub(crate) fn mark_handled(&mut self) {
        self.effects.handled = true;
    }

    pub(crate) fn perform_default_scroll_action(
        &mut self,
        action: &SemanticsAction,
        scroll_by: impl FnOnce(&mut ScrollByCx<'_>, Point) -> ScrollByResult,
    ) {
        let SemanticsAction::ScrollBy(delta) = action else {
            return;
        };
        let Some(delta) = Self::scroll_delta_as_point(*delta) else {
            return;
        };
        let mut scroll_cx = ScrollByCx {
            app: self.app,
            node: self.node,
            phase: self.phase.reborrow(),
            window: Some(self.window),
            bounds: self.bounds,
        };
        if let ScrollByResult::Handled { did_scroll: true } = scroll_by(&mut scroll_cx, delta) {
            self.mark_handled();
            self.invalidate_self(Invalidation::HitTestOnly);
            self.request_redraw();
        }
    }

    pub(crate) fn scroll_delta_as_point(delta: fret_core::SemanticsScrollDelta) -> Option<Point> {
        let x = delta.x();
        let y = delta.y();
        if x < f32::MIN as f64 || x > f32::MAX as f64 || y < f32::MIN as f64 || y > f32::MAX as f64
        {
            return None;
        }
        let x = x as f32;
        let y = y as f32;
        (x.is_finite() && y.is_finite()).then_some(Point::new(Px(x), Px(y)))
    }

    #[track_caller]
    pub fn notify(&mut self) {
        crate::action::mark_notify_requested(
            Some(&mut self.effects.notify_requested),
            Some(&mut self.effects.notify_requested_location),
        );
    }

    pub(crate) fn finish(self) -> AccessibilityActionEffects {
        self.effects
    }
}

#[derive(Default)]
pub(crate) struct AccessibilityActionEffects {
    pub(crate) invalidations: Vec<(NodeId, Invalidation)>,
    pub(crate) requested_focus_target: Option<GlobalElementId>,
    pub(crate) notify_requested: bool,
    pub(crate) notify_requested_location: Option<UiSourceLocation>,
    pub(crate) redraw_requested: bool,
    pub(crate) handled: bool,
}
