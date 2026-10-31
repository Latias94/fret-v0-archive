use std::time::{Duration, Instant};

use fret_host_winit::NativeFrameTimings;
use fret_render::SurfaceMetrics;
use fret_render_wgpu::RenderPerfSnapshot;
use serde::Serialize;

mod inputs;
mod renderer;
mod ui;
pub(crate) use inputs::{FrameRole, INPUT_DEADLINE_US, InputKind, InputLedger, SamplePhase};
pub(crate) use renderer::RendererWork;
pub(crate) use ui::UiWork;

pub(crate) fn micros(value: Duration) -> u64 {
    u64::try_from(value.as_micros()).unwrap_or(u64::MAX)
}

pub(crate) struct GpuCompletion {
    pub frame_id: u64,
    pub observed_after_us: u64,
    pub observed_at: Instant,
}

#[derive(Debug, Serialize)]
pub(crate) struct PhaseTimings {
    input: u64,
    runtime: u64,
    publication: u64,
    render: u64,
    present: u64,
    completions: u64,
    safe_point: u64,
    total: u64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct HeapSnapshot {
    /// DHAT's cumulative requested allocation total, including reallocations.
    pub total_bytes: u64,
    /// DHAT's cumulative allocation event total, including reallocations.
    pub total_blocks: u64,
    /// Bytes currently tracked as live by DHAT.
    pub curr_bytes: u64,
    /// Blocks currently tracked as live by DHAT.
    pub curr_blocks: u64,
    /// DHAT's profile-wide byte peak.
    pub max_bytes: u64,
    /// Blocks live at DHAT's profile-wide byte peak.
    pub max_blocks: u64,
}

impl HeapSnapshot {
    #[cfg(feature = "heap-profile")]
    pub(crate) fn from_stats(stats: dhat::HeapStats) -> Self {
        Self {
            total_bytes: stats.total_bytes,
            total_blocks: stats.total_blocks,
            curr_bytes: stats.curr_bytes as u64,
            curr_blocks: stats.curr_blocks as u64,
            max_bytes: stats.max_bytes as u64,
            max_blocks: stats.max_blocks as u64,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct HeapDelta {
    pub allocated_bytes: u64,
    pub allocated_blocks: u64,
    pub live_bytes: i64,
    pub live_blocks: i64,
}

#[derive(Debug, Serialize)]
pub(crate) struct RedrawHeapSample {
    pub presented_frame_index_before: usize,
    pub presented_frame_index_after: usize,
    pub before: HeapSnapshot,
    pub after: HeapSnapshot,
    pub delta: HeapDelta,
}

impl HeapDelta {
    pub(crate) fn between(before: HeapSnapshot, after: HeapSnapshot) -> Self {
        Self {
            allocated_bytes: after.total_bytes.saturating_sub(before.total_bytes),
            allocated_blocks: after.total_blocks.saturating_sub(before.total_blocks),
            live_bytes: signed_delta(before.curr_bytes, after.curr_bytes),
            live_blocks: signed_delta(before.curr_blocks, after.curr_blocks),
        }
    }
}

fn signed_delta(before: u64, after: u64) -> i64 {
    let delta = i128::from(after) - i128::from(before);
    i64::try_from(delta).unwrap_or(if delta.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    })
}

impl From<NativeFrameTimings> for PhaseTimings {
    fn from(timings: NativeFrameTimings) -> Self {
        Self {
            input: micros(timings.input()),
            runtime: micros(timings.runtime()),
            publication: micros(timings.publication()),
            render: micros(timings.render()),
            present: micros(timings.present()),
            completions: micros(timings.completions()),
            safe_point: micros(timings.safe_point()),
            total: micros(timings.total()),
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct FrameSample {
    pub frame_id: u64,
    pub phase: SamplePhase,
    pub role: FrameRole,
    pub input_id: Option<u64>,
    pub metrics_revision: u64,
    pub physical_size: (u32, u32),
    pub scale_factor: f64,
    pub render_cpu_us: u64,
    pub present_cpu_us: u64,
    pub redraw_cpu_us: u64,
    pub root_views_authored: u64,
    pub local_views_authored: u64,
    pub scene_revision: u64,
    pub gpu_completion_observed_us: Option<u64>,
    pub input_to_present_return_us: Option<u64>,
    pub input_to_gpu_completion_observed_us: Option<u64>,
    pub local_revision: Option<u64>,
    pub native_phases_us: Option<PhaseTimings>,
    #[serde(skip)]
    pub input_started: Option<Instant>,
    pub renderer_work: Option<RendererWork>,
    pub ui_work: Option<UiWork>,
    pub flat_scene_ops: Option<u64>,
    pub chunk_manifest_entries: Option<u64>,
    pub chunk_manifest_ops: Option<u64>,
    pub heap_at_redraw_start: Option<HeapSnapshot>,
    pub heap_after_redraw: Option<HeapSnapshot>,
    pub heap_delta: Option<HeapDelta>,
}

impl FrameSample {
    pub fn new(
        frame_id: u64,
        metrics: SurfaceMetrics,
        render_cpu_us: u64,
        perf: Option<RenderPerfSnapshot>,
    ) -> Self {
        Self {
            frame_id,
            phase: SamplePhase::Startup,
            role: FrameRole::Startup,
            input_id: None,
            metrics_revision: metrics.revision().get(),
            physical_size: metrics.physical_size(),
            scale_factor: metrics.scale_factor(),
            render_cpu_us,
            present_cpu_us: 0,
            redraw_cpu_us: 0,
            root_views_authored: 0,
            local_views_authored: 0,
            scene_revision: 0,
            gpu_completion_observed_us: None,
            input_to_present_return_us: None,
            input_to_gpu_completion_observed_us: None,
            local_revision: None,
            native_phases_us: None,
            input_started: None,
            renderer_work: perf.map(RendererWork::from),
            ui_work: None,
            flat_scene_ops: None,
            chunk_manifest_entries: None,
            chunk_manifest_ops: None,
            heap_at_redraw_start: None,
            heap_after_redraw: None,
            heap_delta: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct ProbeState {
    pub adapter: Option<String>,
    pub font_environment: Option<crate::font_environment::FontEnvironment>,
    pub font_resolution: Option<serde_json::Value>,
    pub device: Option<wgpu::Device>,
    pub surface_creations: usize,
    pub metrics_updates: usize,
    pub releases_started: usize,
    pub releases_acknowledged: usize,
    pub frames: Vec<FrameSample>,
    pub heap_redraws: Vec<RedrawHeapSample>,
    pending_completions: usize,
    pub phase: SamplePhase,
    pub inputs: InputLedger,
    pub failure: Option<String>,
    pub timed_out: bool,
    pub completed: bool,
}

impl ProbeState {
    pub fn stamp_frame(&self, sample: &mut FrameSample) {
        sample.phase = self.phase;
        if let Some(input) = self
            .inputs
            .stamp(sample.metrics_revision, sample.physical_size)
        {
            sample.role = FrameRole::Requested;
            sample.input_id = Some(input.id);
            sample.input_started = Some(input.started);
            sample.local_revision = input.local_revision;
        } else if !self.frames.is_empty() || self.phase != SamplePhase::Startup {
            sample.role = FrameRole::ExtraRedraw;
        }
    }

    pub fn record_presented(&mut self, sample: FrameSample) {
        if let Some(id) = sample.input_id
            && let Err(error) =
                self.inputs
                    .presented(id, sample.frame_id, sample.input_to_present_return_us)
        {
            self.failure
                .get_or_insert_with(|| format!("input presentation accounting failed: {error:#}"));
        }
        self.frames.push(sample);
        self.pending_completions += 1;
    }

    pub fn accept_completion(&mut self, completion: GpuCompletion) -> anyhow::Result<()> {
        let index = self
            .frames
            .binary_search_by_key(&completion.frame_id, |frame| frame.frame_id)
            .map_err(|_| anyhow::anyhow!("completion refers to an unpresented frame"))?;
        let frame = &mut self.frames[index];
        anyhow::ensure!(
            frame.gpu_completion_observed_us.is_none(),
            "duplicate GPU completion for frame {}",
            frame.frame_id
        );
        frame.gpu_completion_observed_us = Some(completion.observed_after_us);
        frame.input_to_gpu_completion_observed_us = frame
            .input_started
            .map(|start| micros(completion.observed_at.duration_since(start)));
        if let Some(id) = frame.input_id {
            self.inputs.completed(
                id,
                frame.frame_id,
                frame.input_to_gpu_completion_observed_us,
            )?;
        }
        self.pending_completions -= 1;
        Ok(())
    }

    pub fn all_frames_complete(&self) -> bool {
        !self.frames.is_empty() && self.pending_completions == 0
    }

    pub fn complete_close(
        &mut self,
        recovery_requested: bool,
        window_count: usize,
    ) -> anyhow::Result<bool> {
        anyhow::ensure!(
            !recovery_requested,
            "native lifecycle requested recovery during close"
        );
        let inputs = self.inputs.counts(None);
        if window_count == 0
            && self.releases_acknowledged == 1
            && self.all_frames_complete()
            && inputs.admitted == inputs.completed
        {
            self.completed = true;
        }
        Ok(self.completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn completion(frame_id: u64) -> GpuCompletion {
        GpuCompletion {
            frame_id,
            observed_after_us: 7,
            observed_at: Instant::now(),
        }
    }

    #[test]
    fn heap_delta_preserves_cumulative_allocation_and_signed_live_changes() {
        let before = HeapSnapshot {
            total_bytes: 100,
            total_blocks: 4,
            curr_bytes: 40,
            curr_blocks: 2,
            max_bytes: 80,
            max_blocks: 3,
        };
        let after = HeapSnapshot {
            total_bytes: 180,
            total_blocks: 7,
            curr_bytes: 24,
            curr_blocks: 1,
            max_bytes: 96,
            max_blocks: 4,
        };

        assert_eq!(
            HeapDelta::between(before, after),
            HeapDelta {
                allocated_bytes: 80,
                allocated_blocks: 3,
                live_bytes: -16,
                live_blocks: -1,
            }
        );
    }

    #[test]
    fn exported_first_frame_has_an_explicit_startup_role() {
        let mut state = ProbeState::default();
        state.record_presented(FrameSample::new(
            1,
            SurfaceMetrics::initial(960, 640),
            0,
            None,
        ));
        let exported = serde_json::to_value(&state.frames[0]).unwrap();
        assert_eq!(exported["phase"], "startup");
        assert_eq!(exported["role"], "startup");
    }

    #[test]
    fn extra_redraw_does_not_repeat_a_presented_inputs_latency_sample() {
        let mut state = ProbeState::default();
        let started = Instant::now();
        state.phase = SamplePhase::Measured;
        let input_id = state
            .inputs
            .begin(
                SamplePhase::Measured,
                InputKind::LocalEdit,
                Some(1),
                started,
            )
            .unwrap();
        let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut first);
        first.input_to_present_return_us = Some(5);
        state.record_presented(first);

        let mut extra = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut extra);
        extra.input_to_present_return_us = extra.input_started.map(|_| 10);
        state.record_presented(extra);
        state
            .accept_completion(GpuCompletion {
                frame_id: 2,
                observed_after_us: 7,
                observed_at: started + Duration::from_micros(40),
            })
            .unwrap();
        state
            .accept_completion(GpuCompletion {
                frame_id: 1,
                observed_after_us: 7,
                observed_at: started + Duration::from_micros(50),
            })
            .unwrap();

        assert_eq!(state.frames[0].input_id, Some(input_id));
        assert_eq!(state.frames[0].role, FrameRole::Requested);
        assert_eq!(state.frames[1].role, FrameRole::ExtraRedraw);
        assert!(state.frames[1].input_id.is_none());
        assert!(state.inputs.is_complete(input_id));
        assert_eq!(
            state.inputs.counts(Some(SamplePhase::Measured)).completed,
            1
        );
        assert_eq!(state.frames[0].local_revision, Some(1));
        assert_eq!(state.frames[0].input_to_present_return_us, Some(5));
        assert_eq!(
            state.frames[0].input_to_gpu_completion_observed_us,
            Some(50)
        );
        assert!(state.frames[1].input_started.is_none());
        assert!(state.frames[1].local_revision.is_none());
        assert!(state.frames[1].input_to_present_return_us.is_none());
        assert!(
            state.frames[1]
                .input_to_gpu_completion_observed_us
                .is_none()
        );
        assert!(state.all_frames_complete());
    }

    #[test]
    fn older_presentation_does_not_consume_a_newer_pending_input() {
        let mut state = ProbeState::default();
        let first_started = Instant::now();
        let second_started = first_started + Duration::from_micros(1);
        let input_id = state
            .inputs
            .begin(
                SamplePhase::Measured,
                InputKind::LocalEdit,
                Some(2),
                second_started,
            )
            .unwrap();
        let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
        first.input_started = Some(first_started);
        first.local_revision = Some(1);
        state.record_presented(first);
        let pending = state.inputs.stamp(1, (960, 640)).unwrap();
        assert_eq!(pending.started, second_started);
        assert_eq!(pending.local_revision, Some(2));

        let mut second = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut second);
        second.input_to_present_return_us = Some(5);
        state.record_presented(second);
        assert!(state.inputs.stamp(1, (960, 640)).is_none());
        assert_eq!(state.frames[1].input_id, Some(input_id));
        assert_eq!(state.frames[0].local_revision, Some(1));
        assert_eq!(state.frames[1].local_revision, Some(2));
    }

    #[test]
    fn unknown_and_duplicate_completions_cannot_finish_another_frame() {
        let mut state = ProbeState::default();
        assert!(!state.all_frames_complete());
        state.record_presented(FrameSample::new(
            1,
            SurfaceMetrics::initial(960, 640),
            0,
            None,
        ));
        state.record_presented(FrameSample::new(
            3,
            SurfaceMetrics::initial(960, 640),
            0,
            None,
        ));
        assert!(state.accept_completion(completion(2)).is_err());
        state.accept_completion(completion(1)).unwrap();
        assert!(state.accept_completion(completion(1)).is_err());
        assert!(!state.all_frames_complete());
        state.accept_completion(completion(3)).unwrap();
        assert!(state.all_frames_complete());
    }

    #[test]
    fn out_of_order_completion_keeps_the_input_observation_and_pending_work() {
        let mut state = ProbeState::default();
        let started = Instant::now();
        let mut frame = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
        frame.input_started = Some(started);
        state.record_presented(frame);
        state.record_presented(FrameSample::new(
            2,
            SurfaceMetrics::initial(960, 640),
            0,
            None,
        ));
        state.accept_completion(completion(2)).unwrap();
        assert!(!state.all_frames_complete());
        state
            .accept_completion(GpuCompletion {
                frame_id: 1,
                observed_after_us: 7,
                observed_at: started + Duration::from_micros(50),
            })
            .unwrap();
        assert_eq!(
            state.frames[0].input_to_gpu_completion_observed_us,
            Some(50)
        );
        assert_eq!(state.frames[1].input_to_gpu_completion_observed_us, None);
        assert!(state.all_frames_complete());
    }

    #[test]
    fn resize_requires_a_completed_frame_at_the_new_metrics_and_size() {
        use fret_render::{RenderTargetColorSpace, SurfaceMetricsRevision};

        let mut state = ProbeState::default();
        let old = SurfaceMetrics::initial(960, 640);
        let target = (1000, 700);
        state.record_presented(FrameSample::new(1, old, 0, None));
        state.accept_completion(completion(1)).unwrap();
        let metrics_before = old.revision().get();
        state.phase = SamplePhase::Resize;
        let input_id = state
            .inputs
            .begin(
                SamplePhase::Resize,
                InputKind::Resize {
                    metrics_before,
                    expected_size: target,
                },
                None,
                Instant::now(),
            )
            .unwrap();

        let stale_metrics = SurfaceMetrics::new(
            old.revision(),
            target.0,
            target.1,
            1.0,
            RenderTargetColorSpace::Srgb,
            true,
        )
        .unwrap();
        let mut old_frame = FrameSample::new(2, stale_metrics, 0, None);
        state.stamp_frame(&mut old_frame);
        assert!(old_frame.input_id.is_none());
        assert_eq!(old_frame.role, FrameRole::ExtraRedraw);
        state.record_presented(old_frame);
        state.accept_completion(completion(2)).unwrap();
        state.metrics_updates = 2;
        assert!(!state.inputs.is_complete(input_id));

        let wrong_size = SurfaceMetrics::new(
            SurfaceMetricsRevision::new(2).unwrap(),
            980,
            680,
            1.0,
            RenderTargetColorSpace::Srgb,
            true,
        )
        .unwrap();
        let mut wrong_frame = FrameSample::new(3, wrong_size, 0, None);
        state.stamp_frame(&mut wrong_frame);
        assert!(wrong_frame.input_id.is_none());
        state.record_presented(wrong_frame);
        state.accept_completion(completion(3)).unwrap();
        assert!(!state.inputs.is_complete(input_id));

        let new = SurfaceMetrics::new(
            SurfaceMetricsRevision::new(3).unwrap(),
            target.0,
            target.1,
            1.0,
            RenderTargetColorSpace::Srgb,
            true,
        )
        .unwrap();
        let mut resized_frame = FrameSample::new(4, new, 0, None);
        state.stamp_frame(&mut resized_frame);
        assert_eq!(resized_frame.input_id, Some(input_id));
        resized_frame.input_to_present_return_us = Some(5);
        state.record_presented(resized_frame);
        assert!(!state.inputs.is_complete(input_id));
        state.accept_completion(completion(4)).unwrap();
        assert!(state.inputs.is_complete(input_id));
        assert!(state.inputs.stamp(new.revision().get(), target).is_none());
    }

    #[test]
    fn released_close_with_completed_gpu_work_cannot_hide_recovery() {
        let mut state = ProbeState {
            releases_acknowledged: 1,
            ..Default::default()
        };
        state.record_presented(FrameSample::new(
            1,
            SurfaceMetrics::initial(1000, 700),
            0,
            None,
        ));
        state.accept_completion(completion(1)).unwrap();
        assert!(state.complete_close(true, 0).is_err());
        assert!(!state.completed);
        assert!(!state.complete_close(false, 1).unwrap());
        assert!(state.complete_close(false, 0).unwrap());
    }
}
