use std::time::{Duration, Instant};

use fret_host_winit::NativeFrameTimings;
use fret_render::SurfaceMetrics;
use fret_render_wgpu::RenderPerfSnapshot;
use serde::Serialize;

mod global_change;
mod inputs;
mod overlay;
mod renderer;
mod typing;
mod ui;
mod unrelated_image;
mod virtual_results;
pub(crate) use global_change::GlobalSnapshot;
pub(crate) use inputs::{FrameRole, INPUT_DEADLINE_US, InputKind, InputLedger, SamplePhase};
pub(crate) use overlay::{OverlayDismissal, OverlaySnapshot};
pub(crate) use renderer::RendererWork;
pub(crate) use typing::TypingSnapshot;
pub(crate) use ui::UiWork;
pub(crate) use unrelated_image::ImageSnapshot;
pub(crate) use virtual_results::VirtualSnapshot;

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

/// Scalar state captured at the synchronous redraw boundary, never in a GPU callback.
#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct ScrollSnapshot {
    pub offset: (f32, f32),
    pub revision: u64,
    pub viewport_size: (f32, f32),
    pub content_size: (f32, f32),
    pub max_offset: (f32, f32),
}

impl ScrollSnapshot {
    pub fn capture(handle: &fret_ui::ScrollHandle) -> Self {
        let offset = handle.offset();
        let viewport = handle.viewport_size();
        let content = handle.content_size();
        let max = handle.max_offset();
        Self {
            offset: (offset.x.0, offset.y.0),
            revision: handle.revision(),
            viewport_size: (viewport.width.0, viewport.height.0),
            content_size: (content.width.0, content.height.0),
            max_offset: (max.x.0, max.y.0),
        }
    }

    pub fn is_scrollable(self) -> bool {
        [
            self.offset,
            self.viewport_size,
            self.content_size,
            self.max_offset,
        ]
        .iter()
        .all(|&(x, y)| x.is_finite() && y.is_finite())
            && self.viewport_size.0 > 0.0
            && self.viewport_size.1 > 0.0
            && self.max_offset.1 >= 64.0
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll_observed: Option<ScrollSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub virtual_observed: Option<VirtualSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typing_observed: Option<TypingSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay_observed: Option<OverlaySnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_observed: Option<GlobalSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_observed: Option<ImageSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_upload_cpu_us: Option<u64>,
    pub gpu_completion_observed_us: Option<u64>,
    pub input_to_present_return_us: Option<u64>,
    pub input_to_gpu_completion_observed_us: Option<u64>,
    pub local_revision: Option<u64>,
    pub native_phases_us: Option<PhaseTimings>,
    #[serde(skip)]
    pub input_started: Option<Instant>,
    pub renderer_work: Option<RendererWork>,
    pub ui_work: Option<UiWork>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact_mounted: Option<crate::exact_mounted::Observation>,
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
            scroll_observed: None,
            virtual_observed: None,
            typing_observed: None,
            overlay_observed: None,
            global_observed: None,
            image_observed: None,
            image_upload_cpu_us: None,
            gpu_completion_observed_us: None,
            input_to_present_return_us: None,
            input_to_gpu_completion_observed_us: None,
            local_revision: None,
            native_phases_us: None,
            input_started: None,
            renderer_work: perf.map(RendererWork::from),
            ui_work: None,
            exact_mounted: None,
            flat_scene_ops: None,
            chunk_manifest_entries: None,
            chunk_manifest_ops: None,
            heap_at_redraw_start: None,
            heap_after_redraw: None,
            heap_delta: None,
        }
    }
}

/// Selected wgpu values, without retaining the Surface or cloning its configuration buffers.
#[cfg(feature = "scene-encoding-reference")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SurfaceConfigurationObservation {
    pub format: wgpu::TextureFormat,
    pub present_mode: wgpu::PresentMode,
    pub alpha_mode: wgpu::CompositeAlphaMode,
    pub desired_maximum_frame_latency: u32,
}

#[cfg(feature = "scene-encoding-reference")]
impl From<&wgpu::SurfaceConfiguration> for SurfaceConfigurationObservation {
    fn from(config: &wgpu::SurfaceConfiguration) -> Self {
        Self {
            format: config.format,
            present_mode: config.present_mode,
            alpha_mode: config.alpha_mode,
            desired_maximum_frame_latency: config.desired_maximum_frame_latency,
        }
    }
}

#[cfg(feature = "managed-validation-native")]
#[derive(Default, Serialize)]
pub(crate) struct NativeAcquireTrace {
    pub backend_render_attempts: usize,
    total_events: usize,
    tail: std::collections::VecDeque<serde_json::Value>,
}

#[cfg(feature = "managed-validation-native")]
impl NativeAcquireTrace {
    pub(crate) fn record(&mut self, event: &'static str, detail: serde_json::Value) {
        self.total_events = self.total_events.saturating_add(1);
        if self.tail.len() == 64 {
            self.tail.pop_front();
        }
        self.tail.push_back(serde_json::json!({
            "sequence": self.total_events, "event": event, "detail": detail,
        }));
    }
}

#[derive(Default)]
pub(crate) struct ProbeState {
    #[cfg(feature = "managed-validation-native")]
    pub native_acquire_trace: Option<NativeAcquireTrace>,
    pub adapter: Option<String>,
    pub direct_compact_reference_applied: Option<bool>,
    #[cfg(feature = "scene-encoding-reference")]
    pub surface_configuration: Option<SurfaceConfigurationObservation>,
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
    peak_pending_completions: usize,
    pub phase: SamplePhase,
    pub inputs: InputLedger,
    pub failure: Option<String>,
    pub timed_out: bool,
    pub completed: bool,
}

impl ProbeState {
    #[cfg(feature = "scene-encoding-reference")]
    pub fn observe_surface_configuration(&mut self, config: &wgpu::SurfaceConfiguration) {
        let observed = SurfaceConfigurationObservation::from(config);
        match self.surface_configuration {
            Some(expected) if observed != expected => {
                self.failure.get_or_insert_with(|| {
                    format!(
                        "selected surface configuration changed after a successful metric update: expected={expected:?}, observed={observed:?}"
                    )
                });
            }
            None => self.surface_configuration = Some(observed),
            Some(_) => {}
        }
    }

    /// Successful presents awaiting host-accepted callbacks, including delivery/event-loop lag.
    /// Excludes unrelated uploads and failed presents; this is not physical GPU queue depth.
    pub fn host_observed_outstanding_upper_bound(&self) -> usize {
        self.pending_completions
    }

    pub fn peak_host_observed_outstanding_upper_bound(&self) -> usize {
        self.peak_pending_completions
    }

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
        self.peak_pending_completions = self.peak_pending_completions.max(self.pending_completions);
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
        // Physical completion is accounted even when the semantic oracle rejects this frame.
        self.pending_completions -= 1;
        if let Some(id) = frame.input_id {
            if let Err(error) =
                self.inputs
                    .validate_scroll(id, frame.frame_id, frame.scroll_observed)
            {
                self.failure
                    .get_or_insert_with(|| format!("scroll frame validation failed: {error:#}"));
                return Err(error);
            }
            if let Err(error) =
                self.inputs
                    .validate_virtual(id, frame.frame_id, frame.virtual_observed.as_ref())
            {
                self.failure
                    .get_or_insert_with(|| format!("virtual frame validation failed: {error:#}"));
                return Err(error);
            }
            if let Err(error) =
                self.inputs
                    .validate_typing(id, frame.frame_id, frame.typing_observed.as_ref())
            {
                self.failure
                    .get_or_insert_with(|| format!("typing frame validation failed: {error:#}"));
                return Err(error);
            }
            if let Err(error) =
                self.inputs
                    .validate_overlay(id, frame.frame_id, frame.overlay_observed.as_ref())
            {
                self.failure
                    .get_or_insert_with(|| format!("overlay frame validation failed: {error:#}"));
                return Err(error);
            }
            if let Err(error) =
                self.inputs
                    .validate_global(id, frame.frame_id, frame.global_observed.as_ref())
            {
                self.failure
                    .get_or_insert_with(|| format!("global frame validation failed: {error:#}"));
                return Err(error);
            }
            if let Err(error) =
                self.inputs
                    .validate_image(id, frame.frame_id, frame.image_observed.as_ref())
            {
                self.failure
                    .get_or_insert_with(|| format!("image frame validation failed: {error:#}"));
                return Err(error);
            }
            self.inputs.completed(
                id,
                frame.frame_id,
                frame.input_to_gpu_completion_observed_us,
            )?;
        }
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

    fn scroll_before() -> ScrollSnapshot {
        ScrollSnapshot {
            offset: (0.0, 0.0),
            revision: 7,
            viewport_size: (960.0, 440.0),
            content_size: (960.0, 704.0),
            max_offset: (0.0, 264.0),
        }
    }

    fn overlay_after_cycle() -> OverlaySnapshot {
        OverlaySnapshot {
            parent_open: false,
            child_open: false,
            parent_actions: 1,
            child_actions: 1,
            parent_dismissals: 2,
            child_dismissals: 3,
            parent_closes: 1,
            child_closes: 1,
            parent_last_dismissal: Some(OverlayDismissal::OutsidePress),
            child_last_dismissal: Some(OverlayDismissal::Escape),
        }
    }

    #[test]
    fn scroll_request_completes_only_its_presented_frame_with_frozen_semantics() {
        let mut state = ProbeState::default();
        let before = scroll_before();
        let id = state
            .inputs
            .begin(
                SamplePhase::Measured,
                InputKind::ScrollResults {
                    before,
                    expected: ScrollSnapshot {
                        offset: (0.0, 64.0),
                        revision: 8,
                        ..before
                    },
                    delta_y: -64.0,
                },
                None,
                Instant::now(),
            )
            .unwrap();
        let mut frame = FrameSample::new(11, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut frame);
        frame.input_to_present_return_us = Some(3);
        frame.scroll_observed = Some(ScrollSnapshot {
            offset: (0.0, 64.0),
            revision: 8,
            ..before
        });
        state.record_presented(frame);
        assert!(!state.inputs.is_complete(id));
        assert!(
            state
                .inputs
                .validate_scroll(id, 12, state.frames[0].scroll_observed)
                .is_err()
        );
        assert!(state.accept_completion(completion(12)).is_err());
        assert!(!state.inputs.is_complete(id));
        state.accept_completion(completion(11)).unwrap();
        assert!(state.inputs.is_complete(id));
        assert!(state.all_frames_complete());
        assert!(
            state.frames[0]
                .input_to_gpu_completion_observed_us
                .is_some()
        );
        assert!(state.frames[0].gpu_completion_observed_us.is_some());
        let exported = serde_json::to_value(&state.frames[0]).unwrap();
        assert_eq!(exported["input_id"], id);
        assert_eq!(exported["scroll_observed"]["offset"][1], 64.0);
        let inputs = serde_json::to_value(&state.inputs.records).unwrap();
        assert_eq!(inputs[0]["trigger"]["before"]["revision"], 7);
        assert_eq!(inputs[0]["trigger"]["expected"]["revision"], 8);
        assert_eq!(inputs[0]["outcome"]["frame_id"], 11);
    }

    #[test]
    fn later_correct_scroll_redraw_cannot_repair_an_older_wrong_or_missing_snapshot() {
        let before = scroll_before();
        let correct = ScrollSnapshot {
            offset: (0.0, 64.0),
            revision: 8,
            ..before
        };
        for wrong in [
            None,
            Some(before),
            Some(ScrollSnapshot {
                revision: 7,
                ..correct
            }),
            Some(ScrollSnapshot {
                viewport_size: (960.0, 430.0),
                ..correct
            }),
            Some(ScrollSnapshot {
                content_size: (960.0, 705.0),
                ..correct
            }),
            Some(ScrollSnapshot {
                max_offset: (0.0, 265.0),
                ..correct
            }),
            Some(ScrollSnapshot {
                offset: (0.0, f32::NAN),
                ..correct
            }),
        ] {
            let mut state = ProbeState {
                phase: SamplePhase::Measured,
                ..Default::default()
            };
            let id = state
                .inputs
                .begin(
                    SamplePhase::Measured,
                    InputKind::ScrollResults {
                        before,
                        expected: ScrollSnapshot {
                            offset: (0.0, 64.0),
                            revision: 8,
                            ..before
                        },
                        delta_y: -64.0,
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut first);
            first.input_to_present_return_us = Some(3);
            first.scroll_observed = wrong;
            state.record_presented(first);
            let mut later = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut later);
            later.scroll_observed = Some(correct);
            state.record_presented(later);
            assert!(state.frames[1].input_id.is_none());
            assert!(state.frames[1].input_started.is_none());
            state.accept_completion(completion(2)).unwrap();
            assert!(state.accept_completion(completion(1)).is_err());
            assert!(state.failure.is_some());
            assert!(!state.inputs.is_complete(id));
            assert!(
                state.all_frames_complete(),
                "physical GPU completion remains accounted"
            );
            assert!(state.accept_completion(completion(1)).is_err());
            state.inputs.finalize_unfinished(false);
            let counts = state.inputs.counts(Some(SamplePhase::Measured));
            assert_eq!(
                (counts.admitted, counts.completed, counts.dropped),
                (1, 0, 1)
            );
        }
    }

    #[test]
    fn typing_request_completes_only_its_presented_frame_with_frozen_semantics() {
        let mut state = ProbeState {
            phase: SamplePhase::Measured,
            ..Default::default()
        };
        let expected = TypingSnapshot {
            draft: "a😀文".to_owned(),
            mirror: "a😀文".to_owned(),
            edits: 2,
        };
        let id = state
            .inputs
            .begin(
                SamplePhase::Measured,
                InputKind::TypingIme {
                    step: "commit_echo",
                    expected: expected.clone(),
                },
                None,
                Instant::now(),
            )
            .unwrap();
        assert!(
            state
                .inputs
                .validate_typing(id, 11, Some(&expected))
                .is_err()
        );
        let mut frame = FrameSample::new(11, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut frame);
        frame.input_to_present_return_us = Some(3);
        frame.typing_observed = Some(TypingSnapshot {
            draft: "a😀文".to_owned(),
            mirror: "a😀文".to_owned(),
            edits: 2,
        });
        state.record_presented(frame);
        assert!(!state.inputs.is_complete(id));
        assert!(
            state
                .inputs
                .validate_typing(id, 12, state.frames[0].typing_observed.as_ref())
                .is_err()
        );

        let mut later = FrameSample::new(12, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut later);
        later.typing_observed = Some(TypingSnapshot {
            draft: "a😀文!".to_owned(),
            mirror: "a😀文!".to_owned(),
            edits: 3,
        });
        state.record_presented(later);
        assert_eq!(state.frames[1].role, FrameRole::ExtraRedraw);
        assert!(state.frames[1].input_id.is_none());
        assert!(state.accept_completion(completion(13)).is_err());
        state.accept_completion(completion(12)).unwrap();
        assert!(!state.inputs.is_complete(id));
        assert!(!state.all_frames_complete());
        state.accept_completion(completion(11)).unwrap();
        assert!(state.inputs.is_complete(id));
        assert!(state.all_frames_complete());
        assert!(state.failure.is_none());
        assert!(state.accept_completion(completion(11)).is_err());
        assert!(
            state
                .inputs
                .validate_typing(id, 11, Some(&expected))
                .is_err()
        );
        assert!(state.frames[0].gpu_completion_observed_us.is_some());
        assert!(
            state.frames[0]
                .input_to_gpu_completion_observed_us
                .is_some()
        );
        let exported = serde_json::to_value(&state.frames[0]).unwrap();
        assert_eq!(exported["input_id"], id);
        assert_eq!(exported["typing_observed"]["draft"], "a😀文");
        assert_eq!(exported["typing_observed"]["mirror"], "a😀文");
        assert_eq!(exported["typing_observed"]["edits"], 2);
        let inputs = serde_json::to_value(&state.inputs.records).unwrap();
        assert_eq!(inputs[0]["trigger"]["kind"], "typing_ime");
        assert_eq!(inputs[0]["trigger"]["step"], "commit_echo");
        assert_eq!(
            inputs[0]["trigger"]["expected"],
            exported["typing_observed"]
        );
        assert_eq!(inputs[0]["outcome"]["status"], "completed");
        assert_eq!(inputs[0]["outcome"]["frame_id"], 11);
    }

    #[test]
    fn later_correct_typing_redraw_cannot_repair_an_older_wrong_or_missing_snapshot() {
        let correct = TypingSnapshot {
            draft: "a😀文".to_owned(),
            mirror: "a😀文".to_owned(),
            edits: 2,
        };
        for wrong in [
            None,
            Some(TypingSnapshot {
                draft: "a😀文文".to_owned(),
                ..correct.clone()
            }),
            Some(TypingSnapshot {
                mirror: "a😀z".to_owned(),
                ..correct.clone()
            }),
            Some(TypingSnapshot {
                edits: 3,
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
                    InputKind::TypingIme {
                        step: "commit_echo",
                        expected: correct.clone(),
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let mut first = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut first);
            first.input_to_present_return_us = Some(3);
            first.typing_observed = wrong;
            state.record_presented(first);
            assert!(state.accept_completion(completion(1)).is_err());
            assert!(
                state
                    .failure
                    .as_deref()
                    .unwrap()
                    .starts_with("typing frame validation failed:")
            );
            assert!(!state.inputs.is_complete(id));
            assert!(state.frames[0].gpu_completion_observed_us.is_some());
            assert!(
                state.all_frames_complete(),
                "rejected semantics still account physical GPU completion"
            );
            assert_eq!(
                state
                    .inputs
                    .counts(Some(SamplePhase::Measured))
                    .awaiting_completion,
                1
            );

            let mut later = FrameSample::new(2, SurfaceMetrics::initial(960, 640), 0, None);
            state.stamp_frame(&mut later);
            later.typing_observed = Some(correct.clone());
            state.record_presented(later);
            assert_eq!(state.frames[1].role, FrameRole::ExtraRedraw);
            assert!(state.frames[1].input_id.is_none());
            assert!(state.frames[1].input_started.is_none());
            state.accept_completion(completion(2)).unwrap();
            assert!(state.inputs.validate_typing(id, 2, Some(&correct)).is_err());
            assert!(state.accept_completion(completion(1)).is_err());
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

    #[test]
    fn overlay_request_completes_only_its_presented_frame_with_frozen_semantics() {
        let mut state = ProbeState {
            phase: SamplePhase::Measured,
            ..Default::default()
        };
        let expected = overlay_after_cycle();
        let id = state
            .inputs
            .begin(
                SamplePhase::Measured,
                InputKind::NestedOverlay {
                    step: "close_parent_control",
                    expected,
                },
                None,
                Instant::now(),
            )
            .unwrap();
        assert!(
            state
                .inputs
                .validate_overlay(id, 11, Some(&expected))
                .is_err()
        );
        let mut frame = FrameSample::new(11, SurfaceMetrics::initial(320, 240), 0, None);
        state.stamp_frame(&mut frame);
        frame.input_to_present_return_us = Some(3);
        frame.overlay_observed = Some(expected);
        state.record_presented(frame);
        assert!(!state.inputs.is_complete(id));
        assert!(
            state
                .inputs
                .validate_overlay(id, 12, Some(&expected))
                .is_err()
        );
        assert!(state.accept_completion(completion(12)).is_err());

        let mut later = FrameSample::new(12, SurfaceMetrics::initial(320, 240), 0, None);
        state.stamp_frame(&mut later);
        later.overlay_observed = Some(OverlaySnapshot {
            parent_open: true,
            ..expected
        });
        state.record_presented(later);
        assert_eq!(state.frames[1].role, FrameRole::ExtraRedraw);
        assert!(state.frames[1].input_id.is_none());
        state.accept_completion(completion(12)).unwrap();
        assert!(!state.inputs.is_complete(id));
        assert!(!state.all_frames_complete());
        state.accept_completion(completion(11)).unwrap();
        assert!(state.inputs.is_complete(id));
        assert!(state.all_frames_complete());
        assert!(state.failure.is_none());
        assert!(
            state
                .inputs
                .validate_overlay(id, 11, Some(&expected))
                .is_err()
        );
        assert!(state.frames[0].gpu_completion_observed_us.is_some());
        assert!(
            state.frames[0]
                .input_to_gpu_completion_observed_us
                .is_some()
        );
        let exported = serde_json::to_value(&state.frames[0]).unwrap();
        assert_eq!(exported["input_id"], id);
        assert_eq!(
            exported["overlay_observed"],
            serde_json::to_value(expected).unwrap()
        );
        assert_eq!(
            exported["overlay_observed"]["parent_last_dismissal"],
            "outside_press"
        );
        assert_eq!(
            exported["overlay_observed"]["child_last_dismissal"],
            "escape"
        );
        let inputs = serde_json::to_value(&state.inputs.records).unwrap();
        assert_eq!(inputs[0]["trigger"]["kind"], "nested_overlay");
        assert_eq!(inputs[0]["trigger"]["step"], "close_parent_control");
        assert_eq!(
            inputs[0]["trigger"]["expected"],
            exported["overlay_observed"]
        );
        assert_eq!(inputs[0]["outcome"]["status"], "completed");
        assert_eq!(inputs[0]["outcome"]["frame_id"], 11);
    }

    #[test]
    fn later_correct_overlay_redraw_cannot_repair_an_older_wrong_or_missing_snapshot() {
        let correct = overlay_after_cycle();
        for wrong in [
            None,
            Some(OverlaySnapshot {
                child_open: true,
                ..correct
            }),
            Some(OverlaySnapshot {
                parent_actions: 2,
                ..correct
            }),
            Some(OverlaySnapshot {
                child_last_dismissal: Some(OverlayDismissal::OutsidePress),
                ..correct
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
                    InputKind::NestedOverlay {
                        step: "close_parent_control",
                        expected: correct,
                    },
                    None,
                    Instant::now(),
                )
                .unwrap();
            let mut first = FrameSample::new(1, SurfaceMetrics::initial(320, 240), 0, None);
            state.stamp_frame(&mut first);
            first.input_to_present_return_us = Some(3);
            first.overlay_observed = wrong;
            state.record_presented(first);
            assert!(state.accept_completion(completion(1)).is_err());
            let failure = state.failure.clone();
            assert!(
                failure
                    .as_deref()
                    .unwrap()
                    .starts_with("overlay frame validation failed:")
            );
            assert!(!state.inputs.is_complete(id));
            assert_eq!(state.frames[0].gpu_completion_observed_us, Some(7));
            assert_eq!(state.pending_completions, 0);
            assert!(state.all_frames_complete());
            let counts = state.inputs.counts(Some(SamplePhase::Measured));
            assert_eq!((counts.completed, counts.awaiting_completion), (0, 1));

            let mut later = FrameSample::new(2, SurfaceMetrics::initial(320, 240), 0, None);
            state.stamp_frame(&mut later);
            later.overlay_observed = Some(correct);
            state.record_presented(later);
            assert_eq!(state.frames[1].role, FrameRole::ExtraRedraw);
            assert!(state.frames[1].input_id.is_none());
            state.accept_completion(completion(2)).unwrap();
            assert!(
                state
                    .inputs
                    .validate_overlay(id, 2, Some(&correct))
                    .is_err()
            );
            assert!(state.accept_completion(completion(1)).is_err());
            assert_eq!(state.frames[0].overlay_observed, wrong);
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

    #[test]
    fn text_focus_setup_completes_without_a_typing_snapshot() {
        let mut state = ProbeState {
            phase: SamplePhase::Setup,
            ..Default::default()
        };
        let id = state
            .inputs
            .begin(
                SamplePhase::Setup,
                InputKind::TextFocus,
                None,
                Instant::now(),
            )
            .unwrap();
        assert!(state.inputs.validate_overlay(id, 99, None).is_ok());
        let mut frame = FrameSample::new(1, SurfaceMetrics::initial(960, 640), 0, None);
        state.stamp_frame(&mut frame);
        frame.input_to_present_return_us = Some(3);
        state.record_presented(frame);
        state.accept_completion(completion(1)).unwrap();
        assert!(state.inputs.is_complete(id));
        assert!(state.failure.is_none());
        assert!(state.all_frames_complete());
        let inputs = serde_json::to_value(&state.inputs.records).unwrap();
        assert_eq!(inputs[0]["trigger"]["kind"], "text_focus");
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
        assert!(exported.get("typing_observed").is_none());
        assert!(exported.get("overlay_observed").is_none());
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
        assert_eq!(state.host_observed_outstanding_upper_bound(), 0);
        assert_eq!(state.peak_host_observed_outstanding_upper_bound(), 0);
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
        assert_eq!(state.host_observed_outstanding_upper_bound(), 2);
        assert_eq!(state.peak_host_observed_outstanding_upper_bound(), 2);
        assert!(state.accept_completion(completion(2)).is_err());
        assert_eq!(state.host_observed_outstanding_upper_bound(), 2);
        state.accept_completion(completion(1)).unwrap();
        assert!(state.accept_completion(completion(1)).is_err());
        assert_eq!(state.host_observed_outstanding_upper_bound(), 1);
        assert!(!state.all_frames_complete());
        state.accept_completion(completion(3)).unwrap();
        assert!(state.all_frames_complete());
        assert_eq!(state.host_observed_outstanding_upper_bound(), 0);
        assert_eq!(state.peak_host_observed_outstanding_upper_bound(), 2);
        state.record_presented(FrameSample::new(
            4,
            SurfaceMetrics::initial(960, 640),
            0,
            None,
        ));
        assert_eq!(state.host_observed_outstanding_upper_bound(), 1);
        assert_eq!(state.peak_host_observed_outstanding_upper_bound(), 2);
        state.accept_completion(completion(4)).unwrap();
        assert!(state.all_frames_complete());
        assert_eq!(state.host_observed_outstanding_upper_bound(), 0);
    }

    #[cfg(feature = "scene-encoding-reference")]
    #[test]
    fn surface_configuration_observation_accepts_resize_and_rejects_latency_drift() {
        let mut state = ProbeState::default();
        let mut config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            width: 960,
            height: 640,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: Vec::new(),
        };
        state.observe_surface_configuration(&config);
        let initial = state.surface_configuration;
        assert!(initial.is_some());
        config.width = 1000;
        config.height = 700;
        state.observe_surface_configuration(&config);
        assert!(state.failure.is_none());
        assert_eq!(state.surface_configuration, initial);
        config.desired_maximum_frame_latency = 3;
        state.observe_surface_configuration(&config);
        assert!(
            state
                .failure
                .as_deref()
                .unwrap()
                .contains("configuration changed")
        );
        assert_eq!(state.surface_configuration, initial);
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
