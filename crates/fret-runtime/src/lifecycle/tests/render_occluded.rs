use super::*;

impl ApplicationLifecycleFramePort for FakePort {
    type WindowPresentation = ();

    fn render_window_frame(
        &mut self,
        app: &mut Application,
        _authority: &WindowUiAuthority,
        _target: &mut Self::WindowTarget,
        _window: LifecycleWindowId,
        _publication: LifecycleWindowPublication,
        _frame_sequence: u64,
    ) -> Result<Self::WindowPresentation, LifecyclePortError> {
        if self.restart_during_render {
            app.runtime()
                .request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
        }
        Err(self
            .render_error
            .expect("the render boundary test selects its exact outcome"))
    }

    fn present_window_frame(
        &mut self,
        _app: &mut Application,
        _authority: &WindowUiAuthority,
        _target: &mut Self::WindowTarget,
        _window: LifecycleWindowId,
        _publication: LifecycleWindowPublication,
        _presentation: &mut Option<Self::WindowPresentation>,
    ) -> Result<(), LifecyclePortError> {
        panic!("a rejected or occluded frame has no presentation")
    }

    fn abandon_window_frame(
        &mut self,
        _target: &mut Self::WindowTarget,
        _window: LifecycleWindowId,
        _publication: LifecycleWindowPublication,
        _presentation: &Self::WindowPresentation,
    ) -> Result<(), LifecyclePortError> {
        panic!("a rejected or occluded frame has no prepared custody")
    }
}

#[test]
fn render_occluded_tag_defers_but_identical_standard_code_and_sticky_recovery_do_not() {
    const CODE: u32 = 0x13_0b;
    for (error, sticky) in [
        (LifecyclePortError::render_occluded(CODE), false),
        (LifecyclePortError::new(CODE), false),
        (LifecyclePortError::render_occluded(CODE), true),
    ] {
        let mut lifecycle = ApplicationLifecycle::new(
            Application::new(),
            FakePort {
                render_error: Some(error),
                restart_during_render: sticky,
                ..Default::default()
            },
        )
        .unwrap();
        let window = open_committed_window(&mut lifecycle, 261_102);
        let publication = lifecycle.current_window_publication(window);
        let outcome = lifecycle.render_window_frame(window, 1);
        assert!(
            !lifecycle
                .window(window.platform_window())
                .unwrap()
                .presentation_pending
        );
        assert!(
            matches!(lifecycle.window(window.platform_window()).unwrap().publication,
            LifecycleWindowPublication::Known(head) if Some(head) == publication)
        );
        if error.is_render_occluded() && !sticky {
            assert_eq!(lifecycle.current_window_publication(window), publication);
            assert!(matches!(outcome, LifecycleWindowRenderOutcome::Occluded));
            assert!(lifecycle.app().restart_reason().is_none());
            assert!(matches!(
                lifecycle.close_window(window),
                LifecycleWindowCloseOutcome::Closed { .. }
            ));
        } else {
            assert_eq!(lifecycle.current_window_publication(window), None);
            assert!(matches!(
                outcome,
                LifecycleWindowRenderOutcome::RecoveryRequired
            ));
            if sticky {
                assert_eq!(
                    lifecycle.app().restart_reason(),
                    Some(RuntimeRestartReason::UiPlacementWorkFailed)
                );
            } else {
                assert!(matches!(
                    lifecycle.app().restart_reason(),
                    Some(RuntimeRestartReason::UiWindowExecutionFailed {
                        phase: UiWindowExecutionPhase::Render,
                        port_code: CODE,
                        ..
                    })
                ));
            }
        }
    }
}
