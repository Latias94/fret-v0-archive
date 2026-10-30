use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use fret_core::{AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};
use fret_host_winit::{
    NativeEventLoopOwner, NativeLifecycleApplication, NativeLifecycleInitialWindow,
    NativeWindowSurfaceSizeRequestOutcome,
};
use fret_runtime::lifecycle::LifecycleWindowRequest;
use fret_runtime::resource::ScopeKey;
use serde_json::json;
use slotmap::KeyData;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{WindowAttributes, WindowId};

use crate::backend::ObservedBootstrap;
use crate::report::{GpuCompletion, INPUT_DEADLINE_US, InputKind, ProbeState, SamplePhase, micros};
use crate::workload::{Workbench, WorkloadSignals};
use crate::{Args, Scenario};

type Application = NativeLifecycleApplication<Workbench, ObservedBootstrap>;
const RESIZED_SIZE: (u32, u32) = (1000, 700);

fn poll_gpu(
    poll: impl FnOnce() -> std::result::Result<wgpu::PollStatus, wgpu::PollError>,
) -> Result<()> {
    match catch_unwind(AssertUnwindSafe(poll)) {
        Ok(result) => result.map(|_| ()).context("GPU completion polling failed"),
        Err(payload) => {
            // An external panic payload may panic again on Drop; this process exits after failure.
            std::mem::forget(payload);
            anyhow::bail!("GPU completion polling panicked");
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Journey {
    Initial,
    CreatePanel { input_id: u64 },
    Steady { sequence: u64, input_id: u64 },
    Resize { input_id: u64 },
    Close,
}

struct Probe {
    owner: NativeEventLoopOwner<Application>,
    application: AppWindowId,
    state: Rc<RefCell<ProbeState>>,
    signals: Rc<WorkloadSignals>,
    completions: Receiver<GpuCompletion>,
    phase: Journey,
    requests: u64,
    warmup: u64,
    scenario: Scenario,
    deadline: Instant,
}

impl Probe {
    fn begin_resize(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        metrics_before: u64,
    ) -> Result<()> {
        let binding = self
            .owner
            .binding_for_application(self.application)
            .context("resize has no current native binding")?;
        let input_id = {
            let mut state = self.state.borrow_mut();
            state.phase = SamplePhase::Resize;
            state.inputs.begin(
                SamplePhase::Resize,
                InputKind::Resize {
                    metrics_before,
                    expected_size: RESIZED_SIZE,
                },
                None,
                Instant::now(),
            )?
        };
        self.phase = Journey::Resize { input_id };
        if let NativeWindowSurfaceSizeRequestOutcome::AppliedImmediately { size } = self
            .owner
            .request_window_surface_size(binding, PhysicalSize::new(RESIZED_SIZE.0, RESIZED_SIZE.1))
            .map_err(|failure| anyhow::anyhow!("native resize rejected: {failure:?}"))?
        {
            self.owner.window_event(
                event_loop,
                binding.native(),
                WindowEvent::SurfaceResized(size),
            );
        }
        Ok(())
    }

    fn request_input(
        &mut self,
        phase: SamplePhase,
        kind: InputKind,
        revision: Option<u64>,
        events: impl IntoIterator<Item = PointerEvent>,
    ) -> Result<u64> {
        let binding = self
            .owner
            .binding_for_application(self.application)
            .context("scripted request has no current native binding")?;
        let id = {
            let mut state = self.state.borrow_mut();
            state.phase = phase;
            state.inputs.begin(phase, kind, revision, Instant::now())?
        };
        for event in events {
            ensure!(
                self.owner
                    .application_mut()
                    .enqueue_window_event(Event::Pointer(event)),
                "native lifecycle rejected a portable scripted event"
            );
        }
        ensure!(
            self.owner.request_window_redraw(binding),
            "redraw binding became stale"
        );
        Ok(id)
    }

    fn click(
        &mut self,
        y: f32,
        phase: SamplePhase,
        kind: InputKind,
        revision: Option<u64>,
    ) -> Result<u64> {
        let position = Point::new(Px(20.0), Px(y));
        let events = [
            PointerEvent::Down {
                pointer_id: PointerId(1),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_type: PointerType::Mouse,
            },
            PointerEvent::Up {
                pointer_id: PointerId(1),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_type: PointerType::Mouse,
            },
        ];
        self.request_input(phase, kind, revision, events)
    }

    fn request_steady(&mut self, sequence: u64) -> Result<u64> {
        let phase = if sequence <= self.warmup {
            SamplePhase::Warmup
        } else {
            SamplePhase::Measured
        };
        match self.scenario {
            Scenario::LocalEdit => self.click(60.0, phase, InputKind::LocalEdit, Some(sequence)),
            Scenario::AllDirty => self.click(
                20.0,
                phase,
                InputKind::AllDirty { revision: sequence },
                None,
            ),
            Scenario::UnchangedPresent => {
                self.request_input(phase, InputKind::PresentationRequest, None, [])
            }
            Scenario::PointerOnly => self.request_input(
                phase,
                InputKind::PointerMotion,
                None,
                [PointerEvent::Move {
                    pointer_id: PointerId(1),
                    position: Point::new(Px(20.0 + (sequence % 16) as f32), Px(100.0)),
                    buttons: Default::default(),
                    modifiers: Default::default(),
                    pointer_type: PointerType::Mouse,
                }],
            ),
        }
    }

    fn advance(&mut self, event_loop: &dyn ActiveEventLoop) -> Result<()> {
        if Instant::now() >= self.deadline {
            self.state.borrow_mut().timed_out = true;
            anyhow::bail!("probe timed out in {:?}", self.phase);
        }
        if let Some(failure) = self.state.borrow().failure.as_ref() {
            anyhow::bail!("{failure}");
        }
        ensure!(
            !self.owner.application().recovery_requested(),
            "native lifecycle requested recovery in {:?}",
            self.phase
        );
        let device = self.state.borrow().device.clone();
        if let Some(device) = device {
            poll_gpu(|| device.poll(wgpu::PollType::Poll))?;
        }
        while let Ok(completion) = self.completions.try_recv() {
            self.state.borrow_mut().accept_completion(completion)?;
        }
        let (complete, metrics_revision) = {
            let state = self.state.borrow();
            (
                state.all_frames_complete(),
                state
                    .frames
                    .last()
                    .map_or(0, |frame| frame.metrics_revision),
            )
        };
        if complete {
            match self.phase {
                Journey::Initial => {
                    let input_id =
                        self.click(20.0, SamplePhase::Setup, InputKind::CreatePanel, None)?;
                    self.phase = Journey::CreatePanel { input_id };
                }
                Journey::CreatePanel { input_id }
                    if self.state.borrow().inputs.is_complete(input_id) =>
                {
                    ensure!(
                        self.signals.panel_created.get(),
                        "setup click did not create a child Entity"
                    );
                    let input_id = self.request_steady(1)?;
                    self.phase = Journey::Steady {
                        sequence: 1,
                        input_id,
                    };
                }
                Journey::Steady { sequence, input_id }
                    if self.state.borrow().inputs.is_complete(input_id) =>
                {
                    let expected_updates = if self.scenario == Scenario::LocalEdit {
                        sequence
                    } else {
                        0
                    };
                    ensure!(
                        self.signals.local_updates.get() == expected_updates,
                        "steady request {sequence} has unexpected local Entity revision"
                    );
                    let expected_scene = if self.scenario == Scenario::AllDirty {
                        sequence
                    } else {
                        0
                    };
                    ensure!(
                        self.signals.scene_updates.get() == expected_scene,
                        "steady request {sequence} has unexpected whole-scene revision"
                    );
                    if sequence < self.requests {
                        let sequence = sequence + 1;
                        let input_id = self.request_steady(sequence)?;
                        self.phase = Journey::Steady { sequence, input_id };
                    } else {
                        self.begin_resize(event_loop, metrics_revision)?;
                    }
                }
                Journey::Resize { input_id }
                    if self.state.borrow().inputs.is_complete(input_id) =>
                {
                    let binding = self
                        .owner
                        .binding_for_application(self.application)
                        .context("close has no current native binding")?;
                    self.phase = Journey::Close;
                    self.state.borrow_mut().phase = SamplePhase::Close;
                    self.owner.window_event(
                        event_loop,
                        binding.native(),
                        WindowEvent::CloseRequested,
                    );
                }
                _ => {}
            }
        }
        if matches!(self.phase, Journey::Close)
            && self.state.borrow_mut().complete_close(
                self.owner.application().recovery_requested(),
                self.owner.window_count(),
            )?
        {
            event_loop.exit();
        }
        if event_loop.exiting() {
            ensure!(
                self.state.borrow().completed,
                "event loop exited before completing {:?}",
                self.phase
            );
            return Ok(());
        }
        // Polling makes the callback observation bound explicit; this is not a GPU timestamp.
        let wake = Instant::now() + Duration::from_millis(1);
        match event_loop.control_flow() {
            ControlFlow::Poll => {}
            ControlFlow::WaitUntil(existing) if existing <= wake => {}
            _ => event_loop.set_control_flow(ControlFlow::WaitUntil(wake.min(self.deadline))),
        }
        Ok(())
    }

    fn finish_callback(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Err(failure) = self.advance(event_loop) {
            self.state
                .borrow_mut()
                .failure
                .get_or_insert_with(|| format!("{failure:#}"));
            event_loop.exit();
        }
    }
}

impl ApplicationHandler for Probe {
    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        self.owner.new_events(event_loop, cause);
        self.finish_callback(event_loop);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.resumed(event_loop);
        self.finish_callback(event_loop);
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.can_create_surfaces(event_loop);
        self.finish_callback(event_loop);
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.proxy_wake_up(event_loop);
        self.finish_callback(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window: WindowId,
        event: WindowEvent,
    ) {
        let observation = matches!(event, WindowEvent::RedrawRequested).then(|| {
            (
                Instant::now(),
                self.state.borrow().frames.len(),
                self.signals.root_renders.get(),
                self.signals.local_renders.get(),
            )
        });
        self.owner.window_event(event_loop, window, event);
        if let Some((started, before, roots_before, locals_before)) = observation {
            let elapsed = micros(started.elapsed());
            let timings = self.owner.application().last_frame_timings();
            let ui_costs = self.owner.application().last_ui_frame_costs();
            for frame in &mut self.state.borrow_mut().frames[before..] {
                frame.redraw_cpu_us = elapsed;
                frame.root_views_authored = self.signals.root_renders.get() - roots_before;
                frame.local_views_authored = self.signals.local_renders.get() - locals_before;
                frame.scene_revision = self.signals.scene_updates.get();
                frame.native_phases_us = timings.map(Into::into);
                frame.ui_work = ui_costs
                    .filter(|costs| costs.frame_sequence == frame.frame_id)
                    .map(Into::into);
            }
        }
        self.finish_callback(event_loop);
    }

    fn device_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        device: Option<DeviceId>,
        event: DeviceEvent,
    ) {
        self.owner.device_event(event_loop, device, event);
        self.finish_callback(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.about_to_wait(event_loop);
        self.finish_callback(event_loop);
    }

    fn suspended(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.suspended(event_loop);
        self.finish_callback(event_loop);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.destroy_surfaces(event_loop);
        self.finish_callback(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.owner.memory_warning(event_loop);
        self.finish_callback(event_loop);
    }
}

pub(crate) fn run(args: Args) -> Result<()> {
    let mut output = args
        .output
        .as_ref()
        .map(|path| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .with_context(|| format!("cannot create evidence file {}", path.display()))
        })
        .transpose()?;
    let state = Rc::new(RefCell::new(ProbeState::default()));
    let signals = Rc::new(WorkloadSignals::default());
    let (sender, receiver) = mpsc::channel();
    let application = AppWindowId::from(KeyData::from_ffi(0x26_0001));
    let initial = NativeLifecycleInitialWindow::new(
        LifecycleWindowRequest::new(
            application,
            ScopeKey::from_u128(0x26_0001),
            "Fret vNext GPU probe",
            None,
        ),
        Workbench {
            rows: args.rows,
            signals: Rc::clone(&signals),
            panel: None,
            scene_revision: 0,
        },
    )
    .with_window_attributes(
        WindowAttributes::default()
            .with_title("Fret vNext GPU probe")
            .with_visible(!args.hidden)
            .with_surface_size(PhysicalSize::new(960, 640)),
    );
    let bootstrap = ObservedBootstrap {
        state: Rc::clone(&state),
        completions: sender,
        diagnostics: args.diagnostics,
    };
    let mut app = NativeLifecycleApplication::new(initial, bootstrap)
        .map_err(|failure| anyhow::anyhow!("native lifecycle startup rejected: {failure:?}"))?;
    app.set_frame_timings_enabled(args.diagnostics);
    let deadline = Instant::now() + Duration::from_secs(args.timeout_secs);
    let probe = Probe {
        owner: NativeEventLoopOwner::new(app),
        application,
        state: Rc::clone(&state),
        signals: Rc::clone(&signals),
        completions: receiver,
        phase: Journey::Initial,
        requests: u64::from(args.warmup) + u64::from(args.frames),
        warmup: u64::from(args.warmup),
        scenario: args.scenario,
        deadline,
    };
    let event_result = EventLoop::new()
        .context("actual GPU probe requires a native display")?
        .run_app(probe);
    if args.diagnostics {
        let mut state = state.borrow_mut();
        if state
            .frames
            .iter()
            .any(|frame| frame.ui_work.is_none() || frame.renderer_work.is_none())
        {
            state.failure.get_or_insert_with(|| {
                "a presented diagnostic frame is missing owner observations".to_string()
            });
        }
    }
    {
        let mut state = state.borrow_mut();
        let timed_out = state.timed_out;
        state.inputs.finalize_unfinished(timed_out);
    }
    let state = state.borrow();
    let input_counts = state.inputs.counts(None);
    let warmup_counts = state.inputs.counts(Some(SamplePhase::Warmup));
    let measured_counts = state.inputs.counts(Some(SamplePhase::Measured));
    let success = event_result.is_ok()
        && state.failure.is_none()
        && state.completed
        && state.surface_creations == 1
        && state.releases_started == 1
        && state.releases_acknowledged == 1
        && state.all_frames_complete()
        && input_counts.admitted == input_counts.completed
        && warmup_counts.completed == args.warmup as usize
        && measured_counts.completed == args.frames as usize;
    let receipt = json!({
        "schema_version": 3, "kind": "vnext-real-gpu-probe", "success": success,
        "workload_version": 2,
        "scope": "U26 integration receipt; not a frozen baseline or U29 performance verdict",
        "adapter": state.adapter, "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "mounted_rows": args.rows, "warmup_requests": args.warmup,
        "measured_requests": args.frames, "scenario": args.scenario, "diagnostics": args.diagnostics,
        "visible": !args.hidden,
        "input_source": "scripted portable pointer events and explicit redraw/resize requests; no physical input timing",
        "input_clock": "host admission before enqueue/request; request IDs include unchanged-present and resize requests",
        "input_policy": "one scripted request at a time, await its completed frame; no coalescing",
        "input_deadline_us": INPUT_DEADLINE_US,
        "deadline_comparison": "completed input-to-GPU observation in integer microseconds > input_deadline_us",
        "input_counts": input_counts, "warmup_input_counts": warmup_counts,
        "measured_input_counts": measured_counts, "inputs": state.inputs.records,
        "completion_clock": "host observation of queue.on_submitted_work_done; includes polling delay",
        "present_clock": "host submit/present call return; not physical scanout acknowledgement",
        "surface_creations": state.surface_creations, "metrics_updates": state.metrics_updates,
        "releases_started": state.releases_started, "releases_acknowledged": state.releases_acknowledged,
        "local_updates": signals.local_updates.get(), "presented_frames": state.frames.len(),
        "scene_updates": signals.scene_updates.get(),
        "root_views_authored": signals.root_renders.get(),
        "local_views_authored": signals.local_renders.get(),
        "failure": state.failure, "timed_out": state.timed_out,
        "event_loop_error": event_result.err().map(|error| error.to_string()),
        "frames": state.frames,
    });
    let mut stdout = std::io::stdout().lock();
    let destination: &mut dyn Write = if let Some(output) = &mut output {
        output
    } else {
        &mut stdout
    };
    let mut writer = BufWriter::new(destination);
    serde_json::to_writer_pretty(&mut writer, &receipt)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    ensure!(
        success,
        "actual GPU probe failed; inspect its evidence receipt"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_poll_panic_becomes_a_recordable_failure_without_dropping_its_payload() {
        struct PanickingDrop;
        impl Drop for PanickingDrop {
            fn drop(&mut self) {
                panic!("panic payload Drop must not run");
            }
        }

        let error = poll_gpu(|| panic!("GPU polling failure"))
            .expect_err("a polling panic must become a probe failure");
        assert!(
            error
                .to_string()
                .contains("GPU completion polling panicked")
        );
        assert!(poll_gpu(|| std::panic::panic_any(PanickingDrop)).is_err());
        assert!(poll_gpu(|| Ok(wgpu::PollStatus::Poll)).is_ok());
        let error = poll_gpu(|| Err(wgpu::PollError::Timeout)).unwrap_err();
        assert!(error.to_string().contains("GPU completion polling failed"));
    }
}
