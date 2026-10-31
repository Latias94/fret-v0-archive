use fret_core::Rect;
use fret_render::SurfaceMetricsRevision;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImeRequest, ImeRequestData, ImeRequestError,
};

/// A validated, currently published target supplied by the window owner.
pub(crate) struct NativeImeTarget<'a, F> {
    pub(crate) focus: &'a F,
    pub(crate) cursor_area: Rect,
    pub(crate) metrics_revision: SurfaceMetricsRevision,
}

struct AppliedTarget<F> {
    focus: F,
    cursor_area: Rect,
    metrics_revision: SurfaceMetricsRevision,
}

/// Tracks acknowledged OS requests; focus identities are opaque to this layer.
pub(crate) struct NativeImeState<F: Clone + Eq> {
    active: Option<AppliedTarget<F>>,
    last_request_error: Option<ImeRequestError>,
}

impl<F: Clone + Eq> Default for NativeImeState<F> {
    fn default() -> Self {
        Self {
            active: None,
            last_request_error: None,
        }
    }
}

impl<F: Clone + Eq> NativeImeState<F> {
    /// `None` explicitly ends the session. Missing publication must skip this call.
    /// The caller validates window ownership, focus and finite positive DIP geometry,
    /// and releases application borrows before the sink sends an OS request.
    pub(crate) fn sync(
        &mut self,
        desired: Option<NativeImeTarget<'_, F>>,
        mut send: impl FnMut(ImeRequest) -> Result<(), ImeRequestError>,
    ) -> Result<(), ImeRequestError> {
        if self.active.as_ref().is_some_and(|active| {
            desired
                .as_ref()
                .is_none_or(|target| &active.focus != target.focus)
        }) {
            let result = send(ImeRequest::Disable);
            self.last_request_error = result.err();
            result?;
            self.active = None;
        }

        let Some(target) = desired else {
            return Ok(());
        };
        if self.active.as_ref().is_some_and(|active| {
            active.cursor_area == target.cursor_area
                && active.metrics_revision == target.metrics_revision
        }) {
            return Ok(());
        }

        let rect = target.cursor_area;
        let data = ImeRequestData::default().with_cursor_area(
            LogicalPosition::new(f64::from(rect.origin.x.0), f64::from(rect.origin.y.0)).into(),
            LogicalSize::new(f64::from(rect.size.width.0), f64::from(rect.size.height.0)).into(),
        );
        let updating = self.active.is_some();
        let request = if updating {
            ImeRequest::Update(data)
        } else {
            ImeRequest::Enable(
                ImeEnableRequest::new(ImeCapabilities::new().with_cursor_area(), data)
                    .expect("cursor-area capability has exactly matching initial data"),
            )
        };
        let result = send(request);
        self.last_request_error = result.err();
        if updating && result == Err(ImeRequestError::NotEnabled) {
            // The OS explicitly reports that the previously applied session is gone.
            self.active = None;
        }
        result?;
        self.active = Some(AppliedTarget {
            focus: target.focus.clone(),
            cursor_area: target.cursor_area,
            metrics_revision: target.metrics_revision,
        });
        Ok(())
    }

    pub(crate) fn last_request_error(&self) -> Option<ImeRequestError> {
        self.last_request_error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{Point, Px, Size};
    use std::collections::VecDeque;
    use winit::dpi::{Position, Size as DpiSize};

    #[derive(Default)]
    struct Sink {
        requests: Vec<ImeRequest>,
        results: VecDeque<Result<(), ImeRequestError>>,
    }

    impl Sink {
        fn sync(
            &mut self,
            state: &mut NativeImeState<u32>,
            desired: Option<NativeImeTarget<'_, u32>>,
        ) -> Result<(), ImeRequestError> {
            state.sync(desired, |request| {
                self.requests.push(request);
                self.results.pop_front().unwrap_or(Ok(()))
            })
        }
    }

    fn rect(x: f32) -> Rect {
        Rect::new(Point::new(Px(x), Px(20.5)), Size::new(Px(1.25), Px(18.75)))
    }

    fn target(focus: &u32, x: f32, revision: u64) -> Option<NativeImeTarget<'_, u32>> {
        Some(NativeImeTarget {
            focus,
            cursor_area: rect(x),
            metrics_revision: SurfaceMetricsRevision::new(revision).unwrap(),
        })
    }

    fn assert_data(data: &ImeRequestData, x: f64) {
        assert_eq!(
            data.cursor_area,
            Some((
                Position::Logical(LogicalPosition::new(x, 20.5)),
                DpiSize::Logical(LogicalSize::new(1.25, 18.75)),
            ))
        );
        assert_eq!(data.hint_and_purpose, None);
        assert_eq!(data.surrounding_text, None);
    }

    fn assert_enable(request: &ImeRequest, x: f64) {
        let ImeRequest::Enable(enable) = request else {
            panic!("expected Enable, got {request:?}");
        };
        assert_eq!(
            *enable.capabilities(),
            ImeCapabilities::new().with_cursor_area()
        );
        assert_data(enable.request_data(), x);
    }

    fn assert_update(request: &ImeRequest, x: f64) {
        let ImeRequest::Update(data) = request else {
            panic!("expected Update, got {request:?}");
        };
        assert_data(data, x);
    }

    #[test]
    fn first_enable_only_advertises_cursor_area_in_dip() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        assert_eq!(state.last_request_error(), None);
        assert_eq!(sink.sync(&mut state, target(&1, 10.25, 1)), Ok(()));
        assert_eq!(sink.requests.len(), 1);
        assert_enable(&sink.requests[0], 10.25);
        assert_eq!(state.last_request_error(), None);
    }

    #[test]
    fn equal_focus_values_and_geometry_keep_the_session_without_requests() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        let first_focus = 7;
        let republished_focus = 7;
        sink.sync(&mut state, target(&first_focus, 10.25, 1))
            .unwrap();
        sink.sync(&mut state, target(&republished_focus, 10.25, 1))
            .unwrap();
        assert_eq!(sink.requests.len(), 1);
        assert_enable(&sink.requests[0], 10.25);
    }

    #[test]
    fn geometry_and_metrics_changes_each_update_then_become_noops() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        for (x, revision) in [(10.25, 1), (12.5, 1), (12.5, 1), (12.5, 2), (12.5, 2)] {
            sink.sync(&mut state, target(&1, x, revision)).unwrap();
        }
        assert_eq!(sink.requests.len(), 3);
        assert_enable(&sink.requests[0], 10.25);
        assert_update(&sink.requests[1], 12.5);
        assert_update(&sink.requests[2], 12.5);
    }

    #[test]
    fn changed_focus_disables_before_enabling_even_with_equal_geometry() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
        sink.sync(&mut state, target(&2, 10.25, 1)).unwrap();
        sink.sync(&mut state, target(&2, 10.25, 1)).unwrap();
        assert_eq!(sink.requests.len(), 3);
        assert_enable(&sink.requests[0], 10.25);
        assert_eq!(sink.requests[1], ImeRequest::Disable);
        assert_enable(&sink.requests[2], 10.25);
    }

    #[test]
    fn explicit_disable_is_idempotent_and_next_target_enables() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        sink.sync(&mut state, None).unwrap();
        assert!(sink.requests.is_empty());
        sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
        sink.sync(&mut state, None).unwrap();
        sink.sync(&mut state, None).unwrap();
        sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
        assert_eq!(sink.requests.len(), 3);
        assert_enable(&sink.requests[0], 10.25);
        assert_eq!(sink.requests[1], ImeRequest::Disable);
        assert_enable(&sink.requests[2], 10.25);
    }

    #[test]
    fn failed_enable_remains_inactive_and_noop_preserves_error_until_retry() {
        for error in [
            ImeRequestError::NotSupported,
            ImeRequestError::AlreadyEnabled,
            ImeRequestError::NotEnabled,
        ] {
            let mut state = NativeImeState::default();
            let mut sink = Sink::default();
            sink.results.push_back(Err(error));
            assert_eq!(sink.sync(&mut state, target(&1, 10.25, 1)), Err(error));
            assert_eq!(state.last_request_error(), Some(error));
            sink.sync(&mut state, None).unwrap();
            assert_eq!(sink.requests.len(), 1);
            assert_eq!(state.last_request_error(), Some(error));
            sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
            sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
            assert_eq!(sink.requests.len(), 2);
            assert_enable(&sink.requests[0], 10.25);
            assert_enable(&sink.requests[1], 10.25);
            assert_eq!(state.last_request_error(), None);
        }
    }

    #[test]
    fn failed_update_preserves_applied_geometry_and_metrics_for_retry() {
        for error in [
            ImeRequestError::NotSupported,
            ImeRequestError::AlreadyEnabled,
        ] {
            for (x, revision) in [(12.5, 1), (10.25, 2)] {
                let mut state = NativeImeState::default();
                let mut sink = Sink::default();
                sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
                sink.results.push_back(Err(error));
                assert_eq!(sink.sync(&mut state, target(&1, x, revision)), Err(error));
                sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
                assert_eq!(sink.requests.len(), 2);
                assert_eq!(state.last_request_error(), Some(error));
                sink.sync(&mut state, target(&1, x, revision)).unwrap();
                sink.sync(&mut state, target(&1, x, revision)).unwrap();
                assert_eq!(sink.requests.len(), 3);
                assert_enable(&sink.requests[0], 10.25);
                assert_update(&sink.requests[1], f64::from(x));
                assert_update(&sink.requests[2], f64::from(x));
                assert_eq!(state.last_request_error(), None);
            }
        }
    }

    #[test]
    fn failed_disable_preserves_session_for_explicit_and_focus_change_retries() {
        for changing_focus in [false, true] {
            let mut state = NativeImeState::default();
            let mut sink = Sink::default();
            sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
            sink.results.push_back(Err(ImeRequestError::NotSupported));
            let desired = || {
                if changing_focus {
                    target(&2, 12.5, 2)
                } else {
                    None
                }
            };
            assert_eq!(
                sink.sync(&mut state, desired()),
                Err(ImeRequestError::NotSupported)
            );
            assert_eq!(sink.requests.len(), 2);
            sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
            assert_eq!(sink.requests.len(), 2);
            assert_eq!(
                state.last_request_error(),
                Some(ImeRequestError::NotSupported)
            );
            sink.sync(&mut state, desired()).unwrap();
            assert_eq!(sink.requests[1], ImeRequest::Disable);
            assert_eq!(sink.requests[2], ImeRequest::Disable);
            if changing_focus {
                assert_eq!(sink.requests.len(), 4);
                assert_enable(&sink.requests[3], 12.5);
            } else {
                assert_eq!(sink.requests.len(), 3);
            }
            sink.sync(&mut state, desired()).unwrap();
            assert_eq!(sink.requests.len(), if changing_focus { 4 } else { 3 });
            assert_eq!(state.last_request_error(), None);
        }
    }

    #[test]
    fn successful_disable_followed_by_failed_enable_retries_enable_only() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
        sink.results
            .extend([Ok(()), Err(ImeRequestError::NotSupported)]);
        assert_eq!(
            sink.sync(&mut state, target(&2, 12.5, 2)),
            Err(ImeRequestError::NotSupported)
        );
        assert_eq!(
            state.last_request_error(),
            Some(ImeRequestError::NotSupported)
        );
        sink.sync(&mut state, target(&2, 12.5, 2)).unwrap();
        sink.sync(&mut state, target(&2, 12.5, 2)).unwrap();
        assert_eq!(sink.requests.len(), 4);
        assert_enable(&sink.requests[0], 10.25);
        assert_eq!(sink.requests[1], ImeRequest::Disable);
        assert_enable(&sink.requests[2], 12.5);
        assert_enable(&sink.requests[3], 12.5);
        assert_eq!(state.last_request_error(), None);
    }

    #[test]
    fn update_not_enabled_is_observable_and_next_sync_enables() {
        let mut state = NativeImeState::default();
        let mut sink = Sink::default();
        sink.sync(&mut state, target(&1, 10.25, 1)).unwrap();
        sink.results.push_back(Err(ImeRequestError::NotEnabled));
        assert_eq!(
            sink.sync(&mut state, target(&1, 12.5, 2)),
            Err(ImeRequestError::NotEnabled)
        );
        assert_eq!(sink.requests.len(), 2);
        assert_eq!(
            state.last_request_error(),
            Some(ImeRequestError::NotEnabled)
        );
        sink.sync(&mut state, target(&1, 12.5, 2)).unwrap();
        sink.sync(&mut state, target(&1, 12.5, 2)).unwrap();
        assert_eq!(sink.requests.len(), 3);
        assert_enable(&sink.requests[0], 10.25);
        assert_update(&sink.requests[1], 12.5);
        assert_enable(&sink.requests[2], 12.5);
        assert_eq!(state.last_request_error(), None);
    }
}
