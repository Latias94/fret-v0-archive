use anyhow::{Result, ensure};
use serde::Serialize;

use super::ScrollSnapshot;

/// Actual scroll state and row callback observations frozen at the synchronous redraw boundary.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct VirtualSnapshot {
    pub logical_rows: usize,
    pub scroll: ScrollSnapshot,
    pub authored_indices: Vec<usize>,
    pub row_builds_total: u64,
    pub panel_updates: u64,
}

impl VirtualSnapshot {
    pub fn validate(
        &self,
        logical_rows: usize,
        expected_offset_y: f32,
        expected_panel_updates: u64,
    ) -> Result<()> {
        ensure!(
            logical_rows >= 100 && self.logical_rows == logical_rows,
            "virtual logical row count mismatch: expected={logical_rows}, observed={}",
            self.logical_rows
        );
        let content_height = logical_rows as f32 * 22.0;
        let max_offset_y = content_height - 440.0;
        ensure!(
            expected_offset_y.is_finite()
                && (0.0..=max_offset_y).contains(&expected_offset_y)
                && expected_offset_y % 22.0 == 0.0,
            "virtual expected offset {expected_offset_y} must be a row boundary in 0..={max_offset_y}"
        );
        let scroll = &self.scroll;
        let near = |a: f32, b: f32| (a - b).abs() <= 0.01;
        ensure!(
            [
                scroll.offset,
                scroll.viewport_size,
                scroll.content_size,
                scroll.max_offset,
            ]
            .iter()
            .all(|&(x, y)| x.is_finite() && y.is_finite())
                && near(scroll.offset.0, 0.0)
                && near(scroll.offset.1, expected_offset_y)
                && scroll.viewport_size.0 > 0.0
                && scroll.content_size.0 > 0.0
                && near(scroll.content_size.0, scroll.viewport_size.0)
                && near(scroll.viewport_size.1, 440.0)
                && near(scroll.content_size.1, content_height)
                && near(scroll.max_offset.0, 0.0)
                && near(scroll.max_offset.1, max_offset_y),
            "virtual scroll geometry mismatch: expected_offset_y={expected_offset_y}, expected_content_height={content_height}, observed={scroll:?}"
        );
        let visible_start = (expected_offset_y / 22.0) as usize;
        let visible_end = visible_start
            .checked_add(20)
            .ok_or_else(|| anyhow::anyhow!("virtual visible range overflow"))?;
        ensure!(
            self.authored_indices.len() <= 32
                && self
                    .authored_indices
                    .iter()
                    .all(|&index| index < logical_rows)
                && self
                    .authored_indices
                    .windows(2)
                    .all(|pair| pair[0].checked_add(1) == Some(pair[1]))
                && self
                    .authored_indices
                    .first()
                    .is_some_and(|&index| index <= visible_start)
                && self
                    .authored_indices
                    .last()
                    .is_some_and(|&index| index >= visible_end - 1),
            "virtual authored rows must be contiguous, ordered, within 0..{logical_rows}, cover {visible_start}..{visible_end}, and contain at most 32 rows: observed={:?}",
            self.authored_indices
        );
        ensure!(
            self.row_builds_total >= self.authored_indices.len() as u64,
            "virtual row build total {} is smaller than the {} authored rows",
            self.row_builds_total,
            self.authored_indices.len()
        );
        ensure!(
            self.panel_updates == expected_panel_updates,
            "virtual panel update mismatch: expected={expected_panel_updates}, observed={}",
            self.panel_updates
        );
        Ok(())
    }

    pub fn ready_at_start(&self) -> bool {
        self.validate(self.logical_rows, 0.0, self.panel_updates)
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use fret_render::SurfaceMetrics;

    use super::VirtualSnapshot;
    use crate::report::{
        FrameRole, FrameSample, GpuCompletion, InputKind, InputLedger, ProbeState, SamplePhase,
        ScrollSnapshot,
    };

    fn scrolled_snapshot(logical_rows: usize) -> VirtualSnapshot {
        VirtualSnapshot {
            logical_rows,
            scroll: ScrollSnapshot {
                offset: (0.0, 220.0),
                revision: 7,
                viewport_size: (960.0, 440.0),
                content_size: (960.0, logical_rows as f32 * 22.0),
                max_offset: (0.0, logical_rows as f32 * 22.0 - 440.0),
            },
            authored_indices: (8..32).collect(),
            row_builds_total: 96,
            panel_updates: 2,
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
    fn virtual_requests_require_their_exact_presented_frame_and_bounded_observations() {
        let mut non_virtual = InputLedger::default();
        let id = non_virtual
            .begin(
                SamplePhase::Setup,
                InputKind::TextFocus,
                None,
                Instant::now(),
            )
            .unwrap();
        non_virtual.validate_virtual(id, 99, None).unwrap();

        for logical_rows in [100, 1_000, 10_000] {
            let observed = scrolled_snapshot(logical_rows);
            assert!(!observed.ready_at_start());
            let at_start = VirtualSnapshot {
                scroll: ScrollSnapshot {
                    offset: (0.0, 0.0),
                    ..observed.scroll
                },
                authored_indices: (0..22).collect(),
                ..observed.clone()
            };
            assert!(at_start.ready_at_start());

            let mut state = ProbeState {
                phase: SamplePhase::Measured,
                releases_acknowledged: 1,
                ..Default::default()
            };
            let id = state
                .inputs
                .begin(
                    SamplePhase::Measured,
                    InputKind::VirtualResults {
                        step: "local_edit_scrolled",
                        logical_rows,
                        expected_offset_y: 220.0,
                        expected_panel_updates: 2,
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            assert!(
                state
                    .inputs
                    .validate_virtual(id, 11, Some(&observed))
                    .is_err()
            );
            let mut frame = FrameSample::new(11, SurfaceMetrics::initial(960, 640), 0, None);
            assert!(frame.virtual_observed.is_none());
            assert!(
                serde_json::to_value(&frame)
                    .unwrap()
                    .get("virtual_observed")
                    .is_none()
            );
            state.stamp_frame(&mut frame);
            assert_eq!(frame.input_id, Some(id));
            frame.input_to_present_return_us = Some(3);
            frame.virtual_observed = Some(observed.clone());
            state.record_presented(frame);
            assert!(
                state
                    .inputs
                    .validate_virtual(id, 12, Some(&observed))
                    .is_err()
            );
            state
                .inputs
                .validate_virtual(id, 11, Some(&observed))
                .unwrap();
            assert!(!state.inputs.is_complete(id));
            assert!(!state.complete_close(false, 0).unwrap());
            state.accept_completion(completion(11)).unwrap();
            assert!(state.inputs.is_complete(id));
            assert!(state.all_frames_complete());
            assert!(state.failure.is_none());
            assert!(
                state
                    .inputs
                    .validate_virtual(id, 11, Some(&observed))
                    .is_err()
            );
            assert!(state.complete_close(false, 0).unwrap());

            let frame = serde_json::to_value(&state.frames[0]).unwrap();
            let inputs = serde_json::to_value(&state.inputs.records).unwrap();
            assert_eq!(frame["virtual_observed"]["logical_rows"], logical_rows);
            assert_eq!(inputs[0]["trigger"]["kind"], "virtual_results");
            assert_eq!(inputs[0]["trigger"]["expected_offset_y"], 220.0);
            assert_eq!(inputs[0]["outcome"]["frame_id"], 11);
        }
    }

    #[test]
    fn later_correct_virtual_redraw_cannot_repair_a_rejected_frame_or_complete_close() {
        let correct = scrolled_snapshot(100);
        for observed in [
            None,
            Some(VirtualSnapshot {
                scroll: ScrollSnapshot {
                    offset: (0.0, 0.0),
                    ..correct.scroll
                },
                ..correct.clone()
            }),
            Some(VirtualSnapshot {
                authored_indices: (0..24).collect(),
                ..correct.clone()
            }),
            Some(VirtualSnapshot {
                authored_indices: (0..33).collect(),
                ..correct.clone()
            }),
            Some(VirtualSnapshot {
                panel_updates: 3,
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
                    InputKind::VirtualResults {
                        step: "local_edit_scrolled",
                        logical_rows: 100,
                        expected_offset_y: 220.0,
                        expected_panel_updates: 2,
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let frozen = serde_json::to_value(&observed).unwrap();
            let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut first);
            first.input_to_present_return_us = Some(3);
            first.virtual_observed = observed;
            state.record_presented(first);
            assert!(state.accept_completion(completion(1)).is_err());
            let failure = state.failure.clone();
            assert!(
                failure
                    .as_deref()
                    .unwrap()
                    .starts_with("virtual frame validation failed:")
            );
            assert_eq!(state.frames[0].gpu_completion_observed_us, Some(7));
            assert_eq!(state.pending_completions, 0);
            let counts = state.inputs.counts(Some(SamplePhase::Measured));
            assert_eq!((counts.completed, counts.awaiting_completion), (0, 1));
            assert!(!state.complete_close(false, 0).unwrap());

            let mut later = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut later);
            later.virtual_observed = Some(correct.clone());
            assert_eq!(later.role, FrameRole::ExtraRedraw);
            assert!(later.input_id.is_none());
            state.record_presented(later);
            assert_eq!(state.pending_completions, 1);
            state.accept_completion(completion(2)).unwrap();
            assert!(
                state
                    .inputs
                    .validate_virtual(id, 2, Some(&correct))
                    .is_err()
            );
            assert!(state.accept_completion(completion(1)).is_err());
            assert_eq!(
                serde_json::to_value(&state.frames[0].virtual_observed).unwrap(),
                frozen
            );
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
            assert!(!state.complete_close(false, 0).unwrap());
        }
    }
}
