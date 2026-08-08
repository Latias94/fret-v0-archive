use super::*;
use std::sync::Arc;

const PENDING_SHORTCUT_TIMEOUT: Duration = Duration::from_millis(1000);

fn report_keymap_resource_error(
    operation: &'static str,
    error: &fret_runtime::resource::ResourceError,
) {
    tracing::error!(
        operation,
        resource = ?fret_runtime::ui_resources::KEYMAP.id(),
        error = %error,
        "shortcut routing failed to read the Keymap Resource"
    );
}

#[derive(Debug, Clone)]
pub(super) struct CapturedKeystroke {
    pub(super) chord: KeyChord,
    pub(super) text: Option<String>,
}

impl CapturedKeystroke {
    fn retained_product_is_code_free(&self) -> bool {
        let Self { chord, text } = self;
        let _: &KeyChord = chord;
        let _: &Option<String> = text;
        true
    }
}

#[derive(Debug, Default, Clone)]
pub(super) struct PendingShortcut {
    pub(super) keystrokes: Vec<CapturedKeystroke>,
    pub(super) focus: Option<NodeId>,
    pub(super) barrier_root: Option<NodeId>,
    pub(super) fallback: Option<CommandId>,
    pub(super) timer: Option<fret_runtime::TimerToken>,
    pub(super) capture_next_text_input_key: Option<KeyCode>,
    pub(super) key_contexts: Vec<Arc<str>>,
}

impl PendingShortcut {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            keystrokes,
            focus: _,
            barrier_root: _,
            fallback,
            timer,
            capture_next_text_input_key: _,
            key_contexts,
        } = self;
        let _: &Option<CommandId> = fallback;
        let _: &Option<fret_runtime::TimerToken> = timer;
        let _: &[Arc<str>] = key_contexts;
        keystrokes
            .iter()
            .all(CapturedKeystroke::retained_product_is_code_free)
    }
}

pub(super) struct PointerDownOutsideParams<'a> {
    pub(super) input_ctx: &'a InputContext,
    pub(super) active_layer_roots: &'a [NodeId],
    pub(super) barrier_root: Option<NodeId>,
    pub(super) base_root: NodeId,
    pub(super) hit_layer_root: Option<NodeId>,
    pub(super) hit: Option<NodeId>,
    pub(super) event: &'a Event,
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct PointerDownOutsideOutcome {
    pub(super) dispatched: bool,
    pub(super) suppress_hit_test_dispatch: bool,
}

pub(super) struct KeydownShortcutParams<'a> {
    pub(super) input_ctx: &'a InputContext,
    pub(super) barrier_root: Option<NodeId>,
    pub(super) focus_is_text_input: bool,
    #[cfg(feature = "diagnostics")]
    pub(super) phase: fret_runtime::ShortcutRoutingPhase,
    #[cfg(feature = "diagnostics")]
    pub(super) deferred: bool,
    pub(super) key: KeyCode,
    pub(super) modifiers: fret_core::Modifiers,
    pub(super) repeat: bool,
}

impl UiTree {
    fn focus_chain_contains(&self, start: NodeId, target: NodeId) -> bool {
        let mut node = Some(start);
        while let Some(id) = node {
            if id == target {
                return true;
            }
            node = self.live_parent_in_layer_forest(id);
        }
        false
    }

    fn key_context_for_node_in_phase(
        &self,
        app: &mut fret_runtime::Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        node: NodeId,
    ) -> Option<Arc<str>> {
        let window = self.window?;
        phase
            .with_frame_record(app, window, node, |record| record.key_context.clone())
            .flatten()
    }

    #[cfg(test)]
    pub(super) fn shortcut_key_context_stack(
        &self,
        app: &mut fret_runtime::Application,
        barrier_root: Option<NodeId>,
    ) -> Vec<Arc<str>> {
        let phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.shortcut_key_context_stack_in_phase(app, &phase, barrier_root)
    }

    pub(super) fn shortcut_key_context_stack_in_phase(
        &self,
        app: &mut fret_runtime::Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        barrier_root: Option<NodeId>,
    ) -> Vec<Arc<str>> {
        let base_root = self
            .base_layer
            .and_then(|id| self.layers.get(id).map(|l| l.root));

        let start = if let Some(barrier_root) = barrier_root {
            match self.focus {
                Some(focus) if self.focus_chain_contains(focus, barrier_root) => Some(focus),
                _ => Some(barrier_root),
            }
        } else {
            self.focus.or(base_root)
        };

        let Some(mut node) = start else {
            return Vec::new();
        };

        let mut out: Vec<Arc<str>> = Vec::new();
        loop {
            if let Some(key_context) = self.key_context_for_node_in_phase(app, phase, node) {
                out.push(key_context);
            }

            if Some(node) == barrier_root {
                break;
            }
            let Some(parent) = self.live_parent_in_layer_forest(node) else {
                break;
            };
            node = parent;
        }

        out
    }

    #[cfg(feature = "diagnostics")]
    fn record_shortcut_routing_decision(
        &self,
        app: &mut fret_runtime::Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        params: &KeydownShortcutParams<'_>,
        outcome: fret_runtime::ShortcutRoutingOutcome,
        pending_sequence_len: u32,
        command: Option<fret_runtime::CommandId>,
        command_enabled: Option<bool>,
    ) {
        let Some(window) = self.window else {
            return;
        };
        let frame_id = app.frame_id();
        let ime_composing = self.ime_composing;
        let key_contexts = if !self.pending_shortcut.keystrokes.is_empty() {
            self.pending_shortcut.key_contexts.clone()
        } else {
            self.shortcut_key_context_stack_in_phase(app, phase, params.barrier_root)
        };
        app.with_global_mut_untracked(
            fret_runtime::WindowShortcutRoutingDiagnosticsStore::default,
            |store, _app| {
                store.record(
                    window,
                    fret_runtime::ShortcutRoutingDecision {
                        seq: 0,
                        frame_id,
                        phase: params.phase,
                        key: params.key,
                        modifiers: params.modifiers,
                        repeat: params.repeat,
                        deferred: params.deferred,
                        focus_is_text_input: params.focus_is_text_input,
                        ime_composing,
                        pending_sequence_len,
                        outcome,
                        command,
                        command_enabled,
                        key_contexts,
                    },
                );
            },
        );
    }

    fn command_is_enabled_for_shortcut_dispatch(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        fallback_input_ctx: &InputContext,
        command: &CommandId,
    ) -> bool {
        // Prefer evaluating widget-scoped command availability against the current UI tree state
        // instead of relying on the last published window gating snapshot.
        //
        // Rationale: modal barrier transitions can invalidate availability between frames, and
        // shortcuts should not get stuck reporting `command_disabled` after an overlay closes.
        let scope = app.commands().get(command.clone()).map(|m| m.scope);
        if matches!(scope, Some(fret_runtime::CommandScope::FocusedNode)) {
            return self.command_availability_in_phase(app, phase, command)
                == crate::widget::CommandAvailability::Available;
        }

        let Some(window) = self.window else {
            return true;
        };
        app.command_is_enabled_for_window_with_input_ctx_fallback(
            window,
            command,
            fallback_input_ctx.clone(),
        )
    }

    #[cfg(feature = "diagnostics")]
    pub(in crate::tree) fn record_shortcut_command_dispatch_source(
        &self,
        app: &mut fret_runtime::Application,
        command: &CommandId,
    ) {
        let Some(window) = self.window else {
            return;
        };
        crate::action::record_command_dispatch_source_if_enabled(
            app,
            window,
            command,
            fret_runtime::CommandDispatchSourceV1 {
                kind: fret_runtime::CommandDispatchSourceKindV1::Shortcut,
                element: None,
                test_id: None,
            },
        );
    }

    pub(in crate::tree) fn push_shortcut_command_effect(
        &self,
        app: &mut fret_runtime::Application,
        command: CommandId,
    ) {
        if self.window.is_some_and(|window| {
            !crate::action::command_dispatch_is_enabled(app, window, &command)
        }) {
            return;
        }
        #[cfg(feature = "diagnostics")]
        self.record_shortcut_command_dispatch_source(app, &command);
        app.push_effect(Effect::Command {
            window: self.window,
            command,
        });
    }

    fn dispatch_shortcut_command(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        command: CommandId,
    ) {
        #[cfg(feature = "diagnostics")]
        self.record_shortcut_command_dispatch_source(app, &command);
        if self.window.is_some() && self.dispatch_command_in_phase(app, services, phase, &command) {
            self.request_redraw_coalesced(app);
        } else {
            // `dispatch_command` consumes the pending source even when no widget handles the
            // command. Restore it before handing the command to the app driver.
            self.push_shortcut_command_effect(app, command);
        }
    }

    pub(super) fn sync_pending_shortcut_overlay_state(
        &mut self,
        app: &mut fret_runtime::Application,
        input_ctx: Option<&InputContext>,
    ) {
        let Some(window) = self.window else {
            return;
        };

        let sequence: Vec<KeyChord> = self
            .pending_shortcut
            .keystrokes
            .iter()
            .map(|s| s.chord)
            .collect();

        let input_ctx = input_ctx.cloned().unwrap_or_default();

        let mut continuations = if sequence.is_empty() {
            Vec::new()
        } else {
            match app.read_optional_resource(
                app.app_scope(),
                fret_runtime::ui_resources::KEYMAP,
                |service| {
                    service
                        .keymap
                        .continuations_with_key_contexts(
                            &input_ctx,
                            &self.pending_shortcut.key_contexts,
                            &sequence,
                        )
                        .into_iter()
                        .map(
                            |continuation| crate::pending_shortcut::PendingShortcutContinuation {
                                next: continuation.next,
                                command: continuation.matched.exact.clone().flatten(),
                                has_continuation: continuation.matched.has_continuation,
                            },
                        )
                        .collect::<Vec<_>>()
                },
            ) {
                Ok(Some(continuations)) => continuations,
                Ok(None) => Vec::new(),
                Err(error) => {
                    report_keymap_resource_error("pending-shortcut-overlay", &error);
                    Vec::new()
                }
            }
        };

        fn mods_key(mods: fret_core::Modifiers) -> u8 {
            (mods.ctrl as u8)
                | ((mods.shift as u8) << 1)
                | ((mods.alt as u8) << 2)
                | ((mods.meta as u8) << 3)
                | ((mods.alt_gr as u8) << 4)
        }
        fn key_key(key: KeyCode) -> u8 {
            match key {
                KeyCode::ArrowLeft => 0,
                KeyCode::ArrowRight => 1,
                KeyCode::ArrowUp => 2,
                KeyCode::ArrowDown => 3,
                _ => 255,
            }
        }

        continuations.sort_by(|a, b| {
            mods_key(a.next.mods)
                .cmp(&mods_key(b.next.mods))
                .then_with(|| key_key(a.next.key).cmp(&key_key(b.next.key)))
        });

        app.with_global_mut(
            crate::PendingShortcutOverlayState::default,
            |state, _app| {
                state.set_sequence(window, input_ctx, sequence, continuations);
            },
        );
    }

    pub(in crate::tree) fn refresh_pending_shortcut_overlay_state_if_needed(
        &mut self,
        app: &mut fret_runtime::Application,
        input_ctx: &InputContext,
    ) {
        if self.pending_shortcut.keystrokes.is_empty() {
            return;
        }
        self.sync_pending_shortcut_overlay_state(app, Some(input_ctx));
    }

    pub(super) fn should_defer_keydown_shortcut_matching_to_text_input(
        key: KeyCode,
        modifiers: fret_core::Modifiers,
        focus_is_text_input: bool,
    ) -> bool {
        if !focus_is_text_input {
            return false;
        }
        if modifiers.ctrl || modifiers.alt || modifiers.meta {
            return false;
        }
        matches!(
            key,
            KeyCode::Tab
                | KeyCode::Space
                | KeyCode::Enter
                | KeyCode::NumpadEnter
                | KeyCode::Escape
                | KeyCode::ArrowUp
                | KeyCode::ArrowDown
                | KeyCode::ArrowLeft
                | KeyCode::ArrowRight
                | KeyCode::Backspace
                | KeyCode::Delete
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::PageUp
                | KeyCode::PageDown
        )
    }

    #[cfg(test)]
    pub(super) fn handle_keydown_shortcuts(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        params: KeydownShortcutParams<'_>,
    ) -> bool {
        let mut phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.handle_keydown_shortcuts_in_phase(app, services, &mut phase, params)
    }

    pub(super) fn handle_keydown_shortcuts_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        params: KeydownShortcutParams<'_>,
    ) -> bool {
        if self.replaying_pending_shortcut {
            // Pending shortcut replay bypasses shortcut matching and sequence state.
            return false;
        }

        let computed_key_contexts = self
            .pending_shortcut
            .keystrokes
            .is_empty()
            .then(|| self.shortcut_key_context_stack_in_phase(app, phase, params.barrier_root));
        let key_contexts: &[Arc<str>] = match computed_key_contexts.as_ref() {
            Some(key_contexts) => key_contexts.as_slice(),
            None => self.pending_shortcut.key_contexts.as_slice(),
        };

        if params.repeat {
            // Allow key-repeat only for explicitly repeatable commands (e.g. text editing).
            let chord = KeyChord::new(params.key, params.modifiers);
            let command = match app.read_optional_resource(
                app.app_scope(),
                fret_runtime::ui_resources::KEYMAP,
                |service| {
                    service
                        .keymap
                        .resolve_with_key_contexts(params.input_ctx, key_contexts, chord)
                },
            ) {
                Ok(Some(command)) => command,
                Ok(None) => {
                    #[cfg(feature = "diagnostics")]
                    self.record_shortcut_routing_decision(
                        app,
                        phase,
                        &params,
                        fret_runtime::ShortcutRoutingOutcome::NoKeymap,
                        self.pending_shortcut
                            .keystrokes
                            .len()
                            .min(u32::MAX as usize) as u32,
                        None,
                        None,
                    );
                    return false;
                }
                Err(error) => {
                    report_keymap_resource_error("repeat-keydown", &error);
                    #[cfg(feature = "diagnostics")]
                    self.record_shortcut_routing_decision(
                        app,
                        phase,
                        &params,
                        fret_runtime::ShortcutRoutingOutcome::KeymapResourceError,
                        self.pending_shortcut
                            .keystrokes
                            .len()
                            .min(u32::MAX as usize) as u32,
                        None,
                        None,
                    );
                    return true;
                }
            };
            if let Some(command) = command
                && app
                    .commands()
                    .get(command.clone())
                    .is_some_and(|metadata| metadata.repeatable)
            {
                if self.command_is_enabled_for_shortcut_dispatch(
                    app,
                    phase,
                    params.input_ctx,
                    &command,
                ) {
                    #[cfg(feature = "diagnostics")]
                    self.record_shortcut_routing_decision(
                        app,
                        phase,
                        &params,
                        fret_runtime::ShortcutRoutingOutcome::CommandDispatched,
                        self.pending_shortcut
                            .keystrokes
                            .len()
                            .min(u32::MAX as usize) as u32,
                        Some(command.clone()),
                        Some(true),
                    );
                    self.suppress_text_input_until_key_up = Some(params.key);
                    self.dispatch_shortcut_command(app, services, phase, command);
                    return true;
                }

                #[cfg(feature = "diagnostics")]
                self.record_shortcut_routing_decision(
                    app,
                    phase,
                    &params,
                    fret_runtime::ShortcutRoutingOutcome::CommandDisabled,
                    self.pending_shortcut
                        .keystrokes
                        .len()
                        .min(u32::MAX as usize) as u32,
                    Some(command),
                    Some(false),
                );
                return false;
            }
            #[cfg(feature = "diagnostics")]
            self.record_shortcut_routing_decision(
                app,
                phase,
                &params,
                fret_runtime::ShortcutRoutingOutcome::NoMatch,
                self.pending_shortcut
                    .keystrokes
                    .len()
                    .min(u32::MAX as usize) as u32,
                None,
                None,
            );
            return false;
        }

        let chord = KeyChord::new(params.key, params.modifiers);

        if !self.pending_shortcut.keystrokes.is_empty() {
            self.pending_shortcut
                .keystrokes
                .push(CapturedKeystroke { chord, text: None });

            let sequence: Vec<KeyChord> = self
                .pending_shortcut
                .keystrokes
                .iter()
                .map(|s| s.chord)
                .collect();
            let matched = match app.read_optional_resource(
                app.app_scope(),
                fret_runtime::ui_resources::KEYMAP,
                |service| {
                    service.keymap.match_sequence_with_key_contexts(
                        params.input_ctx,
                        &self.pending_shortcut.key_contexts,
                        &sequence,
                    )
                },
            ) {
                Ok(Some(matched)) => matched,
                Ok(None) => {
                    #[cfg(feature = "diagnostics")]
                    self.record_shortcut_routing_decision(
                        app,
                        phase,
                        &params,
                        fret_runtime::ShortcutRoutingOutcome::NoKeymap,
                        sequence.len().min(u32::MAX as usize) as u32,
                        None,
                        None,
                    );
                    return false;
                }
                Err(error) => {
                    report_keymap_resource_error("pending-sequence-keydown", &error);
                    #[cfg(feature = "diagnostics")]
                    self.record_shortcut_routing_decision(
                        app,
                        phase,
                        &params,
                        fret_runtime::ShortcutRoutingOutcome::KeymapResourceError,
                        sequence.len().min(u32::MAX as usize) as u32,
                        None,
                        None,
                    );
                    self.clear_pending_shortcut(app);
                    return true;
                }
            };

            if matched.has_continuation {
                #[cfg(feature = "diagnostics")]
                self.record_shortcut_routing_decision(
                    app,
                    phase,
                    &params,
                    fret_runtime::ShortcutRoutingOutcome::SequenceContinuation,
                    sequence.len().min(u32::MAX as usize) as u32,
                    self.pending_shortcut.fallback.clone(),
                    None,
                );
                self.pending_shortcut.fallback = matched.exact.and_then(|c| c);
                self.pending_shortcut.focus = self.focus;
                self.pending_shortcut.barrier_root = params.barrier_root;
                self.pending_shortcut.capture_next_text_input_key = (params.focus_is_text_input
                    && !params.modifiers.ctrl
                    && !params.modifiers.meta)
                    .then_some(params.key);
                self.suppress_text_input_until_key_up = Some(params.key);
                self.schedule_pending_shortcut_timeout(app);
                self.sync_pending_shortcut_overlay_state(app, Some(params.input_ctx));
                return true;
            }

            if let Some(Some(command)) = matched.exact {
                if self.command_is_enabled_for_shortcut_dispatch(
                    app,
                    phase,
                    params.input_ctx,
                    &command,
                ) {
                    #[cfg(feature = "diagnostics")]
                    self.record_shortcut_routing_decision(
                        app,
                        phase,
                        &params,
                        fret_runtime::ShortcutRoutingOutcome::CommandDispatched,
                        sequence.len().min(u32::MAX as usize) as u32,
                        Some(command.clone()),
                        Some(true),
                    );
                    self.clear_pending_shortcut(app);
                    self.suppress_text_input_until_key_up = Some(params.key);
                    self.dispatch_shortcut_command(app, services, phase, command);
                    return true;
                }

                // Treat disabled commands as "not matched" so the keystrokes are replayed.
                #[cfg(feature = "diagnostics")]
                self.record_shortcut_routing_decision(
                    app,
                    phase,
                    &params,
                    fret_runtime::ShortcutRoutingOutcome::CommandDisabled,
                    sequence.len().min(u32::MAX as usize) as u32,
                    Some(command),
                    Some(false),
                );
                let pending = std::mem::take(&mut self.pending_shortcut);
                if let Some(token) = pending.timer {
                    app.push_effect(Effect::CancelTimer { token });
                }
                self.sync_pending_shortcut_overlay_state(app, None);
                self.replay_captured_keystrokes_in_phase(
                    app,
                    services,
                    phase,
                    params.input_ctx,
                    pending.keystrokes,
                );
                return true;
            }

            #[cfg(feature = "diagnostics")]
            self.record_shortcut_routing_decision(
                app,
                phase,
                &params,
                fret_runtime::ShortcutRoutingOutcome::SequenceReplay,
                sequence.len().min(u32::MAX as usize) as u32,
                None,
                None,
            );
            let pending = std::mem::take(&mut self.pending_shortcut);
            if let Some(token) = pending.timer {
                app.push_effect(Effect::CancelTimer { token });
            }
            self.sync_pending_shortcut_overlay_state(app, None);
            self.replay_captured_keystrokes_in_phase(
                app,
                services,
                phase,
                params.input_ctx,
                pending.keystrokes,
            );
            return true;
        }

        let matched = match app.read_optional_resource(
            app.app_scope(),
            fret_runtime::ui_resources::KEYMAP,
            |service| {
                service.keymap.match_sequence_with_key_contexts(
                    params.input_ctx,
                    key_contexts,
                    std::slice::from_ref(&chord),
                )
            },
        ) {
            Ok(Some(matched)) => matched,
            Ok(None) => {
                #[cfg(feature = "diagnostics")]
                self.record_shortcut_routing_decision(
                    app,
                    phase,
                    &params,
                    fret_runtime::ShortcutRoutingOutcome::NoKeymap,
                    0,
                    None,
                    None,
                );
                return false;
            }
            Err(error) => {
                report_keymap_resource_error("initial-keydown", &error);
                #[cfg(feature = "diagnostics")]
                self.record_shortcut_routing_decision(
                    app,
                    phase,
                    &params,
                    fret_runtime::ShortcutRoutingOutcome::KeymapResourceError,
                    0,
                    None,
                    None,
                );
                return true;
            }
        };
        if matched.has_continuation {
            let exact_command = matched.exact.and_then(|c| c);
            #[cfg(feature = "diagnostics")]
            self.record_shortcut_routing_decision(
                app,
                phase,
                &params,
                fret_runtime::ShortcutRoutingOutcome::SequenceContinuation,
                1,
                exact_command.clone(),
                None,
            );
            self.pending_shortcut.keystrokes = vec![CapturedKeystroke { chord, text: None }];
            self.pending_shortcut.focus = self.focus;
            self.pending_shortcut.barrier_root = params.barrier_root;
            self.pending_shortcut.fallback = exact_command;
            self.pending_shortcut.key_contexts = key_contexts.to_vec();
            self.pending_shortcut.capture_next_text_input_key =
                (params.focus_is_text_input && !params.modifiers.ctrl && !params.modifiers.meta)
                    .then_some(params.key);
            self.suppress_text_input_until_key_up = Some(params.key);
            self.schedule_pending_shortcut_timeout(app);
            self.sync_pending_shortcut_overlay_state(app, Some(params.input_ctx));
            return true;
        }

        let command = matched.exact.flatten();
        if let Some(command) = command {
            if self.command_is_enabled_for_shortcut_dispatch(app, phase, params.input_ctx, &command)
            {
                #[cfg(feature = "diagnostics")]
                self.record_shortcut_routing_decision(
                    app,
                    phase,
                    &params,
                    fret_runtime::ShortcutRoutingOutcome::CommandDispatched,
                    self.pending_shortcut
                        .keystrokes
                        .len()
                        .min(u32::MAX as usize) as u32,
                    Some(command.clone()),
                    Some(true),
                );
                self.suppress_text_input_until_key_up = Some(params.key);
                self.dispatch_shortcut_command(app, services, phase, command);
                return true;
            }

            // Treat disabled commands as "not matched" so the event can fall through to the
            // normal dispatch path (e.g. text inputs).
            #[cfg(feature = "diagnostics")]
            self.record_shortcut_routing_decision(
                app,
                phase,
                &params,
                fret_runtime::ShortcutRoutingOutcome::CommandDisabled,
                self.pending_shortcut
                    .keystrokes
                    .len()
                    .min(u32::MAX as usize) as u32,
                Some(command),
                Some(false),
            );
            return false;
        }

        #[cfg(feature = "diagnostics")]
        self.record_shortcut_routing_decision(
            app,
            phase,
            &params,
            fret_runtime::ShortcutRoutingOutcome::NoMatch,
            self.pending_shortcut
                .keystrokes
                .len()
                .min(u32::MAX as usize) as u32,
            None,
            None,
        );
        false
    }

    pub(super) fn clear_pending_shortcut(&mut self, app: &mut fret_runtime::Application) {
        if let Some(token) = self.pending_shortcut.timer.take() {
            app.push_effect(Effect::CancelTimer { token });
        }
        self.pending_shortcut = PendingShortcut::default();
        self.sync_pending_shortcut_overlay_state(app, None);
    }

    pub(super) fn schedule_pending_shortcut_timeout(
        &mut self,
        app: &mut fret_runtime::Application,
    ) {
        if self.pending_shortcut.keystrokes.is_empty() {
            return;
        }

        if let Some(token) = self.pending_shortcut.timer.take() {
            app.push_effect(Effect::CancelTimer { token });
        }
        let token = app.next_timer_token();
        self.pending_shortcut.timer = Some(token);
        app.push_effect(Effect::SetTimer {
            window: self.window,
            token,
            after: PENDING_SHORTCUT_TIMEOUT,
            repeat: None,
        });
    }

    pub(super) fn replay_captured_keystrokes_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        ctx: &InputContext,
        keystrokes: Vec<CapturedKeystroke>,
    ) {
        let prev = self.replaying_pending_shortcut;
        self.replaying_pending_shortcut = true;

        for stroke in keystrokes {
            let command = match app.read_optional_resource(
                app.app_scope(),
                fret_runtime::ui_resources::KEYMAP,
                |service| service.keymap.resolve(ctx, stroke.chord),
            ) {
                Ok(Some(command)) => command,
                Ok(None) => None,
                Err(error) => {
                    report_keymap_resource_error("pending-sequence-replay", &error);
                    continue;
                }
            };
            if let Some(command) = command {
                if self.command_is_enabled_for_shortcut_dispatch(app, phase, ctx, &command) {
                    self.push_shortcut_command_effect(app, command);
                }
                continue;
            }

            let down = Event::KeyDown {
                key: stroke.chord.key,
                modifiers: stroke.chord.mods,
                repeat: false,
            };
            self.dispatch_event_in_phase(app, services, &down, phase);

            if let Some(text) = stroke.text {
                let event = Event::TextInput(text);
                self.dispatch_event_in_phase(app, services, &event, phase);
            }

            let up = Event::KeyUp {
                key: stroke.chord.key,
                modifiers: stroke.chord.mods,
            };
            self.dispatch_event_in_phase(app, services, &up, phase);
        }

        self.replaying_pending_shortcut = prev;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_host::TestHost;
    use fret_core::{AppWindowId, Event, KeyCode, Modifiers, Point, Px, Rect, Size};
    use fret_runtime::keymap::Binding;
    use fret_runtime::{CommandId, Keymap, KeymapService, PlatformFilter, WhenExpr};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[derive(Default)]
    struct RootStack;

    fn provide_keymap(app: &mut fret_runtime::Application, keymap: Keymap) {
        app.provide_resource(
            app.app_scope(),
            fret_runtime::ui_resources::KEYMAP,
            KeymapService { keymap },
        )
        .unwrap();
    }

    #[test]
    fn keymap_resource_error_is_consumed_instead_of_treated_as_no_keymap() {
        const CONFLICTING_KEYMAP: fret_runtime::resource::Resource<u64> =
            fret_runtime::resource::Resource::transient(
                fret_runtime::resource::ResourceId::from_u128(
                    0xca7d_a9a6_4dd2_465e_ab3c_cc71_ebec_30a8,
                ),
                "test.conflicting-keymap",
                fret_runtime::resource::ResourceScopes::APP,
            );

        let input_ctx = InputContext::default();
        let mut services = FakeUiServices;

        let mut missing_app = TestHost::new();
        let mut missing_ui: UiTree = UiTree::new();
        missing_ui.set_window(AppWindowId::default());
        let missing_was_consumed = missing_ui.handle_keydown_shortcuts(
            &mut missing_app,
            &mut services,
            KeydownShortcutParams {
                input_ctx: &input_ctx,
                barrier_root: None,
                focus_is_text_input: false,
                #[cfg(feature = "diagnostics")]
                phase: fret_runtime::ShortcutRoutingPhase::PreDispatch,
                #[cfg(feature = "diagnostics")]
                deferred: false,
                key: KeyCode::KeyA,
                modifiers: Modifiers::default(),
                repeat: false,
            },
        );
        assert!(
            !missing_was_consumed,
            "absence remains a normal NoKeymap outcome"
        );

        let mut conflicting_app = TestHost::new();
        let scope = conflicting_app.app_scope();
        conflicting_app
            .provide_resource(scope, CONFLICTING_KEYMAP, 1)
            .unwrap();
        let mut conflicting_ui: UiTree = UiTree::new();
        conflicting_ui.set_window(AppWindowId::default());
        let error_was_consumed = conflicting_ui.handle_keydown_shortcuts(
            &mut conflicting_app,
            &mut services,
            KeydownShortcutParams {
                input_ctx: &input_ctx,
                barrier_root: None,
                focus_is_text_input: false,
                #[cfg(feature = "diagnostics")]
                phase: fret_runtime::ShortcutRoutingPhase::PreDispatch,
                #[cfg(feature = "diagnostics")]
                deferred: false,
                key: KeyCode::KeyA,
                modifiers: Modifiers::default(),
                repeat: false,
            },
        );
        assert!(
            error_was_consumed,
            "a structural Keymap Resource error must fail closed instead of falling through"
        );
    }

    impl TestNodeBehavior for RootStack {
        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            for &child in cx.children {
                let _ = cx.layout_in(child, cx.bounds);
            }
            cx.available
        }
    }

    struct TextInputConsumesArrows {
        saw_arrow_right: Arc<AtomicBool>,
    }

    impl TestNodeBehavior for TextInputConsumesArrows {
        fn is_focusable(&self) -> bool {
            true
        }

        fn is_text_input(&self) -> bool {
            true
        }

        fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
            match event {
                Event::Pointer(fret_core::PointerEvent::Down { .. }) => {
                    cx.request_focus(cx.node);
                    cx.stop_propagation();
                }
                Event::KeyDown {
                    key: KeyCode::ArrowRight,
                    modifiers,
                    repeat: false,
                } if *modifiers == Modifiers::default() => {
                    self.saw_arrow_right.store(true, Ordering::SeqCst);
                    cx.stop_propagation();
                }
                _ => {}
            }
        }

        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            cx.available
        }
    }

    #[derive(Default)]
    struct FakeUiServices;

    impl fret_core::TextService for FakeUiServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: fret_core::TextConstraints,
        ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
            (
                fret_core::TextBlobId::default(),
                fret_core::TextMetrics {
                    size: Size::new(Px(10.0), Px(10.0)),
                    baseline: Px(8.0),
                },
            )
        }

        fn release(&mut self, _blob: fret_core::TextBlobId) {}
    }

    impl fret_core::PathService for FakeUiServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            (
                fret_core::PathId::default(),
                fret_core::PathMetrics::default(),
            )
        }

        fn release(&mut self, _path: fret_core::PathId) {}
    }

    impl fret_core::SvgService for FakeUiServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            fret_core::SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            false
        }
    }

    impl fret_core::MaterialService for FakeUiServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            Err(fret_core::MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            false
        }
    }

    #[test]
    fn pending_sequence_matches_reserved_second_chord_before_text_input_consumes() {
        let mut app = TestHost::new();
        app.set_global(PlatformCapabilities::default());

        let command = CommandId::from("test.multi_stroke");
        let mut keymap = Keymap::empty();
        keymap.push_binding(Binding {
            platform: PlatformFilter::All,
            sequence: vec![
                KeyChord::new(
                    KeyCode::KeyK,
                    Modifiers {
                        ctrl: true,
                        ..Default::default()
                    },
                ),
                KeyChord::new(KeyCode::ArrowRight, Modifiers::default()),
            ],
            when: None,
            command: Some(command.clone()),
        });
        provide_keymap(&mut app, keymap);

        let mut ui: UiTree = UiTree::new();
        ui.set_window(AppWindowId::default());

        let saw_arrow_right = Arc::new(AtomicBool::new(false));
        let root = ui.create_node(RootStack);
        let text_input = ui.create_node(TextInputConsumesArrows {
            saw_arrow_right: saw_arrow_right.clone(),
        });
        ui.add_child(root, text_input);
        ui.set_root(root);

        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(100.0), Px(100.0)),
        );
        let mut services = FakeUiServices;
        ui.layout_in(&mut app, &mut services, root, bounds, 1.0);

        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::Pointer(fret_core::PointerEvent::Down {
                position: Point::new(Px(10.0), Px(10.0)),
                button: fret_core::MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
                pointer_id: fret_core::PointerId(0),
                pointer_type: fret_core::PointerType::Mouse,
            }),
        );
        assert_eq!(ui.focus(), Some(text_input));
        let _ = app.take_effects();

        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::KeyK,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
                repeat: false,
            },
        );
        let effects = app.take_effects();
        assert!(
            effects
                .iter()
                .all(|e| !matches!(e, Effect::Command { command: c, .. } if c == &command)),
            "first chord should only enter pending state"
        );

        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::ArrowRight,
                modifiers: Modifiers::default(),
                repeat: false,
            },
        );

        assert!(
            !saw_arrow_right.load(Ordering::SeqCst),
            "reserved key should not reach the text input while a pending shortcut is active"
        );

        let effects = app.take_effects();
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Command { command: c, .. } if c == &command)),
            "second chord should dispatch the multi-stroke command"
        );
    }

    #[test]
    fn pending_sequence_is_cleared_when_root_replacement_changes_key_contexts() {
        let mut app = TestHost::new();
        app.set_global(PlatformCapabilities::default());

        let command = CommandId::from("test.multi_stroke_root_context");
        let ctrl_k = KeyChord::new(
            KeyCode::KeyK,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        let mut keymap = Keymap::empty();
        keymap.push_binding(Binding {
            platform: PlatformFilter::All,
            sequence: vec![
                ctrl_k,
                KeyChord::new(KeyCode::ArrowRight, Modifiers::default()),
            ],
            when: Some(WhenExpr::parse("keyctx.demo").unwrap()),
            command: Some(command.clone()),
        });
        provide_keymap(&mut app, keymap);

        let mut ui: UiTree = UiTree::new();
        ui.set_window(AppWindowId::default());

        let old_root = ui.create_node(RootStack);
        ui.set_root(old_root);
        ui.pending_shortcut = PendingShortcut {
            keystrokes: vec![CapturedKeystroke {
                chord: ctrl_k,
                text: None,
            }],
            focus: None,
            barrier_root: None,
            fallback: None,
            timer: None,
            capture_next_text_input_key: None,
            key_contexts: vec![Arc::<str>::from("demo")],
        };

        let new_root = ui.create_node(RootStack);
        ui.set_root(new_root);

        let mut services = FakeUiServices;
        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::ArrowRight,
                modifiers: Modifiers::default(),
                repeat: false,
            },
        );

        assert!(
            ui.pending_shortcut.keystrokes.is_empty(),
            "root replacement should invalidate pending shortcut state when the authoritative key-context stack changed"
        );
        let effects = app.take_effects();
        assert!(
            effects
                .iter()
                .all(|e| !matches!(e, Effect::Command { command: c, .. } if c == &command)),
            "stale pending shortcut contexts must not dispatch commands after root replacement"
        );
    }

    #[derive(Default)]
    struct FocusableLeaf {
        is_text_input: Arc<AtomicBool>,
    }

    impl TestNodeBehavior for FocusableLeaf {
        fn is_focusable(&self) -> bool {
            true
        }

        fn is_text_input(&self) -> bool {
            self.is_text_input.load(Ordering::SeqCst)
        }

        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            cx.available
        }
    }

    #[test]
    fn publish_window_runtime_snapshots_refreshes_pending_shortcut_overlay_input_context() {
        let mut app = TestHost::new();
        app.set_global(PlatformCapabilities::default());

        let ctrl_k = KeyChord::new(
            KeyCode::KeyK,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        let mut keymap = Keymap::empty();
        keymap.push_binding(Binding {
            platform: PlatformFilter::All,
            sequence: vec![
                ctrl_k,
                KeyChord::new(KeyCode::ArrowLeft, Modifiers::default()),
            ],
            when: Some(WhenExpr::parse("focus.is_text_input == false").unwrap()),
            command: Some(CommandId::from("test.pending_overlay_non_text")),
        });
        keymap.push_binding(Binding {
            platform: PlatformFilter::All,
            sequence: vec![
                ctrl_k,
                KeyChord::new(KeyCode::ArrowRight, Modifiers::default()),
            ],
            when: Some(WhenExpr::parse("focus.is_text_input").unwrap()),
            command: Some(CommandId::from("test.pending_overlay_text")),
        });
        provide_keymap(&mut app, keymap);

        let window = AppWindowId::default();
        let mut ui: UiTree = UiTree::new();
        ui.set_window(window);

        let root = ui.create_node(RootStack);
        let focus_is_text_input = Arc::new(AtomicBool::new(false));
        let focusable = ui.create_node(FocusableLeaf {
            is_text_input: Arc::clone(&focus_is_text_input),
        });
        ui.add_child(root, focusable);
        ui.set_root(root);
        ui.set_focus(Some(focusable));

        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(100.0), Px(100.0)),
        );
        let mut services = FakeUiServices;
        ui.layout_in(&mut app, &mut services, root, bounds, 1.0);

        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::KeyK,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
                repeat: false,
            },
        );

        let (initial_ctx, initial_sequence, initial_continuations) = app
            .global::<crate::PendingShortcutOverlayState>()
            .and_then(|state| state.snapshot_for_window(window))
            .map(|(ctx, seq, conts)| (ctx.clone(), seq.to_vec(), conts.to_vec()))
            .expect("initial pending shortcut overlay snapshot");
        assert!(!initial_ctx.focus_is_text_input);
        assert_eq!(initial_sequence, vec![ctrl_k]);
        assert_eq!(
            initial_continuations
                .iter()
                .map(|c| c.next)
                .collect::<Vec<_>>(),
            vec![KeyChord::new(KeyCode::ArrowLeft, Modifiers::default())],
            "initial continuation set should reflect the non-text-input context"
        );

        focus_is_text_input.store(true, Ordering::SeqCst);

        ui.publish_window_runtime_snapshots(&mut app);

        assert_eq!(ui.pending_shortcut.keystrokes.len(), 1);
        assert_eq!(ui.pending_shortcut.keystrokes[0].chord, ctrl_k);
        assert_eq!(ui.pending_shortcut.keystrokes[0].text, None);

        let (refreshed_ctx, refreshed_sequence, refreshed_continuations) = app
            .global::<crate::PendingShortcutOverlayState>()
            .and_then(|state| state.snapshot_for_window(window))
            .map(|(ctx, seq, conts)| (ctx.clone(), seq.to_vec(), conts.to_vec()))
            .expect("refreshed pending shortcut overlay snapshot");
        assert!(refreshed_ctx.focus_is_text_input);
        assert_eq!(refreshed_sequence, vec![ctrl_k]);
        assert_eq!(
            refreshed_continuations
                .iter()
                .map(|c| c.next)
                .collect::<Vec<_>>(),
            vec![KeyChord::new(KeyCode::ArrowRight, Modifiers::default())],
            "authoritative snapshot publish should refresh pending shortcut continuations for the new input context"
        );
    }

    struct FocusTargetCommand {
        target: NodeId,
    }

    impl TestNodeBehavior for FocusTargetCommand {
        fn is_focusable(&self) -> bool {
            true
        }

        fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
            if command.as_str() != "test.focus_second" {
                return false;
            }
            cx.request_focus(self.target);
            true
        }

        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            cx.available
        }
    }

    #[test]
    fn dispatch_command_clears_pending_shortcut_when_focus_changes_routing_context() {
        let mut app = TestHost::new();
        app.set_global(PlatformCapabilities::default());

        let window = AppWindowId::default();
        let mut ui: UiTree = UiTree::new();
        ui.set_window(window);

        let root = ui.create_node(RootStack);
        let second = ui.create_node(FocusableLeaf::default());
        let first = ui.create_node(FocusTargetCommand { target: second });
        ui.add_child(root, first);
        ui.add_child(root, second);
        ui.set_root(root);
        ui.set_focus(Some(first));

        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(100.0), Px(100.0)),
        );
        let mut services = FakeUiServices;
        ui.layout_in(&mut app, &mut services, root, bounds, 1.0);

        let ctrl_k = KeyChord::new(
            KeyCode::KeyK,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        ui.pending_shortcut = PendingShortcut {
            keystrokes: vec![CapturedKeystroke {
                chord: ctrl_k,
                text: None,
            }],
            focus: Some(first),
            barrier_root: None,
            fallback: None,
            timer: None,
            capture_next_text_input_key: None,
            key_contexts: Vec::new(),
        };
        ui.sync_pending_shortcut_overlay_state(&mut app, Some(&InputContext::default()));
        assert!(
            app.global::<crate::PendingShortcutOverlayState>()
                .and_then(|state| state.snapshot_for_window(window))
                .is_some(),
            "expected a pending shortcut overlay snapshot before command dispatch"
        );

        let handled = ui.dispatch_command(
            &mut app,
            &mut services,
            &CommandId::from("test.focus_second"),
        );
        assert!(handled);
        assert_eq!(ui.focus(), Some(second));
        assert!(
            ui.pending_shortcut.keystrokes.is_empty(),
            "command-driven focus changes should invalidate pending shortcut state immediately"
        );
        assert!(
            app.global::<crate::PendingShortcutOverlayState>()
                .and_then(|state| state.snapshot_for_window(window))
                .is_none(),
            "post-command snapshot publish should clear the stale pending shortcut overlay"
        );
    }
}
