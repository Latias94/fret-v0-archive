use serde::Serialize;

/// Actual image payload and owner registry deltas frozen at the synchronous redraw boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct ImageSnapshot {
    pub input_id: u64,
    pub sequence: u64,
    pub image_size: (u32, u32),
    pub source_bytes: u64,
    pub upload_bytes: u64,
    /// Measured from the initial RenderPerfSnapshot owner registry generations.
    pub image_generation_delta: Option<u64>,
    pub target_generation_delta: Option<u64>,
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use fret_render::SurfaceMetrics;

    use super::ImageSnapshot;
    use crate::report::{
        FrameRole, FrameSample, GpuCompletion, InputKind, InputLedger, ProbeState, SamplePhase,
    };

    fn completion(frame_id: u64) -> GpuCompletion {
        GpuCompletion {
            frame_id,
            observed_after_us: 7,
            observed_at: Instant::now(),
        }
    }

    #[test]
    fn image_requests_require_their_exact_input_and_presented_frame_with_payload_observations() {
        let mut non_image = InputLedger::default();
        let id = non_image
            .begin(
                SamplePhase::Setup,
                InputKind::TextFocus,
                None,
                Instant::now(),
            )
            .unwrap();
        non_image.validate_image(id, 99, None).unwrap();

        for diagnostics in [true, false] {
            let mut state = ProbeState {
                phase: SamplePhase::Measured,
                releases_acknowledged: 1,
                ..Default::default()
            };
            for (sequence, step, size, bytes) in [
                (1, "replace_green_128x32", (128, 32), 16_384),
                (2, "replace_red_64x32", (64, 32), 8_192),
            ] {
                let id = state
                    .inputs
                    .begin(
                        SamplePhase::Measured,
                        InputKind::UnrelatedImage {
                            step,
                            sequence,
                            expected_size: size,
                            expected_source_bytes: bytes,
                            expected_upload_bytes: bytes,
                            diagnostics,
                        },
                        None,
                        Instant::now(),
                    )
                    .unwrap();
                let expected = ImageSnapshot {
                    input_id: id,
                    sequence,
                    image_size: size,
                    source_bytes: bytes,
                    upload_bytes: bytes,
                    image_generation_delta: diagnostics.then_some(sequence),
                    target_generation_delta: diagnostics.then_some(0),
                };
                let frame_id = sequence + 10;
                assert!(
                    state
                        .inputs
                        .validate_image(id, frame_id, Some(&expected))
                        .is_err()
                );
                let mut frame =
                    FrameSample::new(frame_id, SurfaceMetrics::initial(960, 640), 0, None);
                assert!(frame.image_observed.is_none());
                assert!(
                    serde_json::to_value(&frame)
                        .unwrap()
                        .get("image_observed")
                        .is_none()
                );
                state.stamp_frame(&mut frame);
                assert_eq!(frame.input_id, Some(id));
                frame.input_to_present_return_us = Some(3);
                frame.image_observed = Some(expected);
                state.record_presented(frame);
                let wrong_id = ImageSnapshot {
                    input_id: id + 1,
                    ..expected
                };
                assert!(
                    state
                        .inputs
                        .validate_image(id, frame_id, Some(&wrong_id))
                        .is_err()
                );
                assert!(
                    state
                        .inputs
                        .validate_image(id, frame_id + 1, Some(&expected))
                        .is_err()
                );
                state
                    .inputs
                    .validate_image(id, frame_id, Some(&expected))
                    .unwrap();
                assert!(!state.inputs.is_complete(id));
                assert!(!state.complete_close(false, 0).unwrap());
                state.accept_completion(completion(frame_id)).unwrap();
                assert!(state.inputs.is_complete(id));
                assert!(
                    state
                        .inputs
                        .validate_image(id, frame_id, Some(&expected))
                        .is_err()
                );
                assert_eq!(state.frames.last().unwrap().image_observed, Some(expected));
            }
            assert!(state.failure.is_none());
            assert!(state.all_frames_complete());
            assert!(state.complete_close(false, 0).unwrap());
        }
    }

    #[test]
    fn later_correct_image_redraw_cannot_repair_a_rejected_frame_or_complete_close() {
        let correct = ImageSnapshot {
            input_id: 1,
            sequence: 1,
            image_size: (128, 32),
            source_bytes: 16_384,
            upload_bytes: 16_384,
            image_generation_delta: Some(1),
            target_generation_delta: Some(0),
        };
        let without_diagnostics = ImageSnapshot {
            image_generation_delta: None,
            target_generation_delta: None,
            ..correct
        };
        for (diagnostics, observed) in [
            (true, None),
            (
                true,
                Some(ImageSnapshot {
                    sequence: 2,
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    image_size: (64, 32),
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    source_bytes: 8_192,
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    upload_bytes: 8_192,
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    image_generation_delta: Some(2),
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    target_generation_delta: Some(1),
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    image_generation_delta: None,
                    ..correct
                }),
            ),
            (
                true,
                Some(ImageSnapshot {
                    target_generation_delta: None,
                    ..correct
                }),
            ),
            (
                false,
                Some(ImageSnapshot {
                    image_generation_delta: Some(1),
                    ..without_diagnostics
                }),
            ),
            (
                false,
                Some(ImageSnapshot {
                    target_generation_delta: Some(0),
                    ..without_diagnostics
                }),
            ),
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
                    InputKind::UnrelatedImage {
                        step: "replace_green_128x32",
                        sequence: 1,
                        expected_size: (128, 32),
                        expected_source_bytes: 16_384,
                        expected_upload_bytes: 16_384,
                        diagnostics,
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut first);
            first.input_to_present_return_us = Some(3);
            first.image_observed = observed;
            state.record_presented(first);
            assert!(state.accept_completion(completion(1)).is_err());
            let failure = state.failure.clone();
            assert!(
                failure
                    .as_deref()
                    .unwrap()
                    .starts_with("image frame validation failed:")
            );
            assert_eq!(state.frames[0].gpu_completion_observed_us, Some(7));
            assert_eq!(state.pending_completions, 0);
            let counts = state.inputs.counts(Some(SamplePhase::Measured));
            assert_eq!((counts.completed, counts.awaiting_completion), (0, 1));
            assert!(!state.complete_close(false, 0).unwrap());

            let correct = if diagnostics {
                correct
            } else {
                without_diagnostics
            };
            let mut later = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut later);
            later.image_observed = Some(correct);
            assert_eq!(later.role, FrameRole::ExtraRedraw);
            assert!(later.input_id.is_none());
            state.record_presented(later);
            assert_eq!(state.pending_completions, 1);
            state.accept_completion(completion(2)).unwrap();
            assert!(state.inputs.validate_image(id, 2, Some(&correct)).is_err());
            assert!(state.accept_completion(completion(1)).is_err());
            assert_eq!(state.frames[0].image_observed, observed);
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
