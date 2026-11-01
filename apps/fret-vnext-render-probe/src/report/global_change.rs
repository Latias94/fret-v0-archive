use serde::Serialize;

/// Actual theme state and control updates frozen at the synchronous redraw boundary.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct GlobalSnapshot {
    pub theme_revision: u64,
    pub theme_name: String,
    pub font_size: f32,
    pub line_height: f32,
    pub foreground_srgb: u32,
    pub surface_srgb: u32,
    pub control_updates: u64,
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use fret_render::{RenderTargetColorSpace, SurfaceMetrics, SurfaceMetricsRevision};

    use super::GlobalSnapshot;
    use crate::report::{
        FrameRole, FrameSample, GpuCompletion, InputKind, ProbeState, SamplePhase,
    };

    fn large_snapshot() -> GlobalSnapshot {
        GlobalSnapshot {
            theme_revision: 3,
            theme_name: "probe-large".to_owned(),
            font_size: 19.0,
            line_height: 26.0,
            foreground_srgb: 0xf4cd82,
            surface_srgb: 0x34304b,
            control_updates: 1,
        }
    }

    fn completion(frame_id: u64) -> GpuCompletion {
        GpuCompletion {
            frame_id,
            observed_after_us: 7,
            observed_at: Instant::now(),
        }
    }

    #[test]
    fn global_requests_require_matching_size_and_resize_metrics_before_exact_frame_completion() {
        for (step, metrics_before, size) in [
            ("theme_large", None, (960, 640)),
            ("resize_narrow", Some(2), (800, 560)),
        ] {
            let mut state = ProbeState {
                phase: SamplePhase::Measured,
                ..Default::default()
            };
            let expected = large_snapshot();
            let id = state
                .inputs
                .begin(
                    SamplePhase::Measured,
                    InputKind::GlobalChange {
                        step,
                        expected: expected.clone(),
                        metrics_before,
                        expected_size: size,
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let revision = metrics_before.map_or(1, |before| before + 1);
            assert!(
                state
                    .inputs
                    .validate_global(id, 11, Some(&expected))
                    .is_err()
            );
            assert!(state.inputs.stamp(revision, (size.0 - 1, size.1)).is_none());
            if let Some(before) = metrics_before {
                for revision in [before - 1, before] {
                    assert!(state.inputs.stamp(revision, size).is_none());
                }
            }
            let metrics = SurfaceMetrics::new(
                SurfaceMetricsRevision::new(revision).unwrap(),
                size.0,
                size.1,
                1.0,
                RenderTargetColorSpace::Srgb,
                true,
            )
            .unwrap();
            let mut frame = FrameSample::new(11, metrics, 0, None);
            assert!(
                serde_json::to_value(&frame)
                    .unwrap()
                    .get("global_observed")
                    .is_none()
            );
            state.stamp_frame(&mut frame);
            assert_eq!(frame.input_id, Some(id));
            frame.input_to_present_return_us = Some(3);
            frame.global_observed = Some(expected.clone());
            state.record_presented(frame);
            assert!(
                state
                    .inputs
                    .validate_global(id, 12, Some(&expected))
                    .is_err()
            );
            assert!(!state.inputs.is_complete(id));
            state.accept_completion(completion(11)).unwrap();
            assert!(state.inputs.is_complete(id));
            assert!(state.all_frames_complete());
            assert!(state.failure.is_none());
            assert!(
                state
                    .inputs
                    .validate_global(id, 11, Some(&expected))
                    .is_err()
            );
            let frame = serde_json::to_value(&state.frames[0]).unwrap();
            let inputs = serde_json::to_value(&state.inputs.records).unwrap();
            assert_eq!(inputs[0]["trigger"]["kind"], "global_change");
            assert_eq!(inputs[0]["trigger"]["expected"], frame["global_observed"]);
            assert_eq!(inputs[0]["outcome"]["frame_id"], 11);
        }
    }

    #[test]
    fn later_correct_global_redraw_cannot_repair_a_rejected_snapshot_or_finish_close() {
        let correct = large_snapshot();
        for observed in [
            None,
            Some(GlobalSnapshot {
                theme_revision: 2,
                ..correct.clone()
            }),
            Some(GlobalSnapshot {
                font_size: f32::from_bits(correct.font_size.to_bits() + 1),
                ..correct.clone()
            }),
        ] {
            let mut state = ProbeState {
                phase: SamplePhase::Measured,
                releases_acknowledged: 1,
                ..Default::default()
            };
            let id = state
                .inputs
                .begin(
                    SamplePhase::Measured,
                    InputKind::GlobalChange {
                        step: "theme_large",
                        expected: correct.clone(),
                        metrics_before: None,
                        expected_size: (960, 640),
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut first);
            first.input_to_present_return_us = Some(3);
            first.global_observed = observed.clone();
            state.record_presented(first);
            assert!(state.accept_completion(completion(1)).is_err());
            let failure = state.failure.clone();
            assert!(
                failure
                    .as_deref()
                    .unwrap()
                    .starts_with("global frame validation failed:")
            );
            assert_eq!(state.frames[0].gpu_completion_observed_us, Some(7));
            assert_eq!(state.pending_completions, 0);
            let counts = state.inputs.counts(Some(SamplePhase::Measured));
            assert_eq!((counts.completed, counts.awaiting_completion), (0, 1));

            let mut later = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut later);
            later.global_observed = Some(correct.clone());
            assert_eq!(later.role, FrameRole::ExtraRedraw);
            assert!(later.input_id.is_none());
            state.record_presented(later);
            state.accept_completion(completion(2)).unwrap();
            assert!(state.inputs.validate_global(id, 2, Some(&correct)).is_err());
            assert!(state.accept_completion(completion(1)).is_err());
            assert_eq!(state.frames[0].global_observed, observed);
            assert_eq!(state.failure, failure);
            assert!(!state.inputs.is_complete(id));
            assert!(state.all_frames_complete());
            assert!(!state.complete_close(false, 0).unwrap());
            state.inputs.finalize_unfinished(false);
            let counts = state.inputs.counts(Some(SamplePhase::Measured));
            assert_eq!(
                (counts.admitted, counts.completed, counts.dropped),
                (1, 0, 1)
            );
        }
    }
}
