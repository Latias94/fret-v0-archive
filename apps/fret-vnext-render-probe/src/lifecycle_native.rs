//! One destructive native lifecycle script using the existing framework-owned host.
//! Completion callbacks are host observations, not scanout or an admitted release campaign.

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use fret_core::{AppWindowId, Rect};
use fret_host_winit::recovery::{NativeRecoveryHandoff, into_native_recovery_handoff};
use fret_host_winit::{
    NativeEventLoopOwner, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowTarget,
    NativeLifecycleApplication, NativeLifecycleInitialWindow, NativeLifecyclePort,
    NativeWindowBinding,
};
use fret_render_wgpu::WgpuContext;
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleApplicationStartupOutcome,
    LifecycleRecoveryBegin,
};
use fret_runtime::recovery::{RecoveryMode, RecoveryPoll};
use fret_runtime::restart::UiWindowExecutionPhase;
use serde_json::{Value, json};
use slotmap::KeyData;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{WindowAttributes, WindowId};

use crate::Args;
use crate::lifecycle_backend::LifecycleBootstrap;
use crate::lifecycle_script as script;
use crate::report::{FrameRole, GpuCompletion, ProbeState, SamplePhase, micros};
use crate::workload::window_transfer as fixture;

type Lifecycle = ApplicationLifecycle<NativeLifecyclePort<crate::backend::ObservedBackend>>;
type Publication = NativeInitialWindowPublication<fixture::Startup>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    InitialA,
    SetupA,
    OpenB,
    InitialB,
    SetupB,
    Active(usize),
    Sibling(usize),
    CloseB,
    AfterClose,
    AwaitRecovery,
}

struct FrameWait {
    side: usize,
    before: usize,
    label: String,
    started: Instant,
}

#[derive(Default)]
struct Evidence {
    steps: Vec<Value>,
    observations: Vec<Value>,
    script_frames: usize,
    failure: Option<String>,
    timed_out: bool,
    loss_fenced: bool,
    post_loss_pending_input: Option<usize>,
    loss_coordinate: Option<(
        fret_runtime::resource::ScopeId,
        fret_runtime::window_publication::WindowPublicationId,
    )>,
}

struct Probe<F, G>
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
    G: FnOnce(&mut Lifecycle, &NativeInitialWindowTarget) -> Publication,
{
    owner:
        NativeEventLoopOwner<NativeLifecycleApplication<LifecycleBootstrap, F, fixture::Startup>>,
    ids: [AppWindowId; 2],
    states: [Rc<RefCell<ProbeState>>; 2],
    signals: Rc<fixture::Signals>,
    shared_context: Rc<RefCell<Option<WgpuContext>>>,
    completions: Receiver<GpuCompletion>,
    evidence: Rc<RefCell<Evidence>>,
    dynamic_result: Rc<RefCell<Option<fixture::Startup>>>,
    dynamic_continuation: Option<G>,
    started: Instant,
    deadline: Instant,
    phase: Phase,
    waiting: Option<FrameWait>,
    boundary_started: Instant,
    frames_before_loss: usize,
    hidden: bool,
    diagnostics: bool,
    frame_snapshots: Vec<(u64, script::Observation)>,
    completed_snapshot: Option<script::Observation>,
    active_snapshot: Option<script::Observation>,
    original_child: Option<fret_runtime::entity::EntityId>,
}

fn poll_gpu(context: &WgpuContext) -> Result<()> {
    match catch_unwind(AssertUnwindSafe(|| {
        context.device.poll(wgpu::PollType::Poll)
    })) {
        Ok(result) => result
            .map(|_| ())
            .context("lifecycle GPU completion polling failed"),
        Err(payload) => {
            // Preserve failure evidence even if a backend panic payload has a panicking Drop.
            std::mem::forget(payload);
            anyhow::bail!("lifecycle GPU completion polling panicked");
        }
    }
}

fn attributes(side: usize, hidden: bool) -> WindowAttributes {
    WindowAttributes::default()
        .with_title(if side == 0 {
            "Fret lifecycle A"
        } else {
            "Fret lifecycle B"
        })
        .with_visible(!hidden)
        .with_surface_size(LogicalSize::new(320.0, 240.0))
}

fn publish(
    lifecycle: &mut Lifecycle,
    id: AppWindowId,
    side: usize,
    signals: Rc<fixture::Signals>,
    bounds: Rect,
) -> Publication {
    let value = fixture::publish(lifecycle, id, side, signals, bounds);
    let disposition = match &value {
        fret_runtime::lifecycle::LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            NativeInitialWindowPublicationDisposition::Committed {
                windows: windows.clone(),
            }
        }
        fret_runtime::lifecycle::LifecycleInitialWindowStaticOpenOutcome::Rejected { .. } => {
            NativeInitialWindowPublicationDisposition::Rejected
        }
        fret_runtime::lifecycle::LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
            windows,
            ..
        } => NativeInitialWindowPublicationDisposition::RecoveryRequired {
            windows: windows.clone(),
        },
    };
    NativeInitialWindowPublication { disposition, value }
}

impl<F, G> Probe<F, G>
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
    G: FnOnce(&mut Lifecycle, &NativeInitialWindowTarget) -> Publication,
{
    fn binding(&self, side: usize) -> Result<NativeWindowBinding> {
        self.owner
            .binding_for_application(self.ids[side])
            .context("missing exact native binding")
    }

    fn record_boundary(&self, label: &str, started: Instant, detail: Value) {
        self.evidence.borrow_mut().steps.push(json!({
            "label":label, "admitted_at_us":micros(started.duration_since(self.started)),
            "completed_at_us":micros(self.started.elapsed()), "elapsed_us":micros(started.elapsed()),
            "outcome":"completed", "detail":detail,
        }));
    }

    fn request_frame(
        &mut self,
        side: usize,
        label: String,
        click: Option<(f32, f32)>,
        phase: SamplePhase,
    ) -> Result<()> {
        ensure!(
            self.waiting.is_none(),
            "another scripted frame is outstanding"
        );
        let binding = self.binding(side)?;
        let before = self.states[side].borrow().frames.len();
        let started = Instant::now();
        if let Some((x, y)) = click {
            for event in fixture::click(x, y) {
                ensure!(
                    self.owner
                        .application_mut()
                        .enqueue_window_event(binding, event),
                    "script input rejected"
                );
            }
        }
        self.states[side].borrow_mut().phase = phase;
        self.waiting = Some(FrameWait {
            side,
            before,
            label,
            started,
        });
        ensure!(
            self.owner.request_window_redraw(binding),
            "exact redraw request rejected"
        );
        Ok(())
    }

    fn poll_completions(&mut self) -> Result<()> {
        if let Some(context) = self.shared_context.borrow().as_ref()
            && context.device_loss_reason().is_none()
        {
            poll_gpu(context)?;
        }
        while let Ok(completion) = self.completions.try_recv() {
            let owners: Vec<_> = self
                .states
                .iter()
                .enumerate()
                .filter_map(|(side, state)| {
                    state
                        .borrow()
                        .frames
                        .iter()
                        .any(|frame| frame.frame_id == completion.frame_id)
                        .then_some(side)
                })
                .collect();
            ensure!(
                owners.len() == 1,
                "GPU completion must identify exactly one Window/frame"
            );
            self.states[owners[0]]
                .borrow_mut()
                .accept_completion(completion)?;
        }
        Ok(())
    }

    fn finish_frame(&mut self) -> Result<bool> {
        let Some(wait) = &self.waiting else {
            return Ok(true);
        };
        let state = self.states[wait.side].borrow();
        let Some(frame) = state.frames.get(wait.before) else {
            return Ok(false);
        };
        if frame.gpu_completion_observed_us.is_none() {
            return Ok(false);
        }
        ensure!(
            frame.scale_factor.is_finite()
                && frame.scale_factor > 0.0
                && f64::from(frame.physical_size.0) / frame.scale_factor >= 320.0
                && f64::from(frame.physical_size.1) / frame.scale_factor >= 240.0,
            "completed native frame does not contain the fixed 320x240 logical fixture"
        );
        ensure!(
            frame.flat_scene_ops.is_none() && frame.chunk_manifest_entries.is_some(),
            "native frame is not an authored manifest"
        );
        if self.diagnostics {
            ensure!(
                frame.ui_work.is_some() && frame.renderer_work.is_some(),
                "diagnostic frame lacks whole owner work"
            );
        }
        let frame_id = frame.frame_id;
        let observation = self
            .frame_snapshots
            .iter()
            .find(|(id, _)| *id == frame_id)
            .context("requested frame lacks its frozen behavior observation")?
            .1
            .clone();
        drop(state);
        if self.states.iter().any(|state| {
            let state = state.borrow();
            !state.frames.is_empty() && !state.all_frames_complete()
        }) {
            return Ok(false);
        }
        let wait = self.waiting.take().expect("completed script frame");
        self.record_boundary(
            &wait.label,
            wait.started,
            json!({"side":wait.side,"frame_id":frame_id}),
        );
        self.evidence.borrow_mut().script_frames += 1;
        if let Some(child) = self.original_child {
            ensure!(
                observation.child_id == Some(child) && observation.child_drops == 0,
                "requested frame replaced or dropped the original child"
            );
        }
        self.completed_snapshot = Some(observation);
        Ok(true)
    }

    fn advance(&mut self, event_loop: &dyn ActiveEventLoop) -> Result<()> {
        if Instant::now() >= self.deadline {
            self.evidence.borrow_mut().timed_out = true;
            anyhow::bail!("lifecycle script timed out in {:?}", self.phase);
        }
        for state in &self.states {
            if let Some(failure) = &state.borrow().failure {
                anyhow::bail!("{failure}");
            }
        }
        self.poll_completions()?;
        if self.phase == Phase::AwaitRecovery {
            if self.owner.application().recovery_requested() {
                ensure!(
                    self.states
                        .iter()
                        .map(|state| state.borrow().frames.len())
                        .sum::<usize>()
                        == self.frames_before_loss,
                    "ordinary rendering continued after reported loss"
                );
                let binding = self.binding(0)?;
                let pending = self
                    .owner
                    .application()
                    .pending_window_input_count(binding)
                    .context("lost Window pending-input observation missing")?;
                ensure!(pending >= 2, "known-loss frame consumed scripted input");
                let mut evidence = self.evidence.borrow_mut();
                evidence.loss_fenced = true;
                evidence.post_loss_pending_input = Some(pending);
                drop(evidence);
                self.record_boundary(
                    "reported_loss_admission",
                    self.boundary_started,
                    json!({"pending_input":pending,"post_loss_frames":0}),
                );
                event_loop.exit();
            }
            return self.wake(event_loop);
        }
        ensure!(
            !self.owner.application().recovery_requested(),
            "unexpected recovery in {:?}",
            self.phase
        );
        if !self.finish_frame()? {
            return self.wake(event_loop);
        }
        match self.phase {
            Phase::InitialA => {
                self.phase = Phase::SetupA;
                self.request_frame(0, "setup_A".into(), Some((20.0, 60.0)), SamplePhase::Setup)?;
            }
            Phase::SetupA => {
                let observation = self
                    .completed_snapshot
                    .as_ref()
                    .context("A setup observation missing")?;
                ensure!(observation.snapshots[0].initialized, "A setup failed");
                self.original_child = Some(
                    observation
                        .child_id
                        .context("A setup did not create the original child")?,
                );
                ensure!(
                    self.states[0].borrow().all_frames_complete(),
                    "A work must complete before B is requested"
                );
                self.boundary_started = Instant::now();
                self.owner
                    .application_mut()
                    .queue_window_open(NativeLifecycleInitialWindow::new(
                        self.ids[1],
                        attributes(1, self.hidden),
                    ))
                    .map_err(|_| anyhow::anyhow!("dynamic B native request rejected"))?;
                self.phase = Phase::OpenB;
            }
            Phase::OpenB => {
                if let Some(binding) = self.owner.binding_for_application(self.ids[1])
                    && let Some(publication) = self
                        .owner
                        .application_mut()
                        .publish_queued_window(binding, &mut self.dynamic_continuation)
                        .map_err(|failure| anyhow::anyhow!("dynamic publication: {failure:?}"))?
                {
                    let committed = matches!(&publication.disposition,NativeInitialWindowPublicationDisposition::Committed {windows} if windows.len()==1);
                    *self.dynamic_result.borrow_mut() = Some(publication.value);
                    ensure!(committed, "dynamic B publication did not commit");
                    self.record_boundary("dynamic_B_open_and_publication",self.boundary_started,json!({"native_generation":binding.generation().value(),"bounds":"observed per frame"}));
                    self.phase = Phase::InitialB;
                    self.waiting = Some(FrameWait {
                        side: 1,
                        before: 0,
                        label: "startup_B".into(),
                        started: self.boundary_started,
                    });
                }
            }
            Phase::InitialB => {
                self.phase = Phase::SetupB;
                self.request_frame(1, "setup_B".into(), Some((20.0, 60.0)), SamplePhase::Setup)?;
            }
            Phase::SetupB => {
                let observation = self
                    .completed_snapshot
                    .as_ref()
                    .context("B setup observation missing")?;
                ensure!(
                    observation.child_id == self.original_child,
                    "B setup replaced the original child"
                );
                script::validate_setup_observation(observation)?;
                self.phase = Phase::Active(0);
                self.request_action(0)?;
            }
            Phase::Active(action) => {
                self.active_snapshot = self.completed_snapshot.clone();
                self.phase = Phase::Sibling(action);
                let side = 1 - script::INPUTS[action % 8].1;
                self.request_frame(
                    side,
                    format!("request_{}_sibling", action + 1),
                    None,
                    SamplePhase::Measured,
                )?;
            }
            Phase::Sibling(action) => {
                let child = self
                    .original_child
                    .context("original shared Entity missing")?;
                let mut pair = self
                    .completed_snapshot
                    .clone()
                    .context("sibling frame observation missing")?;
                let active = self
                    .active_snapshot
                    .take()
                    .context("active frame observation missing")?;
                let side = script::INPUTS[action % 8].1;
                pair.snapshots[side] = active.snapshots[side].clone();
                ensure!(
                    active.local_drops == [0, 0],
                    "active frame lost a Local before close"
                );
                script::validate_pair_observation(action, &pair, child)?;
                if action < 15 {
                    self.phase = Phase::Active(action + 1);
                    self.request_action(action + 1)?;
                } else {
                    self.phase = Phase::CloseB;
                    self.boundary_started = Instant::now();
                    let binding = self.binding(1)?;
                    self.owner.window_event(
                        event_loop,
                        binding.native(),
                        WindowEvent::CloseRequested,
                    );
                }
            }
            Phase::CloseB => {
                if self.owner.binding_for_application(self.ids[1]).is_none() {
                    ensure!(
                        self.states[1].borrow().releases_acknowledged == 1,
                        "B closed without exact release acknowledgement"
                    );
                    ensure!(
                        self.owner.window_count() == 1,
                        "B native target did not leave exactly A"
                    );
                    self.record_boundary(
                        "close_B",
                        self.boundary_started,
                        json!({"release_acknowledged":1,"remaining_native_windows":1}),
                    );
                    self.phase = Phase::AfterClose;
                    self.request_frame(
                        0,
                        "A_after_B_close".into(),
                        Some((20.0, 140.0)),
                        SamplePhase::Close,
                    )?;
                }
            }
            Phase::AfterClose => {
                let child = self
                    .original_child
                    .context("original shared Entity missing after close")?;
                script::validate_after_close_observation(
                    self.completed_snapshot
                        .as_ref()
                        .context("post-close observation missing")?,
                    child,
                )?;
                ensure!(
                    self.states
                        .iter()
                        .all(|state| state.borrow().all_frames_complete()),
                    "destroy requires all submitted work complete"
                );
                let binding = self.binding(0)?;
                let window = self
                    .owner
                    .application()
                    .lifecycle_window(self.ids[0])
                    .context("A Window missing")?;
                let publication = self
                    .owner
                    .application()
                    .lifecycle()
                    .current_window_publication(window)
                    .context("A current publication missing")?;
                self.evidence.borrow_mut().loss_coordinate = Some((window.scope(), publication));
                self.frames_before_loss = self
                    .states
                    .iter()
                    .map(|state| state.borrow().frames.len())
                    .sum();
                self.boundary_started = Instant::now();
                ensure!(
                    self.owner.application().pending_window_input_count(binding) == Some(0),
                    "unaccounted input before destructive phase"
                );
                // This destructive phase is excluded from steady percentiles. Observe the actual
                // callback before yielding to another native redraw, which could fence first.
                let context = self
                    .shared_context
                    .borrow()
                    .as_ref()
                    .context("shared Device missing")?
                    .clone();
                context.device.destroy();
                while context.device_loss_reason().is_none() {
                    ensure!(
                        self.boundary_started.elapsed() < Duration::from_secs(5),
                        "Destroyed callback deadline exceeded"
                    );
                    poll_gpu(&context).context("Destroyed callback polling failed")?;
                    if context.device_loss_reason().is_none() {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                ensure!(
                    context.device_loss_reason() == Some(wgpu::DeviceLostReason::Destroyed),
                    "unexpected actual device-loss reason"
                );
                for event in fixture::click(20.0, 60.0) {
                    ensure!(
                        self.owner
                            .application_mut()
                            .enqueue_window_event(binding, event),
                        "post-loss input could not be queued before admission"
                    );
                }
                self.phase = Phase::AwaitRecovery;
                ensure!(
                    self.owner.request_window_redraw(binding),
                    "loss-admission redraw rejected"
                );
            }
            Phase::AwaitRecovery => unreachable!(),
        }
        ensure!(
            !event_loop.exiting(),
            "native loop exited before destructive recovery phase {:?}",
            self.phase
        );
        self.wake(event_loop)
    }

    fn request_action(&mut self, action: usize) -> Result<()> {
        let (label, side, x, y) = script::INPUTS[action % 8];
        self.request_frame(
            side,
            format!("request_{}_{}", action + 1, label),
            Some((x, y)),
            SamplePhase::Measured,
        )
    }

    fn wake(&self, event_loop: &dyn ActiveEventLoop) -> Result<()> {
        if !event_loop.exiting() {
            let wake = (Instant::now() + Duration::from_millis(1)).min(self.deadline);
            match event_loop.control_flow() {
                ControlFlow::Poll => {}
                ControlFlow::WaitUntil(existing) if existing <= wake => {}
                _ => event_loop.set_control_flow(ControlFlow::WaitUntil(wake)),
            }
        }
        Ok(())
    }

    fn finish(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Err(error) = self.advance(event_loop) {
            let mut evidence = self.evidence.borrow_mut();
            evidence.failure.get_or_insert_with(|| format!("{error:#}"));
            let status = if evidence.timed_out {
                "timed_out"
            } else {
                "failed"
            };
            let label = self
                .waiting
                .as_ref()
                .map_or_else(|| format!("{:?}", self.phase), |wait| wait.label.clone());
            evidence.steps.push(
                json!({"label":label,"outcome":status,"at_us":micros(self.started.elapsed())}),
            );
            event_loop.exit();
        }
    }
}

impl<F, G> ApplicationHandler for Probe<F, G>
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
    G: FnOnce(&mut Lifecycle, &NativeInitialWindowTarget) -> Publication,
{
    fn new_events(&mut self, e: &dyn ActiveEventLoop, cause: StartCause) {
        self.owner.new_events(e, cause);
        self.finish(e);
    }
    fn resumed(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.resumed(e);
        self.finish(e);
    }
    fn can_create_surfaces(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.can_create_surfaces(e);
        self.finish(e);
    }
    fn proxy_wake_up(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.proxy_wake_up(e);
        self.finish(e);
    }
    fn about_to_wait(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.about_to_wait(e);
        self.finish(e);
    }
    fn device_event(&mut self, e: &dyn ActiveEventLoop, id: Option<DeviceId>, event: DeviceEvent) {
        self.owner.device_event(e, id, event);
        self.finish(e);
    }
    fn suspended(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.suspended(e);
        self.finish(e);
    }
    fn destroy_surfaces(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.destroy_surfaces(e);
        self.finish(e);
    }
    fn memory_warning(&mut self, e: &dyn ActiveEventLoop) {
        self.owner.memory_warning(e);
        self.finish(e);
    }
    fn window_event(&mut self, e: &dyn ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let side = self.ids.iter().position(|application| {
            self.owner
                .binding_for_application(*application)
                .is_some_and(|b| b.native() == id)
        });
        let observation = side
            .filter(|_| matches!(event, WindowEvent::RedrawRequested))
            .map(|side| {
                (
                    side,
                    self.states[side].borrow().frames.len(),
                    Instant::now(),
                    self.signals.snapshot(side),
                )
            });
        self.owner.window_event(e, id, event);
        if let Some((side, before, started, counts_before)) = observation {
            let timings = self.owner.application().last_frame_timings();
            let costs = self.owner.application().last_ui_frame_costs();
            let mut state = self.states[side].borrow_mut();
            if state.frames.len() > before + 1 {
                self.evidence
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| "one redraw generated multiple ambiguous frames".into());
            }
            for (index, frame) in state.frames.iter_mut().enumerate().skip(before) {
                let requested = self
                    .waiting
                    .as_ref()
                    .is_some_and(|wait| wait.side == side && wait.before == index);
                frame.role = if requested {
                    if matches!(self.phase, Phase::InitialA | Phase::InitialB) {
                        FrameRole::Startup
                    } else {
                        FrameRole::Requested
                    }
                } else {
                    FrameRole::ExtraRedraw
                };
                frame.redraw_cpu_us = micros(started.elapsed());
                let after = self.signals.snapshot(side);
                frame.root_views_authored = after
                    .root_renders
                    .saturating_sub(counts_before.root_renders);
                frame.local_views_authored = after
                    .local_renders
                    .saturating_sub(counts_before.local_renders);
                frame.native_phases_us = timings.map(Into::into);
                frame.ui_work = costs
                    .filter(|costs| costs.frame_sequence == frame.frame_id)
                    .map(Into::into);
                let frozen = script::capture(&self.signals);
                self.evidence.borrow_mut().observations.push(json!({"side":side,"frame_id":frame.frame_id,"script_frame":requested,"phase":format!("{:?}",self.phase),"snapshots":frozen.snapshots,"child_entity":format!("{:?}",frozen.child_id),"child_drops":frozen.child_drops,"local_drops":frozen.local_drops}));
                self.frame_snapshots.push((frame.frame_id, frozen));
            }
        }
        self.finish(e);
    }
}

pub(crate) fn run(args: Args) -> Result<()> {
    let output = args
        .output
        .as_ref()
        .map(|path| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .with_context(|| format!("cannot create {}", path.display()))
        })
        .transpose()?;
    let started = Instant::now();
    let evidence = Rc::new(RefCell::new(Evidence::default()));
    let states: [_; 2] = std::array::from_fn(|_| Rc::new(RefCell::new(ProbeState::default())));
    let signals = Rc::new(fixture::Signals::default());
    let context = Rc::new(RefCell::new(None));
    let dynamic_result = Rc::new(RefCell::new(None));
    let (sender, receiver) = mpsc::channel();
    let ids = [0x26_8101, 0x26_8102].map(|raw| AppWindowId::from(KeyData::from_ffi(raw)));
    let mut bootstrap = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new());
    ensure!(
        matches!(
            bootstrap
                .install_application_resources_and_extensions(fixture::app_resources(), Vec::new()),
            LifecycleApplicationStartupOutcome::Installed { change: None }
        ),
        "lifecycle App Resource install rejected"
    );
    let lifecycle = bootstrap
        .attach_ui()
        .map_err(|_| anyhow::anyhow!("native UI authority unavailable"))?;
    let backend = LifecycleBootstrap::new(
        states.clone(),
        sender,
        args.diagnostics,
        Rc::clone(&context),
    );
    let initial_signals = Rc::clone(&signals);
    let (mut app, startup) = NativeLifecycleApplication::new(
        lifecycle,
        vec![NativeLifecycleInitialWindow::new(
            ids[0],
            attributes(0, args.hidden),
        )],
        backend,
        move |lifecycle, targets| publish(lifecycle, ids[0], 0, initial_signals, targets[0].bounds),
    )
    .map_err(|_| anyhow::anyhow!("native lifecycle constructor rejected"))?;
    app.set_frame_timings_enabled(args.diagnostics);
    let dynamic_signals = Rc::clone(&signals);
    let dynamic_continuation = Some(
        move |lifecycle: &mut Lifecycle, target: &NativeInitialWindowTarget| {
            publish(lifecycle, ids[1], 1, dynamic_signals, target.bounds)
        },
    );
    let probe = Probe {
        owner: NativeEventLoopOwner::new(app),
        ids,
        states: states.clone(),
        signals: Rc::clone(&signals),
        shared_context: Rc::clone(&context),
        completions: receiver,
        evidence: Rc::clone(&evidence),
        dynamic_result: Rc::clone(&dynamic_result),
        dynamic_continuation,
        started,
        deadline: started + Duration::from_secs(args.timeout_secs),
        phase: Phase::InitialA,
        waiting: Some(FrameWait {
            side: 0,
            before: 0,
            label: "startup_A".into(),
            started,
        }),
        boundary_started: started,
        frames_before_loss: 0,
        hidden: args.hidden,
        diagnostics: args.diagnostics,
        frame_snapshots: Vec::new(),
        completed_snapshot: None,
        active_snapshot: None,
        original_child: None,
    };
    let result = EventLoop::new()
        .context("lifecycle script requires a native display")
        .and_then(|loop_owner| loop_owner.run_app(probe).map_err(Into::into));
    let native_returned_us = micros(started.elapsed());
    let initial_result = startup.take();
    let mut handoff = None;
    let mut returned_owner = false;
    if let Some(owner) = startup.take_owner() {
        returned_owner = true;
        match owner.into_lifecycle() {
            Ok(lifecycle) => {
                if evidence.borrow().loss_fenced {
                    let recovery_started = Instant::now();
                    match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
                        LifecycleRecoveryBegin::Coordinating(mut recovery) => {
                            for _ in 0..64 {
                                if let RecoveryPoll::Outcome(outcome) = recovery.poll() {
                                    if let Ok(NativeRecoveryHandoff::RetainedAtProcessBoundary {
                                        first_failure,
                                        shutdown,
                                        ..
                                    }) = into_native_recovery_handoff(*outcome)
                                    {
                                        let expected = evidence.borrow().loss_coordinate;
                                        let exact = matches!(&first_failure,RuntimeRestartReason::UiWindowExecutionFailed{window,publication,phase:UiWindowExecutionPhase::Dispatch,port_code:0x13_0f} if expected==Some((*window,*publication)));
                                        if exact {
                                            handoff = Some(
                                                json!({"kind":"RetainedAtProcessBoundary","first_failure":format!("{first_failure:?}"),"blocked_windows":shutdown.blocked_windows(),"leaked_unknown_targets":shutdown.leaked_unknown_targets(),"first_teardown_failure":format!("{:?}",shutdown.first_teardown_failure()),"elapsed_us":micros(recovery_started.elapsed())}),
                                            );
                                        }
                                    }
                                    break;
                                }
                            }
                        }
                        LifecycleRecoveryBegin::Continue(lifecycle) => {
                            std::mem::forget(lifecycle);
                        }
                    }
                } else {
                    std::mem::forget(lifecycle);
                }
            }
            Err(owner) => {
                std::mem::forget(owner);
            }
        }
    }
    let mut evidence = evidence.borrow_mut();
    if let Err(error) = &result {
        evidence.failure.get_or_insert_with(|| format!("{error:#}"));
    }
    let initial_completed = matches!(
        &initial_result,
        Some(fret_host_winit::NativeInitialWindowStartupOutcome::Completed {
            value: fret_runtime::lifecycle::LifecycleInitialWindowStaticOpenOutcome::Committed { windows }, ..
        }) if windows.len()==1 && windows[0].platform_window()==ids[0]
    );
    let success = result.is_ok()
        && evidence.failure.is_none()
        && evidence.loss_fenced
        && evidence.script_frames == 37
        && returned_owner
        && initial_completed
        && handoff.is_some()
        && matches!(&*dynamic_result.borrow(), Some(fret_runtime::lifecycle::LifecycleInitialWindowStaticOpenOutcome::Committed { windows }) if windows.len()==1 && windows[0].platform_window()==ids[1])
        && states
            .iter()
            .all(|state| state.borrow().surface_creations == 1)
        && states[0].borrow().releases_acknowledged == 0
        && states
            .iter()
            .all(|state| state.borrow().all_frames_complete())
        && states[1].borrow().releases_acknowledged == 1;
    let windows:Vec<_>=states.iter().enumerate().map(|(side,state)|{let state=state.borrow();json!({"side":side,"adapter":state.adapter,"font_environment":state.font_environment,"font_resolution":state.font_resolution,"surface_creations":state.surface_creations,"release_started":state.releases_started,"release_acknowledged":state.releases_acknowledged,"frames":state.frames})}).collect();
    let receipt = json!({"schema_version":script::RECEIPT_SCHEMA_VERSION,"workload_version":script::WORKLOAD_VERSION,"script_version":script::SCRIPT_VERSION,"kind":"vnext-native-lifecycle","success":success,"diagnostics":args.diagnostics,"heap_feature_compiled":cfg!(feature="heap-profile"),"rows_apply":false,"requested_rows_argument":args.rows,"logical_requests":16,"warmup_requests":0,"destructive_phase_outside_steady_percentiles":true,"expected_script_frames":37,"completed_script_frames":evidence.script_frames,"all_presented_frames":states.iter().map(|state|state.borrow().frames.len()).sum::<usize>(),"steps":evidence.steps,"frame_observations":evidence.observations,"windows":windows,"same_native_owner_returned":returned_owner,"initial_typed_result_committed":initial_completed,"heap_profile_requested":false,"heap_profile_active":false,"input_source":"portable injected Down/Up events through existing native lifecycle","initial_publication_cpu_us":null,"native_loop_returned_us":native_returned_us,"process_observed_us":micros(started.elapsed()),"recovery_handoff":handoff,"post_loss_pending_input":evidence.post_loss_pending_input,"signals":[signals.snapshot(0),signals.snapshot(1)],"local_drops":[signals.local_drops[0].get(),signals.local_drops[1].get()],"shared_child_drops":signals.child_drops.get(),"failure":evidence.failure,"timed_out":evidence.timed_out,"completion_clock":"host queue callback observation, not scanout","scope":"one complete bounded lifecycle integration; no release/5-pair/full-owner-memory verdict","physical_driver_reset":false,"supervisor_restart_executed":false,"replacement_child_first_frame":false,"full_memory_verdict":false,"performance_verdict":false});
    drop(evidence);
    if let Some(file) = output {
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, &receipt)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    } else {
        println!("{}", serde_json::to_string_pretty(&receipt)?);
    }
    ensure!(
        success,
        "native lifecycle script failed; preserve its receipt"
    );
    Ok(())
}
