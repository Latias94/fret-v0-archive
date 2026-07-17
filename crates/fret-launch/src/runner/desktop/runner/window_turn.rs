use super::*;
use fret_runner_winit::accessibility::QueuedAccessibilityAction;

fn dispatch_queued_accessibility_action<D: WinitAppDriver>(
    driver: &mut D,
    app: &mut Application,
    state: &mut D::WindowState,
    queued: &QueuedAccessibilityAction,
) -> Result<
    (
        fret_core::SemanticsTreeId,
        fret_core::SemanticsRevision,
        fret_core::NodeId,
        fret_core::SemanticsActionOutcome,
    ),
    fret_a11y_accesskit::AccessKitActionDecodeError,
> {
    let request =
        fret_a11y_accesskit::decode_action_request(queued.request(), queued.publication())?;
    let tree = request.tree;
    let revision = request.revision;
    let target = request.target;
    let outcome = driver.accessibility_action(app, state, request);
    Ok((tree, revision, target, outcome))
}

impl<D: WinitAppDriver> WinitRunner<D> {
    pub(super) fn handle_about_to_wait_window_platform_and_accessibility(&mut self) {
        #[cfg(target_os = "ios")]
        if self.ios_keyboard.is_none() {
            self.ios_keyboard = Some(ios_keyboard::IosKeyboardTracker::new());
        }

        for (app_window, state) in self.windows.iter_mut() {
            #[cfg(target_os = "android")]
            {
                use winit::platform::android::WindowExtAndroid as _;

                let content_rect = state.window.content_rect();
                let surface_size = state.window.surface_size();
                let scale_factor = (state.window.scale_factor() as f32).max(0.0001);

                let surface_w = surface_size.width as i32;
                let surface_h = surface_size.height as i32;

                let left_px = content_rect.left.max(0).min(surface_w) as f32;
                let top_px = content_rect.top.max(0).min(surface_h) as f32;
                let right_px = (surface_w - content_rect.right).max(0).min(surface_w) as f32;
                let bottom_px = (surface_h - content_rect.bottom).max(0).min(surface_h) as f32;

                let focus_is_text_input = self
                    .app
                    .global::<fret_runtime::WindowTextInputSnapshotService>()
                    .and_then(|svc| svc.snapshot(app_window))
                    .map(|s| s.focus_is_text_input)
                    .unwrap_or(false);

                let bottom_inset = Px(bottom_px / scale_factor);
                let baseline_bottom_inset = match state.android_bottom_inset_baseline {
                    Some(prev) if focus_is_text_input => Px(prev.0.min(bottom_inset.0)),
                    _ => bottom_inset,
                };
                state.android_bottom_inset_baseline = Some(baseline_bottom_inset);

                let ime_bottom_inset = if focus_is_text_input {
                    Px((bottom_inset.0 - baseline_bottom_inset.0).max(0.0))
                } else {
                    Px(0.0)
                };

                let safe_area_insets = fret_core::Edges {
                    top: Px(top_px / scale_factor),
                    right: Px(right_px / scale_factor),
                    bottom: baseline_bottom_inset,
                    left: Px(left_px / scale_factor),
                };
                let occlusion_insets = fret_core::Edges {
                    top: Px(0.0),
                    right: Px(0.0),
                    bottom: ime_bottom_inset,
                    left: Px(0.0),
                };

                let overrides = self.diag_window_insets_overrides.get(&app_window);
                let safe_area_insets = overrides
                    .and_then(|ovr| ovr.safe_area_insets.clone())
                    .unwrap_or(Some(safe_area_insets));
                let occlusion_insets = overrides
                    .and_then(|ovr| ovr.occlusion_insets.clone())
                    .unwrap_or(Some(occlusion_insets));

                let mut insets_changed = false;
                self.app
                    .with_global_mut(fret_core::WindowMetricsService::default, |svc, _app| {
                        if svc.safe_area_insets(app_window) != safe_area_insets {
                            svc.set_safe_area_insets(app_window, safe_area_insets);
                            insets_changed = true;
                        }
                        if svc.occlusion_insets(app_window) != occlusion_insets {
                            svc.set_occlusion_insets(app_window, occlusion_insets);
                            insets_changed = true;
                        }
                    });
                if insets_changed {
                    state.window.request_redraw();
                }
            }

            #[cfg(target_os = "ios")]
            {
                let safe_area = state.window.safe_area();
                let scale_factor = (state.window.scale_factor() as f32).max(0.0001);

                let safe_area_insets = fret_core::Edges {
                    top: Px(safe_area.top as f32 / scale_factor),
                    right: Px(safe_area.right as f32 / scale_factor),
                    bottom: Px(safe_area.bottom as f32 / scale_factor),
                    left: Px(safe_area.left as f32 / scale_factor),
                };

                let focus_is_text_input = self
                    .app
                    .global::<fret_runtime::WindowTextInputSnapshotService>()
                    .and_then(|svc| svc.snapshot(app_window))
                    .map(|s| s.focus_is_text_input)
                    .unwrap_or(false);

                let keyboard_overlap_bottom = if focus_is_text_input {
                    let frame = self
                        .ios_keyboard
                        .as_ref()
                        .and_then(|tracker| tracker.keyboard_frame_screen());
                    frame
                        .and_then(|frame| {
                            ios_keyboard::keyboard_overlap_bottom_in_window_points(
                                &*state.window,
                                frame,
                            )
                        })
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                let ime_bottom_inset =
                    Px((keyboard_overlap_bottom - safe_area_insets.bottom.0).max(0.0));

                let occlusion_insets = fret_core::Edges {
                    top: Px(0.0),
                    right: Px(0.0),
                    bottom: ime_bottom_inset,
                    left: Px(0.0),
                };

                let overrides = self.diag_window_insets_overrides.get(&app_window);
                let safe_area_insets = overrides
                    .and_then(|ovr| ovr.safe_area_insets.clone())
                    .unwrap_or(Some(safe_area_insets));
                let occlusion_insets = overrides
                    .and_then(|ovr| ovr.occlusion_insets.clone())
                    .unwrap_or(Some(occlusion_insets));

                let mut insets_changed = false;
                self.app
                    .with_global_mut(fret_core::WindowMetricsService::default, |svc, _app| {
                        if svc.safe_area_insets(app_window) != safe_area_insets {
                            svc.set_safe_area_insets(app_window, safe_area_insets);
                            insets_changed = true;
                        }
                        if svc.occlusion_insets(app_window) != occlusion_insets {
                            svc.set_occlusion_insets(app_window, occlusion_insets);
                            insets_changed = true;
                        }
                    });
                if insets_changed {
                    state.window.request_redraw();
                }
            }

            let Some(a11y) = state.accessibility.as_mut() else {
                continue;
            };

            if a11y.take_activation_request() {
                self.app.with_global_mut(
                    fret_runtime::RunnerAccessibilityDiagnosticsStore::default,
                    |store, app| {
                        store.record_activation_request(app_window, app.frame_id());
                    },
                );
                self.driver.accessibility_activation_requested(
                    &mut self.app,
                    app_window,
                    &mut state.user,
                );
                state.window.request_redraw();
            }

            let mut requests = Vec::new();
            a11y.drain_actions(&mut requests);

            for queued_action in requests {
                let (tree, revision, target, outcome) = match dispatch_queued_accessibility_action(
                    &mut self.driver,
                    &mut self.app,
                    &mut state.user,
                    &queued_action,
                ) {
                    Ok(dispatched) => dispatched,
                    Err(error) => {
                        tracing::debug!(
                            window = ?app_window,
                            tree = queued_action.publication().tree().get(),
                            revision = queued_action.publication().revision().get(),
                            error = %error,
                            "rejected native accessibility action during portable decoding"
                        );
                        continue;
                    }
                };
                if outcome == fret_core::SemanticsActionOutcome::Handled {
                    self.app.request_redraw(app_window);
                    continue;
                }

                tracing::debug!(
                    window = ?app_window,
                    tree = tree.get(),
                    revision = revision.get(),
                    target = ?target,
                    outcome = ?outcome,
                    "UI rejected accessibility action"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use accesskit::{Action, ActionRequest, NodeId as AccessKitNodeId, TreeId};
    use fret_core::{
        AppWindowId, PublishedSemanticsSnapshot, SemanticsActionOutcome,
        SemanticsActionRejectReason, SemanticsRevision, SemanticsSnapshot, SemanticsTreeId,
    };
    use fret_runner_winit::accessibility::QueuedAccessibilityAction;
    use fret_runtime::Application;

    use super::dispatch_queued_accessibility_action;
    use crate::{WinitAppDriver, WinitEventContext, WinitRenderContext};

    struct ContractDriver;

    struct ContractState {
        window: AppWindowId,
        tree: SemanticsTreeId,
        revision: SemanticsRevision,
        handled_mutations: usize,
    }

    impl WinitAppDriver for ContractDriver {
        type WindowState = ContractState;

        fn create_window_state(
            &mut self,
            _app: &mut Application,
            window: AppWindowId,
        ) -> Self::WindowState {
            ContractState {
                window,
                tree: SemanticsTreeId::from_raw(1).expect("non-zero tree ID"),
                revision: SemanticsRevision::initial(),
                handled_mutations: 0,
            }
        }

        fn handle_event(
            &mut self,
            _context: WinitEventContext<'_, Self::WindowState>,
            _event: &fret_core::Event,
        ) {
        }

        fn render(&mut self, _context: WinitRenderContext<'_, Self::WindowState>) {}

        fn accessibility_action(
            &mut self,
            _app: &mut Application,
            state: &mut Self::WindowState,
            request: fret_core::SemanticsActionRequest,
        ) -> SemanticsActionOutcome {
            if request.window != state.window {
                return SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::WrongWindow);
            }
            if request.tree != state.tree {
                return SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::StaleTree);
            }
            if request.revision != state.revision {
                return SemanticsActionOutcome::Rejected(
                    SemanticsActionRejectReason::StaleSnapshot,
                );
            }
            state.handled_mutations = state.handled_mutations.saturating_add(1);
            SemanticsActionOutcome::Handled
        }
    }

    fn publication(window: AppWindowId, tree: u64, revision: u64) -> PublishedSemanticsSnapshot {
        PublishedSemanticsSnapshot::new(
            SemanticsTreeId::from_raw(tree).expect("non-zero tree ID"),
            SemanticsRevision::from_raw(revision).expect("non-zero revision"),
            Arc::new(SemanticsSnapshot {
                window,
                ..Default::default()
            }),
        )
    }

    fn queued_action(publication: PublishedSemanticsSnapshot) -> QueuedAccessibilityAction {
        QueuedAccessibilityAction::new(
            ActionRequest {
                action: Action::Focus,
                target_tree: TreeId::ROOT,
                target_node: AccessKitNodeId(2),
                data: None,
            },
            publication,
        )
    }

    fn state_for(publication: &PublishedSemanticsSnapshot) -> ContractState {
        ContractState {
            window: publication.window(),
            tree: publication.tree(),
            revision: publication.revision(),
            handled_mutations: 0,
        }
    }

    #[test]
    fn queued_action_with_the_current_publication_is_handled() {
        let current = publication(AppWindowId::default(), 7, 11);
        let queued = queued_action(current.clone());
        let mut state = state_for(&current);
        let mut driver = ContractDriver;
        let mut app = Application::new();

        let (tree, revision, _target, outcome) =
            dispatch_queued_accessibility_action(&mut driver, &mut app, &mut state, &queued)
                .expect("focus request should decode");

        assert_eq!(tree, current.tree());
        assert_eq!(revision, current.revision());
        assert_eq!(outcome, SemanticsActionOutcome::Handled);
        assert_eq!(state.handled_mutations, 1);
    }

    #[test]
    fn queued_action_rejects_after_the_current_revision_changes() {
        let queued_publication = publication(AppWindowId::default(), 7, 11);
        let queued = queued_action(queued_publication.clone());
        let current = publication(AppWindowId::default(), 7, 12);
        let mut state = state_for(&current);
        let mut driver = ContractDriver;
        let mut app = Application::new();

        let (tree, revision, _target, outcome) =
            dispatch_queued_accessibility_action(&mut driver, &mut app, &mut state, &queued)
                .expect("focus request should decode against its queued publication");

        assert_eq!(tree, queued_publication.tree());
        assert_eq!(revision, queued_publication.revision());
        assert_eq!(
            outcome,
            SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::StaleSnapshot)
        );
        assert_eq!(state.handled_mutations, 0);
    }

    #[test]
    fn queued_action_rejects_after_the_current_tree_changes() {
        let queued_publication = publication(AppWindowId::default(), 7, 11);
        let queued = queued_action(queued_publication.clone());
        let current = publication(AppWindowId::default(), 8, 1);
        let mut state = state_for(&current);
        let mut driver = ContractDriver;
        let mut app = Application::new();

        let (tree, revision, _target, outcome) =
            dispatch_queued_accessibility_action(&mut driver, &mut app, &mut state, &queued)
                .expect("focus request should decode against its queued publication");

        assert_eq!(tree, queued_publication.tree());
        assert_eq!(revision, queued_publication.revision());
        assert_eq!(
            outcome,
            SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::StaleTree)
        );
        assert_eq!(state.handled_mutations, 0);
    }
}
