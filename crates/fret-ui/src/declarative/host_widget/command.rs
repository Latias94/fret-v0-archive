use super::super::frame::ElementInstance;
use super::super::prelude::*;
use super::super::{KernelCommandRoute, KernelElementKind};
use super::{
    ElementKernelState, action_source_test_id_for_node_in_phase,
    text_input_text_change_invalidation,
};
use crate::widget::{CommandAvailability, CommandAvailabilityCx, CommandCx};
use fret_runtime::CommandId;

impl ElementKernelState {
    pub(crate) fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
        let Some(window) = cx.window else {
            return false;
        };
        let managed_surface_command = cx
            .phase
            .try_with_element_state::<crate::managed_surface::ManagedSurfaceHooks, _>(
                &mut *cx.app,
                window,
                self.record.element(),
                |hooks| hooks.on_command.clone(),
            )
            .flatten();
        if let Some(managed_surface_command) = managed_surface_command {
            let mut managed_cx = crate::managed_surface::ManagedSurfaceCommandCx::new(cx);
            if (managed_surface_command)(&mut managed_cx, command) {
                managed_cx.stop_propagation();
                return true;
            }
        }

        let action_hooks = cx
            .phase
            .try_with_element_state::<crate::action::ActionRouteHooks, _>(
                &mut *cx.app,
                window,
                self.record.element(),
                |hooks| hooks.on_command_handlers(),
            )
            .unwrap_or_default();
        let legacy_hook = cx
            .phase
            .try_with_element_state::<crate::action::CommandActionHooks, _>(
                &mut *cx.app,
                window,
                self.record.element(),
                |hooks| hooks.on_command.clone(),
            )
            .flatten();
        if !action_hooks.is_empty() || legacy_hook.is_some() {
            let source_test_id =
                action_source_test_id_for_node_in_phase(&cx.phase, cx.app, window, cx.node);
            let mut requested_focus_target = None;
            for hook in action_hooks {
                let handled = {
                    let mut action_cx = crate::action::FocusActionCx::new_in_phase(
                        &mut *cx.app,
                        cx.phase.reborrow(),
                        window,
                        self.record.element(),
                        source_test_id.clone(),
                        Some(&mut cx.notify_requested),
                        Some(&mut cx.notify_requested_location),
                        &mut requested_focus_target,
                        None,
                    );
                    hook(&mut action_cx, command.clone())
                };
                if let Some(target) = requested_focus_target.take()
                    && let Some(node) = cx.tree.resolve_live_attached_node_for_element_in_phase(
                        &mut *cx.app,
                        &mut cx.phase,
                        Some(window),
                        target,
                    )
                {
                    cx.requested_focus = Some(node);
                }
                if handled {
                    cx.stop_propagation();
                    return true;
                }
            }
            if let Some(hook) = legacy_hook {
                let handled = {
                    let mut action_cx = crate::action::FocusActionCx::new_in_phase(
                        &mut *cx.app,
                        cx.phase.reborrow(),
                        window,
                        self.record.element(),
                        source_test_id,
                        Some(&mut cx.notify_requested),
                        Some(&mut cx.notify_requested_location),
                        &mut requested_focus_target,
                        None,
                    );
                    hook(&mut action_cx, command.clone())
                };
                if let Some(target) = requested_focus_target.take()
                    && let Some(node) = cx.tree.resolve_live_attached_node_for_element_in_phase(
                        &mut *cx.app,
                        &mut cx.phase,
                        Some(window),
                        target,
                    )
                {
                    cx.requested_focus = Some(node);
                }
                if handled {
                    cx.stop_propagation();
                    return true;
                }
            }
        }

        match self.record.kind().command_route() {
            Some(KernelCommandRoute::SelectableText) => {
                let Some(props) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::SelectableText,
                    |instance| match instance {
                        ElementInstance::SelectableText(props) => Some(props.clone()),
                        _ => None,
                    },
                ) else {
                    return false;
                };
                if cx.focus != Some(cx.node) {
                    return false;
                }
                if command.as_str() == "edit.copy" && !cx.input_ctx.caps.clipboard.text.write {
                    return false;
                }
                let (outcome, range) =
                    cx.phase
                        .with_window_state(&mut *cx.app, window, |window_state| {
                            window_state.with_selectable_text_state(
                                self.record.element(),
                                |state| {
                                    let outcome =
                                        crate::text_surface::apply_selectable_text_command(
                                            &props.rich.text,
                                            state,
                                            command.as_str(),
                                            cx.input_ctx.text_boundary_mode,
                                        );
                                    let range = match outcome {
                            crate::text_surface::SelectableTextCommandOutcome::Handled {
                                copy_range: Some(r),
                                ..
                            } => Some(r),
                            _ => None,
                        };
                                    (outcome, range)
                                },
                            )
                        });

                let crate::text_surface::SelectableTextCommandOutcome::Handled {
                    needs_repaint,
                    copy_range: _,
                } = outcome
                else {
                    return false;
                };

                if let Some((start, end)) = range
                    && end <= props.rich.text.len()
                    && let Some(sel) = props.rich.text.get(start..end)
                {
                    let token = cx.app.next_clipboard_token();
                    cx.app.push_effect(Effect::ClipboardWriteText {
                        window,
                        token,
                        text: sel.to_string(),
                    });
                }

                if needs_repaint {
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }

                cx.stop_propagation();
                true
            }
            Some(KernelCommandRoute::TextInput) => {
                let Some(props) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::TextInput,
                    |instance| match instance {
                        ElementInstance::TextInput(props) => Some(props.clone()),
                        _ => None,
                    },
                ) else {
                    return false;
                };
                if props.controlled_value().is_some() {
                    return self.controlled_text(&props).command(cx, command);
                }
                let input = self.text_input_for_model(
                    cx.app,
                    cx.window,
                    props.model_id().expect("legacy text input"),
                );
                let text_change_invalidation = text_input_text_change_invalidation(&props);
                input.set_enabled(props.enabled);
                input.set_focusable(props.focusable);
                input.set_read_only(props.read_only);
                input.set_obscure_text(props.obscure_text);
                input.set_chrome_style(props.chrome);
                input.set_text_style(props.text_style);
                input.set_placeholder(props.placeholder);
                input.set_insert_filter(props.insert_filter);
                input.set_text_change_invalidation(text_change_invalidation);
                input.set_submit_command(props.submit_command);
                input.set_cancel_command(props.cancel_command);
                crate::text_input::BoundTextInput::command(input, cx, command)
            }
            Some(KernelCommandRoute::TextArea) => {
                let Some(props) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::TextArea,
                    |instance| match instance {
                        ElementInstance::TextArea(props) => Some(props.clone()),
                        _ => None,
                    },
                ) else {
                    return false;
                };
                let area = self.text_area_for_model(cx.app, cx.window, props.model_id());
                area.set_enabled(props.enabled);
                area.set_focusable(props.focusable);
                area.set_read_only(props.read_only);
                area.set_allow_tab_input(props.allow_tab_input);
                area.set_style(props.chrome);
                area.set_text_style(props.text_style);
                area.set_min_height(props.min_height);
                area.set_max_height(props.max_height);
                crate::text_area::BoundTextArea::command(area, cx, command)
            }
            Some(KernelCommandRoute::FocusScope) => {
                let Some(props) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::FocusScope,
                    |instance| match instance {
                        ElementInstance::FocusScope(props) => Some(*props),
                        _ => None,
                    },
                ) else {
                    return false;
                };
                if !props.trap_focus {
                    return false;
                }
                let forward = match command.as_str() {
                    "focus.next" => Some(true),
                    "focus.previous" => Some(false),
                    _ => None,
                };
                let Some(forward) = forward else {
                    return false;
                };

                cx.tree.focus_traverse_in_roots_in_phase(
                    cx.app,
                    &mut cx.phase,
                    &[cx.node],
                    forward,
                    Some(cx.node),
                );
                cx.stop_propagation();
                true
            }
            None => false,
        }
    }

    pub(crate) fn command_availability(
        &self,
        cx: &mut CommandAvailabilityCx<'_>,
        command: &CommandId,
    ) -> CommandAvailability {
        let Some(window) = cx.window else {
            return CommandAvailability::NotHandled;
        };
        let managed_surface_availability = cx
            .phase
            .try_with_element_state(
                &mut *cx.app,
                window,
                self.record.element(),
                |hooks: &mut crate::managed_surface::ManagedSurfaceHooks| {
                    hooks.on_command_availability.clone()
                },
            )
            .flatten();
        if let Some(managed_surface_availability) = managed_surface_availability {
            let mut managed_cx =
                crate::managed_surface::ManagedSurfaceCommandAvailabilityCx::new(cx);
            let availability = (managed_surface_availability)(&mut managed_cx, command);
            if availability != CommandAvailability::NotHandled {
                return availability;
            }
        }

        let action_hooks = cx
            .phase
            .try_with_element_state(
                &mut *cx.app,
                window,
                self.record.element(),
                |hooks: &mut crate::action::ActionRouteHooks| {
                    hooks.on_command_availability_handlers_for(command)
                },
            )
            .unwrap_or_default();
        let legacy_hook = cx
            .phase
            .try_with_element_state(
                &mut *cx.app,
                window,
                self.record.element(),
                |hooks: &mut crate::action::CommandAvailabilityActionHooks| {
                    hooks.on_command_availability.clone()
                },
            )
            .flatten();
        if !action_hooks.is_empty() || legacy_hook.is_some() {
            let focus_in_subtree = cx
                .focus
                .map(|focus| cx.tree.is_descendant(cx.node, focus))
                .unwrap_or(false);
            let action_cx = crate::action::CommandAvailabilityActionCx::new(
                &*cx.app,
                window,
                self.record.element(),
                cx.node,
                cx.focus,
                focus_in_subtree,
                cx.input_ctx.clone(),
            );
            for hook in action_hooks {
                let availability = hook(&action_cx, command.clone());
                if availability != CommandAvailability::NotHandled {
                    return availability;
                }
            }
            if let Some(hook) = legacy_hook {
                let availability = hook(&action_cx, command.clone());
                if availability != CommandAvailability::NotHandled {
                    return availability;
                }
            }
        }

        match self.record.kind().command_route() {
            Some(KernelCommandRoute::SelectableText) => {
                let Some(has_any_text) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::SelectableText,
                    |instance| match instance {
                        ElementInstance::SelectableText(props) => Some(!props.rich.text.is_empty()),
                        _ => None,
                    },
                ) else {
                    return CommandAvailability::NotHandled;
                };
                if cx.focus != Some(cx.node) {
                    return CommandAvailability::NotHandled;
                }
                match command.as_str() {
                    "edit.select_all" => {
                        // A focused selectable text surface should always be able to select its full
                        // content (if non-empty), even though it is not an editable text input.
                        if has_any_text {
                            return CommandAvailability::Available;
                        }
                        return CommandAvailability::Blocked;
                    }
                    "edit.copy" => {
                        if !cx.input_ctx.caps.clipboard.text.write {
                            return CommandAvailability::Blocked;
                        }
                    }
                    _ => return CommandAvailability::NotHandled,
                }
                let has_selection =
                    cx.phase
                        .with_window_state(&mut *cx.app, window, |window_state| {
                            window_state
                                .with_selectable_text_state(self.record.element(), |state| {
                                    state.selection_anchor != state.caret
                                })
                        });
                if has_selection {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            Some(KernelCommandRoute::TextInput) => {
                let Some(()) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::TextInput,
                    |instance| matches!(instance, ElementInstance::TextInput(_)).then_some(()),
                ) else {
                    return CommandAvailability::NotHandled;
                };
                if let Some(input) = self.local.controlled_text.as_ref() {
                    return input.command_availability(cx, command);
                }
                self.local
                    .text_input
                    .as_ref()
                    .map(|input| {
                        crate::text_input::BoundTextInput::command_availability(input, cx, command)
                    })
                    .unwrap_or(CommandAvailability::NotHandled)
            }
            Some(KernelCommandRoute::TextArea) => {
                let Some(()) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::TextArea,
                    |instance| matches!(instance, ElementInstance::TextArea(_)).then_some(()),
                ) else {
                    return CommandAvailability::NotHandled;
                };
                self.local
                    .text_area
                    .as_ref()
                    .map(|area| {
                        crate::text_area::BoundTextArea::command_availability(area, cx, command)
                    })
                    .unwrap_or(CommandAvailability::NotHandled)
            }
            Some(KernelCommandRoute::FocusScope) => {
                let Some(props) = self.frame_props_in_phase(
                    &cx.phase,
                    cx.app,
                    window,
                    cx.node,
                    KernelElementKind::FocusScope,
                    |instance| match instance {
                        ElementInstance::FocusScope(props) => Some(*props),
                        _ => None,
                    },
                ) else {
                    return CommandAvailability::NotHandled;
                };
                if props.trap_focus {
                    match command.as_str() {
                        "focus.next" | "focus.previous" => CommandAvailability::Available,
                        _ => CommandAvailability::NotHandled,
                    }
                } else {
                    CommandAvailability::NotHandled
                }
            }
            None => CommandAvailability::NotHandled,
        }
    }
}
