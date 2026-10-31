use super::ElementKernelState;
use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionCx, AccessibilityActionQueryCx,
};
use crate::action::{AccessibilityActionHooks, ActivateReason, PressableActionHooks};
use crate::declarative::ElementInstance;
use crate::widget::Invalidation;
use fret_core::{SemanticsAction, SemanticsActionRejectReason};

#[derive(Clone, Copy)]
enum AccessibilityInstanceDescriptor {
    TextInput,
    TextArea,
    Pressable {
        enabled: bool,
        hidden: bool,
        role: fret_core::SemanticsRole,
    },
    TextInputRegion {
        enabled: bool,
    },
    Scrollbar,
    SelectableText,
    Other,
}

impl AccessibilityInstanceDescriptor {
    fn of(instance: &ElementInstance) -> Self {
        match instance {
            ElementInstance::TextInput(_) => Self::TextInput,
            ElementInstance::TextArea(_) => Self::TextArea,
            ElementInstance::Pressable(props) => Self::Pressable {
                enabled: props.enabled,
                hidden: props.a11y.hidden,
                role: props.a11y.role.unwrap_or(fret_core::SemanticsRole::Button),
            },
            ElementInstance::TextInputRegion(props) => Self::TextInputRegion {
                enabled: props.enabled,
            },
            ElementInstance::Scrollbar(_) => Self::Scrollbar,
            ElementInstance::SelectableText(_) => Self::SelectableText,
            _ => Self::Other,
        }
    }
}

impl ElementKernelState {
    pub(super) fn accessibility_action_capabilities_impl(
        &self,
        cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        let mut capabilities = AccessibilityActionCapabilities {
            focus: self.products.is_focusable,
            scroll_by: self.products.can_scroll_descendant,
            ..AccessibilityActionCapabilities::default()
        };
        let Some(instance) = cx
            .phase
            .with_frame_record(cx.app, cx.window, cx.node, |record| {
                AccessibilityInstanceDescriptor::of(&record.instance)
            })
        else {
            return AccessibilityActionCapabilities::default();
        };
        let hook_stamp = cx
            .phase
            .accessibility_hook_stamp_for_node(cx.app, cx.window, cx.node);
        match instance {
            AccessibilityInstanceDescriptor::TextInput => {
                if let Some(input) = self.local.controlled_text.as_ref() {
                    capabilities = input.accessibility_action_capabilities(cx);
                } else if let Some(input) = self.local.text_input.as_ref() {
                    capabilities = input.accessibility_action_capabilities(cx);
                }
            }
            AccessibilityInstanceDescriptor::TextArea => {
                if let Some(area) = self.local.text_area.as_ref() {
                    capabilities = area.accessibility_action_capabilities(cx);
                }
            }
            AccessibilityInstanceDescriptor::Pressable {
                enabled,
                hidden,
                role,
            } => {
                capabilities.focus = enabled && !hidden;
                capabilities.invoke = enabled
                    && !hidden
                    && !matches!(
                        role,
                        fret_core::SemanticsRole::Slider
                            | fret_core::SemanticsRole::SpinButton
                            | fret_core::SemanticsRole::Splitter
                    )
                    && (cx.has_activation_handler() || hook_stamp.invoke);
            }
            AccessibilityInstanceDescriptor::TextInputRegion { enabled } => {
                capabilities.focus = enabled;
                capabilities.set_text_selection = enabled && hook_stamp.set_text_selection;
            }
            AccessibilityInstanceDescriptor::Scrollbar => {
                capabilities.scroll_by = true;
            }
            AccessibilityInstanceDescriptor::SelectableText => {
                capabilities.set_text_selection = true;
            }
            AccessibilityInstanceDescriptor::Other => {}
        }
        if hook_stamp.set_numeric_value {
            capabilities.set_value = Some(crate::accessibility::AccessibilityValueKind::Numeric);
        }
        capabilities.increment |= hook_stamp.increment;
        capabilities.decrement |= hook_stamp.decrement;
        capabilities
    }

    pub(super) fn validate_accessibility_action_impl(
        &self,
        action: &SemanticsAction,
    ) -> Result<(), SemanticsActionRejectReason> {
        if let Some(input) = self.local.controlled_text.as_ref() {
            input.validate_accessibility_action(action)?;
        } else if let Some(input) = self.local.text_input.as_ref() {
            input.validate_accessibility_action(action)?;
        }
        if let Some(area) = self.local.text_area.as_ref() {
            area.validate_accessibility_action(action)?;
        }
        Ok(())
    }

    pub(super) fn accessibility_action_impl(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &SemanticsAction,
    ) {
        let hook_stamp = cx
            .phase
            .accessibility_hook_stamp_for_node(cx.app, cx.window, cx.node);
        let numeric_hooks =
            if hook_stamp.set_numeric_value || hook_stamp.increment || hook_stamp.decrement {
                cx.phase
                    .try_with_element_state(
                        cx.app,
                        cx.window,
                        self.record.element(),
                        |hooks: &mut AccessibilityActionHooks| {
                            (
                                hooks.on_set_numeric_value.clone(),
                                hooks.on_increment.clone(),
                                hooks.on_decrement.clone(),
                            )
                        },
                    )
                    .unwrap_or_default()
            } else {
                Default::default()
            };
        match action {
            SemanticsAction::SetValue(fret_core::SemanticsActionValue::Numeric(value)) => {
                if hook_stamp.set_numeric_value
                    && let Some(handler) = numeric_hooks.0
                {
                    cx.with_action_cx(self.record.element(), |action_cx| {
                        handler(action_cx, *value)
                    });
                    return;
                }
            }
            SemanticsAction::Increment => {
                if hook_stamp.increment
                    && let Some(handler) = numeric_hooks.1
                {
                    cx.with_action_cx(self.record.element(), |action_cx| handler(action_cx));
                    return;
                }
            }
            SemanticsAction::Decrement => {
                if hook_stamp.decrement
                    && let Some(handler) = numeric_hooks.2
                {
                    cx.with_action_cx(self.record.element(), |action_cx| handler(action_cx));
                    return;
                }
            }
            _ => {}
        }
        let Some(record) =
            self.universal_element_instance_in_phase(&cx.phase, cx.app, cx.window, cx.node)
        else {
            return;
        };
        let instance = &record.instance;
        match (instance, action) {
            (ElementInstance::TextInput(_), _) => {
                if let Some(input) = self.local.controlled_text.as_mut() {
                    input.accessibility_action(cx, action);
                } else if let Some(input) = self.local.text_input.as_mut() {
                    input.accessibility_action(cx, action);
                }
            }
            (ElementInstance::TextArea(_), _) => {
                if let Some(area) = self.local.text_area.as_mut() {
                    area.accessibility_action(cx, action);
                }
            }
            (ElementInstance::TextInputRegion(props), SemanticsAction::SetTextSelection(range))
                if props.enabled && hook_stamp.set_text_selection =>
            {
                let hook = cx
                    .phase
                    .try_with_element_state(
                        cx.app,
                        cx.window,
                        self.record.element(),
                        |hooks: &mut crate::action::TextInputRegionActionHooks| {
                            hooks.on_set_selection.clone()
                        },
                    )
                    .flatten();
                if let Some(hook) = hook {
                    cx.with_action_cx(self.record.element(), |action_cx| {
                        let _ = hook(action_cx, range.anchor(), range.focus());
                    });
                }
            }
            (ElementInstance::Pressable(props), SemanticsAction::Invoke)
                if props.enabled && hook_stamp.invoke =>
            {
                let (hook, focus_hook) = cx
                    .phase
                    .try_with_element_state(
                        cx.app,
                        cx.window,
                        self.record.element(),
                        |hooks: &mut PressableActionHooks| {
                            (hooks.on_activate.clone(), hooks.on_activate_focus.clone())
                        },
                    )
                    .unwrap_or_default();
                // Accessibility invoke follows the existing non-pointer activation policy but
                // calls the hook directly; no keyboard event is synthesized and focus is only
                // changed when a focus-capable hook explicitly requests it.
                if let Some(hook) = hook {
                    cx.with_action_cx(self.record.element(), |action_cx| {
                        hook(action_cx, ActivateReason::Keyboard);
                    });
                }
                if let Some(hook) = focus_hook {
                    cx.with_focus_action_cx(self.record.element(), |action_cx| {
                        hook(action_cx, ActivateReason::Keyboard);
                    });
                }
            }
            (ElementInstance::SelectableText(props), SemanticsAction::SetTextSelection(range)) => {
                let text = &props.rich.text;
                let mut anchor = range.anchor() as usize;
                let mut caret = range.focus() as usize;
                crate::text_edit::utf8::clamp_selection_to_grapheme_boundaries(
                    text.as_ref(),
                    &mut anchor,
                    &mut caret,
                );
                let changed = cx
                    .phase
                    .with_window_state(cx.app, cx.window, |window_state| {
                        window_state.with_selectable_text_state(self.record.element(), |state| {
                            let changed = state.selection_anchor != anchor || state.caret != caret;
                            state.selection_anchor = anchor;
                            state.caret = caret;
                            changed
                        })
                    });
                if changed {
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }
            }
            _ => cx.perform_default_scroll_action(action, |scroll_cx, delta| {
                self.scroll_by(scroll_cx, delta)
            }),
        }
    }
}
