use std::time::Instant;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use super::{
    GlobalSnapshot, ImageSnapshot, OverlaySnapshot, ScrollSnapshot, TypingSnapshot,
    VirtualSnapshot, micros,
};

pub(crate) const INPUT_DEADLINE_US: u64 = 8_333;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SamplePhase {
    #[default]
    Startup,
    Setup,
    Warmup,
    Measured,
    Resize,
    Close,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FrameRole {
    #[default]
    Startup,
    Requested,
    ExtraRedraw,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum InputKind {
    CreatePanel,
    TextFocus,
    LocalEdit,
    PresentationRequest,
    PointerMotion,
    AllDirty {
        revision: u64,
    },
    ScrollResults {
        before: ScrollSnapshot,
        expected: ScrollSnapshot,
        delta_y: f32,
    },
    VirtualResults {
        step: &'static str,
        logical_rows: usize,
        expected_offset_y: f32,
        expected_panel_updates: u64,
    },
    TypingIme {
        step: &'static str,
        expected: TypingSnapshot,
    },
    NestedOverlay {
        step: &'static str,
        expected: OverlaySnapshot,
    },
    GlobalChange {
        step: &'static str,
        expected: GlobalSnapshot,
        metrics_before: Option<u64>,
        expected_size: (u32, u32),
    },
    UnrelatedImage {
        step: &'static str,
        sequence: u64,
        expected_size: (u32, u32),
        expected_source_bytes: u64,
        expected_upload_bytes: u64,
        diagnostics: bool,
    },
    Resize {
        metrics_before: u64,
        expected_size: (u32, u32),
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum InputOutcome {
    AwaitingPresentation,
    AwaitingCompletion { frame_id: u64 },
    Completed { frame_id: u64 },
    Dropped { frame_id: Option<u64> },
    TimedOut { frame_id: Option<u64> },
}

#[derive(Debug, Serialize)]
pub(crate) struct InputRecord {
    id: u64,
    phase: SamplePhase,
    trigger: InputKind,
    local_revision: Option<u64>,
    admitted_at_us: u64,
    outcome: InputOutcome,
    input_to_present_return_us: Option<u64>,
    input_to_gpu_completion_observed_us: Option<u64>,
    #[serde(skip)]
    started: Instant,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct InputCounts {
    pub admitted: usize,
    pub completed: usize,
    pub awaiting_presentation: usize,
    pub awaiting_completion: usize,
    pub dropped: usize,
    pub timed_out: usize,
    pub completed_over_deadline: usize,
}

pub(crate) struct InputStamp {
    pub id: u64,
    pub started: Instant,
    pub local_revision: Option<u64>,
}

pub(crate) struct InputLedger {
    pub records: Vec<InputRecord>,
    started: Instant,
    pending: Option<usize>,
}

impl Default for InputLedger {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            started: Instant::now(),
            pending: None,
        }
    }
}

impl InputLedger {
    pub fn begin(
        &mut self,
        phase: SamplePhase,
        trigger: InputKind,
        local_revision: Option<u64>,
        started: Instant,
    ) -> Result<u64> {
        ensure!(
            self.pending.is_none(),
            "a probe request is still awaiting presentation"
        );
        let index = self.records.len();
        let id = u64::try_from(index)? + 1;
        self.records.push(InputRecord {
            id,
            phase,
            trigger,
            local_revision,
            admitted_at_us: micros(started.duration_since(self.started)),
            outcome: InputOutcome::AwaitingPresentation,
            input_to_present_return_us: None,
            input_to_gpu_completion_observed_us: None,
            started,
        });
        self.pending = Some(index);
        Ok(id)
    }

    pub fn stamp(&self, metrics_revision: u64, physical_size: (u32, u32)) -> Option<InputStamp> {
        let input = self.records.get(self.pending?)?;
        if let InputKind::Resize {
            metrics_before,
            expected_size,
        } = &input.trigger
            && (metrics_revision <= *metrics_before || physical_size != *expected_size)
        {
            return None;
        }
        if let InputKind::GlobalChange {
            metrics_before,
            expected_size,
            ..
        } = &input.trigger
            && (physical_size != *expected_size
                || metrics_before.is_some_and(|before| metrics_revision <= before))
        {
            return None;
        }
        Some(InputStamp {
            id: input.id,
            started: input.started,
            local_revision: input.local_revision,
        })
    }

    pub fn presented(&mut self, id: u64, frame_id: u64, elapsed_us: Option<u64>) -> Result<()> {
        let index = usize::try_from(id)?
            .checked_sub(1)
            .ok_or_else(|| anyhow::anyhow!("zero input id"))?;
        let input = self
            .records
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingPresentation),
            "input {id} was already presented or finalized"
        );
        ensure!(
            elapsed_us.is_some(),
            "input {id} has no presentation observation"
        );
        input.outcome = InputOutcome::AwaitingCompletion { frame_id };
        input.input_to_present_return_us = elapsed_us;
        if self.pending == Some(index) {
            self.pending = None;
        }
        Ok(())
    }

    pub fn validate_scroll(
        &self,
        id: u64,
        frame_id: u64,
        observed: Option<ScrollSnapshot>,
    ) -> Result<()> {
        let input = self
            .records
            .get(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        let InputKind::ScrollResults {
            before,
            expected,
            delta_y,
        } = &input.trigger
        else {
            return Ok(());
        };
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "scroll input {id} observation does not match its presented frame {frame_id}"
        );
        let observed = observed.ok_or_else(|| {
            anyhow::anyhow!(
                "scroll input {id} frame {frame_id} has no synchronous redraw observation"
            )
        })?;
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() <= 0.01 && (a.1 - b.1).abs() <= 0.01;
        ensure!(
            before.is_scrollable()
                && observed.is_scrollable()
                && delta_y.abs() == 64.0
                && near(
                    expected.offset,
                    (
                        before.offset.0,
                        (before.offset.1 - *delta_y).clamp(0.0, before.max_offset.1)
                    )
                )
                && before.revision.checked_add(1) == Some(expected.revision)
                && near(expected.viewport_size, before.viewport_size)
                && near(expected.content_size, before.content_size)
                && near(expected.max_offset, before.max_offset)
                && observed.revision == expected.revision
                && near(observed.offset, expected.offset)
                && near(observed.viewport_size, expected.viewport_size)
                && near(observed.content_size, expected.content_size)
                && near(observed.max_offset, expected.max_offset),
            "scroll input {id} frame {frame_id} semantic mismatch: before={before:?}, expected={expected:?}, observed={observed:?}"
        );
        Ok(())
    }

    pub fn validate_virtual(
        &self,
        id: u64,
        frame_id: u64,
        observed: Option<&VirtualSnapshot>,
    ) -> Result<()> {
        let input = self
            .records
            .get(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        let InputKind::VirtualResults {
            step,
            logical_rows,
            expected_offset_y,
            expected_panel_updates,
        } = &input.trigger
        else {
            return Ok(());
        };
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "virtual input {id} step {step} observation does not match its presented frame {frame_id}"
        );
        let observed = observed.ok_or_else(|| {
            anyhow::anyhow!(
                "virtual input {id} step {step} frame {frame_id} has no synchronous redraw observation"
            )
        })?;
        observed
            .validate(*logical_rows, *expected_offset_y, *expected_panel_updates)
            .with_context(|| {
                format!("virtual input {id} step {step} frame {frame_id} semantic mismatch")
            })
    }

    pub fn validate_typing(
        &self,
        id: u64,
        frame_id: u64,
        observed: Option<&TypingSnapshot>,
    ) -> Result<()> {
        let input = self
            .records
            .get(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        let InputKind::TypingIme { step, expected } = &input.trigger else {
            return Ok(());
        };
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "typing input {id} step {step} observation does not match its presented frame {frame_id}"
        );
        let observed = observed.ok_or_else(|| {
            anyhow::anyhow!(
                "typing input {id} step {step} frame {frame_id} has no synchronous redraw observation"
            )
        })?;
        ensure!(
            observed == expected,
            "typing input {id} step {step} frame {frame_id} semantic mismatch: expected={expected:?}, observed={observed:?}"
        );
        Ok(())
    }

    pub fn validate_overlay(
        &self,
        id: u64,
        frame_id: u64,
        observed: Option<&OverlaySnapshot>,
    ) -> Result<()> {
        let input = self
            .records
            .get(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        let InputKind::NestedOverlay { step, expected } = &input.trigger else {
            return Ok(());
        };
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "overlay input {id} step {step} observation does not match its presented frame {frame_id}"
        );
        let observed = observed.ok_or_else(|| {
            anyhow::anyhow!(
                "overlay input {id} step {step} frame {frame_id} has no synchronous redraw observation"
            )
        })?;
        ensure!(
            observed == expected,
            "overlay input {id} step {step} frame {frame_id} semantic mismatch: expected={expected:?}, observed={observed:?}"
        );
        Ok(())
    }

    pub fn validate_global(
        &self,
        id: u64,
        frame_id: u64,
        observed: Option<&GlobalSnapshot>,
    ) -> Result<()> {
        let input = self
            .records
            .get(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        let InputKind::GlobalChange { step, expected, .. } = &input.trigger else {
            return Ok(());
        };
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "global input {id} step {step} observation does not match its presented frame {frame_id}"
        );
        let observed = observed.ok_or_else(|| {
            anyhow::anyhow!(
                "global input {id} step {step} frame {frame_id} has no synchronous redraw observation"
            )
        })?;
        ensure!(
            observed == expected,
            "global input {id} step {step} frame {frame_id} semantic mismatch: expected={expected:?}, observed={observed:?}"
        );
        Ok(())
    }

    pub fn validate_image(
        &self,
        id: u64,
        frame_id: u64,
        observed: Option<&ImageSnapshot>,
    ) -> Result<()> {
        let input = self
            .records
            .get(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        let InputKind::UnrelatedImage {
            step,
            sequence,
            expected_size,
            expected_source_bytes,
            expected_upload_bytes,
            diagnostics,
        } = &input.trigger
        else {
            return Ok(());
        };
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "image input {id} step {step} observation does not match its presented frame {frame_id}"
        );
        let observed = observed.ok_or_else(|| {
            anyhow::anyhow!(
                "image input {id} step {step} frame {frame_id} has no synchronous redraw observation"
            )
        })?;
        let generations_match = if *diagnostics {
            observed.image_generation_delta == Some(*sequence)
                && observed.target_generation_delta == Some(0)
        } else {
            observed.image_generation_delta.is_none() && observed.target_generation_delta.is_none()
        };
        ensure!(
            observed.input_id == id
                && observed.sequence == *sequence
                && observed.image_size == *expected_size
                && observed.source_bytes == *expected_source_bytes
                && observed.upload_bytes == *expected_upload_bytes
                && generations_match,
            "image input {id} step {step} frame {frame_id} semantic mismatch: sequence={sequence}, expected_size={expected_size:?}, expected_source_bytes={expected_source_bytes}, expected_upload_bytes={expected_upload_bytes}, diagnostics={diagnostics}, observed={observed:?}"
        );
        Ok(())
    }

    pub fn completed(&mut self, id: u64, frame_id: u64, elapsed_us: Option<u64>) -> Result<()> {
        let input = self
            .records
            .get_mut(usize::try_from(id)?.wrapping_sub(1))
            .ok_or_else(|| anyhow::anyhow!("unknown input id {id}"))?;
        ensure!(
            matches!(input.outcome, InputOutcome::AwaitingCompletion { frame_id: expected } if expected == frame_id),
            "input {id} completion does not match its presented frame"
        );
        ensure!(
            elapsed_us.is_some(),
            "input {id} has no completion observation"
        );
        input.outcome = InputOutcome::Completed { frame_id };
        input.input_to_gpu_completion_observed_us = elapsed_us;
        Ok(())
    }

    pub fn is_complete(&self, id: u64) -> bool {
        usize::try_from(id)
            .ok()
            .and_then(|id| self.records.get(id.wrapping_sub(1)))
            .is_some_and(|input| matches!(input.outcome, InputOutcome::Completed { .. }))
    }

    pub fn finalize_unfinished(&mut self, timed_out: bool) {
        for input in &mut self.records {
            let frame_id = match input.outcome {
                InputOutcome::AwaitingPresentation => None,
                InputOutcome::AwaitingCompletion { frame_id } => Some(frame_id),
                _ => continue,
            };
            input.outcome = if timed_out {
                InputOutcome::TimedOut { frame_id }
            } else {
                InputOutcome::Dropped { frame_id }
            };
        }
        self.pending = None;
    }

    pub fn counts(&self, phase: Option<SamplePhase>) -> InputCounts {
        let mut counts = InputCounts::default();
        for input in self
            .records
            .iter()
            .filter(|input| phase.is_none_or(|phase| input.phase == phase))
        {
            counts.admitted += 1;
            match input.outcome {
                InputOutcome::AwaitingPresentation => counts.awaiting_presentation += 1,
                InputOutcome::AwaitingCompletion { .. } => counts.awaiting_completion += 1,
                InputOutcome::Completed { .. } => {
                    counts.completed += 1;
                    if input
                        .input_to_gpu_completion_observed_us
                        .is_some_and(|us| us > INPUT_DEADLINE_US)
                    {
                        counts.completed_over_deadline += 1;
                    }
                }
                InputOutcome::Dropped { .. } => counts.dropped += 1,
                InputOutcome::TimedOut { .. } => counts.timed_out += 1,
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_counts_require_the_corresponding_completion_and_keep_deadline_denominators() {
        let mut ledger = InputLedger::default();
        let warmup = ledger
            .begin(
                SamplePhase::Warmup,
                InputKind::LocalEdit,
                Some(1),
                Instant::now(),
            )
            .unwrap();
        assert!(
            ledger
                .begin(
                    SamplePhase::Measured,
                    InputKind::PresentationRequest,
                    None,
                    Instant::now()
                )
                .is_err()
        );
        ledger.presented(warmup, 7, Some(10)).unwrap();
        assert!(!ledger.is_complete(warmup));
        let measured = ledger
            .begin(
                SamplePhase::Measured,
                InputKind::PresentationRequest,
                None,
                Instant::now(),
            )
            .unwrap();
        ledger.presented(measured, 9, Some(20)).unwrap();
        assert!(ledger.completed(measured, 7, Some(8_334)).is_err());
        assert_eq!(
            ledger
                .counts(Some(SamplePhase::Measured))
                .awaiting_completion,
            1
        );
        ledger.completed(measured, 9, Some(8_334)).unwrap();
        assert!(ledger.completed(measured, 9, Some(8_334)).is_err());
        ledger.completed(warmup, 7, Some(8_333)).unwrap();
        let warm = ledger.counts(Some(SamplePhase::Warmup));
        assert_eq!(
            (warm.admitted, warm.completed, warm.completed_over_deadline),
            (1, 1, 0)
        );
        let measured_counts = ledger.counts(Some(SamplePhase::Measured));
        assert_eq!(
            (
                measured_counts.admitted,
                measured_counts.completed,
                measured_counts.completed_over_deadline
            ),
            (1, 1, 1)
        );
        let exported = serde_json::to_value(&ledger.records).unwrap();
        assert_eq!(exported[1]["phase"], "measured");
        assert_eq!(exported[1]["trigger"]["kind"], "presentation_request");
        assert_eq!(exported[1]["outcome"]["status"], "completed");
        assert_eq!(exported[1]["outcome"]["frame_id"], 9);
        assert_eq!(exported[1]["input_to_gpu_completion_observed_us"], 8_334);
    }

    #[test]
    fn failed_run_accounts_for_both_unpresented_and_in_flight_requests() {
        for timed_out in [false, true] {
            let mut ledger = InputLedger::default();
            let in_flight = ledger
                .begin(
                    SamplePhase::Warmup,
                    InputKind::LocalEdit,
                    Some(1),
                    Instant::now(),
                )
                .unwrap();
            ledger.presented(in_flight, 4, Some(2)).unwrap();
            let unpresented = ledger
                .begin(
                    SamplePhase::Measured,
                    InputKind::PointerMotion,
                    None,
                    Instant::now(),
                )
                .unwrap();
            ledger.finalize_unfinished(timed_out);
            ledger.finalize_unfinished(!timed_out);
            let counts = ledger.counts(None);
            assert_eq!(counts.admitted, 2);
            assert_eq!(counts.completed, 0);
            assert_eq!(
                (counts.awaiting_completion, counts.awaiting_presentation),
                (0, 0)
            );
            assert_eq!(
                (counts.timed_out, counts.dropped),
                if timed_out { (2, 0) } else { (0, 2) }
            );
            assert!(!ledger.is_complete(in_flight));
            assert!(!ledger.is_complete(unpresented));
            let exported = serde_json::to_value(&ledger.records).unwrap();
            assert_eq!(exported[0]["outcome"]["frame_id"], 4);
            assert!(exported[1]["outcome"]["frame_id"].is_null());
        }
    }
}
