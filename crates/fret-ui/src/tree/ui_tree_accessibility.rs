use super::*;
use crate::accessibility::{
    AccessibilityActionCx, AccessibilityActionKind, AccessibilityActionOperation,
    AccessibilityActionQueryCx, AccessibilityBinding, AccessibilityBindingKey,
};
use fret_core::{
    PublishedSemanticsSnapshot, SemanticsAction, SemanticsActionOutcome,
    SemanticsActionRejectReason, SemanticsActionRequest, SemanticsActionValue, SemanticsNode,
};

impl UiTree {
    /// Returns the exact semantics publication whose coordinates must accompany host actions.
    pub fn published_semantics_snapshot(&self) -> Option<&PublishedSemanticsSnapshot> {
        self.accessibility.publication()
    }

    pub(in crate::tree) fn bind_accessibility_actions(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        window: AppWindowId,
        nodes: &mut [SemanticsNode],
    ) -> HashMap<AccessibilityBindingKey, AccessibilityBinding> {
        const ACTION_KINDS: [AccessibilityActionKind; 8] = [
            AccessibilityActionKind::Focus,
            AccessibilityActionKind::Invoke,
            AccessibilityActionKind::SetValue,
            AccessibilityActionKind::Decrement,
            AccessibilityActionKind::Increment,
            AccessibilityActionKind::ScrollBy,
            AccessibilityActionKind::SetTextSelection,
            AccessibilityActionKind::ReplaceSelectedText,
        ];

        let mut bindings = HashMap::new();
        for semantics_node in nodes {
            let target = semantics_node.id;
            let Some(node) = self.nodes.get(target) else {
                semantics_node.actions = Default::default();
                continue;
            };
            let owner = StableNodeHandle::new(target, node.element_binding_generation);
            let element = node.element;
            let bounds = node.bounds;
            let activation_handler = self.activation_handler_for_node(target);
            let Some(widget) = node.kernel.as_ref() else {
                semantics_node.actions = Default::default();
                continue;
            };
            let mut query = AccessibilityActionQueryCx {
                app,
                node: target,
                phase: phase.reborrow(),
                window,
                element,
                bounds,
                activation_handler,
            };
            let capabilities = widget.accessibility_action_capabilities(&mut query);
            capabilities.retain_advertised(&mut semantics_node.actions);
            if semantics_node.flags.hidden {
                semantics_node.actions = Default::default();
            }

            for action in ACTION_KINDS {
                if !semantics_node_advertises(semantics_node, action) {
                    continue;
                }
                let operation = match (action, activation_handler) {
                    (AccessibilityActionKind::Invoke, Some(handler)) => {
                        Some(AccessibilityActionOperation::TypedActivate(handler))
                    }
                    _ => capabilities.operation_for(action),
                };
                let Some(operation) = operation else {
                    continue;
                };
                bindings.insert(
                    AccessibilityBindingKey { target, action },
                    AccessibilityBinding { owner, operation },
                );
            }
        }
        bindings
    }

    pub(in crate::tree) fn publish_accessibility_snapshot(
        &mut self,
        snapshot: Arc<SemanticsSnapshot>,
        bindings: HashMap<AccessibilityBindingKey, AccessibilityBinding>,
    ) {
        self.accessibility.publish(snapshot, bindings);
    }

    /// Dispatches one accessibility request against the exact semantics publication that
    /// advertised it.
    pub fn dispatch_accessibility_action(
        &mut self,
        app: &mut fret_runtime::Application,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        let mut phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.dispatch_accessibility_action_in_phase(app, &mut phase, request)
    }

    pub(crate) fn dispatch_accessibility_action_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        let reject = |reason| SemanticsActionOutcome::Rejected(reason);
        let Some(window) = self.window else {
            return reject(SemanticsActionRejectReason::WrongWindow);
        };
        if request.window != window {
            return reject(SemanticsActionRejectReason::WrongWindow);
        }
        if request.tree != self.accessibility.tree() {
            return reject(SemanticsActionRejectReason::StaleTree);
        }

        let Some(publication) = self.accessibility.publication() else {
            return reject(SemanticsActionRejectReason::StaleSnapshot);
        };
        if request.revision != publication.revision() {
            return reject(SemanticsActionRejectReason::StaleSnapshot);
        }
        let Some(semantics_node) = self.accessibility.published_node(request.target) else {
            return reject(SemanticsActionRejectReason::StaleTarget);
        };

        if !self.node_is_reachable_from_layer_forest(request.target) {
            return reject(SemanticsActionRejectReason::StaleTarget);
        }
        if self.semantics_dirty
            && !self.accessibility.admits_dirty_action(
                app.tick_id(),
                request.tree,
                request.revision,
            )
        {
            return reject(SemanticsActionRejectReason::StaleSnapshot);
        }
        let Some(action_kind) = AccessibilityActionKind::of(&request.action) else {
            return reject(SemanticsActionRejectReason::UnsupportedAction);
        };
        let (active_roots, barrier_root) = if action_kind == AccessibilityActionKind::Focus {
            self.active_focus_layers()
        } else {
            self.active_input_layers()
        };
        if barrier_root.is_some()
            && !self
                .is_reachable_from_any_root_via_children(request.target, active_roots.as_slice())
        {
            return reject(SemanticsActionRejectReason::BarrierRejected);
        }
        if !semantics_node_advertises(semantics_node, action_kind) {
            return reject(SemanticsActionRejectReason::UnsupportedAction);
        }
        if semantics_node.flags.disabled {
            return reject(SemanticsActionRejectReason::Disabled);
        }
        if semantics_node.flags.read_only && action_requires_mutable_value(&request.action) {
            return reject(SemanticsActionRejectReason::ReadOnly);
        }
        if semantics_node.text_composition.is_some()
            && action_conflicts_with_composition(&request.action)
        {
            return reject(SemanticsActionRejectReason::ActiveComposition);
        }
        if !payload_is_valid(semantics_node, &request.action) {
            return reject(SemanticsActionRejectReason::InvalidPayload);
        }

        let Some(binding) = self.accessibility.binding(AccessibilityBindingKey {
            target: request.target,
            action: action_kind,
        }) else {
            return reject(SemanticsActionRejectReason::StaleHandler);
        };
        if !binding.owner.is_current(self) || binding.owner.node() != request.target {
            return reject(SemanticsActionRejectReason::StaleHandler);
        }
        if !binding.operation.value_matches(&request.action) {
            return reject(SemanticsActionRejectReason::InvalidPayload);
        }
        let Some(widget) = self
            .nodes
            .get(request.target)
            .and_then(|node| node.kernel.as_ref())
        else {
            return reject(SemanticsActionRejectReason::StaleHandler);
        };
        if let Err(reason) = widget.validate_accessibility_action(&request.action) {
            return reject(reason);
        }

        match binding.operation {
            AccessibilityActionOperation::Focus => {
                let previous = self.focus;
                self.set_focus(Some(request.target));
                debug_assert_eq!(self.focus, Some(request.target));
                if let Some(previous) = previous {
                    self.mark_invalidation(previous, Invalidation::Paint);
                }
                self.mark_invalidation(request.target, Invalidation::Paint);
            }
            AccessibilityActionOperation::TypedActivate(handler) => {
                let Some(element) = self.nodes.get(request.target).and_then(|node| node.element)
                else {
                    return reject(SemanticsActionRejectReason::StaleHandler);
                };
                let mut requested_focus_target = None;
                if let Err(error) = handler.invoke_activate_in_phase(
                    app,
                    phase.reborrow(),
                    window,
                    element,
                    crate::action::ActivateReason::Keyboard,
                    crate::authoring::ActivateOutcome::none(),
                    &mut requested_focus_target,
                ) {
                    phase.reject_dispatch(error);
                    return reject(SemanticsActionRejectReason::StaleHandler);
                }
                self.apply_accessibility_focus_request_in_phase(app, phase, requested_focus_target);
            }
            _ => {
                let Some((element, bounds)) = self
                    .nodes
                    .get(request.target)
                    .map(|node| (node.element, node.bounds))
                else {
                    return reject(SemanticsActionRejectReason::StaleHandler);
                };
                let effects = self.with_node_kernel_mut(request.target, |widget, _tree| {
                    let mut cx = AccessibilityActionCx::new_in_phase(
                        app,
                        phase.reborrow(),
                        request.target,
                        window,
                        element,
                        bounds,
                    );
                    widget.accessibility_action(&mut cx, &request.action);
                    cx.finish()
                });
                if binding.operation == AccessibilityActionOperation::WidgetScrollBy
                    && !effects.handled
                {
                    return reject(SemanticsActionRejectReason::UnsupportedAction);
                }
                self.apply_accessibility_action_effects(app, phase, request.target, effects);
            }
        }

        self.mark_semantics_dirty_for_node(request.target);
        self.request_redraw_coalesced(app);
        self.publish_window_runtime_snapshots_in_phase(app, phase);
        self.accessibility
            .admit_dirty_actions(app.tick_id(), request.tree, request.revision);
        SemanticsActionOutcome::Handled
    }

    pub(in crate::tree) fn apply_accessibility_focus_request_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        requested_focus_target: Option<crate::GlobalElementId>,
    ) {
        let Some(element) = requested_focus_target else {
            return;
        };
        let Some(node) =
            self.resolve_live_attached_node_for_element_in_phase(app, phase, self.window, element)
        else {
            return;
        };
        let (active_roots, _) = self.active_focus_layers();
        if !self.focus_request_is_allowed_in_phase(
            app,
            self.window,
            active_roots.as_slice(),
            node,
            None,
            phase,
        ) {
            return;
        }

        let previous = self.focus;
        self.set_focus(Some(node));
        if self.focus == Some(node) && previous != Some(node) {
            if let Some(previous) = previous {
                self.mark_invalidation(previous, Invalidation::Paint);
            }
            self.mark_invalidation(node, Invalidation::Paint);
        }
    }

    fn apply_accessibility_action_effects(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        target: NodeId,
        effects: crate::accessibility::AccessibilityActionEffects,
    ) {
        for (node, invalidation) in effects.invalidations {
            self.mark_invalidation(node, invalidation);
        }
        if effects.notify_requested {
            self.debug_record_notify_request(
                app.frame_id(),
                target,
                effects.notify_requested_location,
            );
            self.mark_invalidation_with_source(
                target,
                Invalidation::Paint,
                UiDebugInvalidationSource::Notify,
            );
        }
        self.apply_accessibility_focus_request_in_phase(app, phase, effects.requested_focus_target);
        if effects.redraw_requested {
            self.request_redraw_coalesced(app);
        }
    }
}

fn semantics_node_advertises(node: &SemanticsNode, action: AccessibilityActionKind) -> bool {
    match action {
        AccessibilityActionKind::Focus => node.actions.focus,
        AccessibilityActionKind::Invoke => node.actions.invoke,
        AccessibilityActionKind::SetValue => node.actions.set_value,
        AccessibilityActionKind::Decrement => node.actions.decrement,
        AccessibilityActionKind::Increment => node.actions.increment,
        AccessibilityActionKind::ScrollBy => node.actions.scroll_by,
        AccessibilityActionKind::SetTextSelection => node.actions.set_text_selection,
        AccessibilityActionKind::ReplaceSelectedText => node.actions.replace_selected_text,
    }
}

fn action_requires_mutable_value(action: &SemanticsAction) -> bool {
    matches!(
        action,
        SemanticsAction::SetValue(_)
            | SemanticsAction::Decrement
            | SemanticsAction::Increment
            | SemanticsAction::ReplaceSelectedText(_)
    )
}

fn action_conflicts_with_composition(action: &SemanticsAction) -> bool {
    matches!(
        action,
        SemanticsAction::SetValue(SemanticsActionValue::Text(_))
            | SemanticsAction::SetTextSelection(_)
            | SemanticsAction::ReplaceSelectedText(_)
    )
}

fn payload_is_valid(node: &SemanticsNode, action: &SemanticsAction) -> bool {
    match action {
        SemanticsAction::SetTextSelection(selection) => {
            let Some(value) = node.value.as_deref() else {
                return false;
            };
            let Ok(anchor) = usize::try_from(selection.anchor()) else {
                return false;
            };
            let Ok(focus) = usize::try_from(selection.focus()) else {
                return false;
            };
            anchor <= value.len()
                && focus <= value.len()
                && value.is_char_boundary(anchor)
                && value.is_char_boundary(focus)
        }
        SemanticsAction::ScrollBy(delta) => {
            AccessibilityActionCx::scroll_delta_as_point(*delta).is_some()
        }
        SemanticsAction::SetValue(SemanticsActionValue::Numeric(value)) => value.get().is_finite(),
        _ => true,
    }
}
