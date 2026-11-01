use std::cell::RefCell;
use std::fs::OpenOptions;
#[cfg(feature = "heap-profile")]
use std::fs::{self, File};
#[cfg(feature = "heap-profile")]
use std::io::BufReader;
use std::io::{BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(feature = "heap-profile")]
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use fret_core::{AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};
use fret_host_winit::{
    NativeEventLoopOwner, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowTarget,
    NativeLifecycleApplication, NativeLifecycleInitialWindow, NativeLifecyclePort,
    NativeWindowSurfaceSizeRequestOutcome,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleApplicationStartupOutcome,
    LifecycleInitialApplicationResources, LifecycleInitialWindowRequest,
    LifecycleInitialWindowStaticBatchOpenOutcome, LifecycleInitialWindowStaticOpenOutcome,
    LifecyclePortError, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::publication::InitialWindowUiBatchMember;
use serde_json::json;
use slotmap::KeyData;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{WindowAttributes, WindowId};

use crate::backend::{ObservedBackend, ObservedBootstrap};
use crate::report::{
    GpuCompletion, HeapDelta, HeapSnapshot, INPUT_DEADLINE_US, InputKind, ProbeState,
    RedrawHeapSample, SamplePhase, ScrollSnapshot, TypingSnapshot, micros,
};
use crate::workload::{Workbench, WorkloadSignals};
use crate::{Args, Scenario};

type PreparedLifecycle = ApplicationLifecycle<NativeLifecyclePort<ObservedBackend>>;
type ProbeStartup = LifecycleInitialWindowStaticBatchOpenOutcome<
    LifecycleInitialWindowRequest<Workbench>,
    LifecyclePortError,
>;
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
    TextFocus { input_id: u64 },
    VirtualSetup { redraws: u8, after_frame_id: u64 },
    Steady { sequence: u64, input_id: u64 },
    Resize { input_id: u64 },
    Close,
}

impl Journey {
    fn waits_for_virtual_setup_frame(self, latest_frame_id: Option<u64>) -> bool {
        matches!(self, Self::VirtualSetup { after_frame_id, .. }
            if latest_frame_id.is_none_or(|frame| frame <= after_frame_id))
    }
}

struct Probe<F>
where
    F: FnOnce(
        &mut PreparedLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<ProbeStartup>,
{
    owner: NativeEventLoopOwner<NativeLifecycleApplication<ObservedBootstrap, F, ProbeStartup>>,
    application: AppWindowId,
    state: Rc<RefCell<ProbeState>>,
    signals: Rc<WorkloadSignals>,
    completions: Receiver<GpuCompletion>,
    phase: Journey,
    requests: u64,
    warmup: u64,
    scenario: Scenario,
    deadline: Instant,
    heap_profile_active: bool,
    exact_observer: crate::exact_mounted::Observer,
    diagnostics: bool,
}

#[cfg(feature = "heap-profile")]
fn heap_snapshot(active: bool) -> Option<HeapSnapshot> {
    active.then(|| HeapSnapshot::from_stats(dhat::HeapStats::get()))
}

#[cfg(not(feature = "heap-profile"))]
fn heap_snapshot(_active: bool) -> Option<HeapSnapshot> {
    None
}

#[cfg(feature = "heap-profile")]
fn reserve_heap_profile(path: &Path) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("cannot reserve heap profile file {}", path.display()))?;
    // DHAT replaces only this process's empty reservation when its Profiler is dropped.
    Ok(())
}

#[cfg(feature = "heap-profile")]
fn profile_file_status(path: &Path) -> (bool, bool) {
    let non_empty = fs::metadata(path).is_ok_and(|metadata| metadata.len() > 0);
    let valid_json = non_empty
        && File::open(path)
            .ok()
            .and_then(|file| {
                serde_json::from_reader::<_, serde_json::Value>(BufReader::new(file)).ok()
            })
            .is_some_and(|profile| {
                profile["dhatFileVersion"] == 2 && profile["mode"] == "rust-heap"
            });
    (non_empty, valid_json)
}

impl<F> Probe<F>
where
    F: FnOnce(
        &mut PreparedLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<ProbeStartup>,
{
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
        events: impl IntoIterator<Item = Event>,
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
                    .enqueue_window_event(binding, event),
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
        self.request_input(phase, kind, revision, events.map(Event::Pointer))
    }

    fn request_steady(&mut self, sequence: u64, event_loop: &dyn ActiveEventLoop) -> Result<u64> {
        let phase = if sequence <= self.warmup {
            SamplePhase::Warmup
        } else {
            SamplePhase::Measured
        };
        match self.scenario {
            Scenario::VirtualResults => {
                let logical_rows = self
                    .signals
                    .virtual_results
                    .as_ref()
                    .context("virtual-results has no owner")?
                    .logical_rows;
                let request = crate::virtual_results::request(sequence, logical_rows)?;
                self.request_input(
                    phase,
                    InputKind::VirtualResults {
                        step: request.step,
                        logical_rows,
                        expected_offset_y: request.expected_offset_y,
                        expected_panel_updates: request.expected_panel_updates,
                    },
                    None,
                    request.events,
                )
            }
            Scenario::UnrelatedImage => {
                let request = crate::unrelated_image::request(sequence)?;
                let control = Rc::clone(
                    self.signals
                        .unrelated_image
                        .as_ref()
                        .context("image scenario has no command carrier")?,
                );
                let diagnostics = control.borrow().diagnostics;
                let bytes = u64::try_from(request.bytes.len())?;
                let input_id = self.request_input(
                    phase,
                    InputKind::UnrelatedImage {
                        step: request.step,
                        sequence,
                        expected_size: request.size,
                        expected_source_bytes: bytes,
                        expected_upload_bytes: bytes,
                        diagnostics,
                    },
                    None,
                    [],
                )?;
                control.borrow_mut().queue(input_id, sequence, request)?;
                Ok(input_id)
            }
            Scenario::GlobalChange => {
                let request = crate::global_change::request(sequence)?;
                match request.input {
                    crate::global_change::Input::ThemeClick => self.click(
                        60.0,
                        phase,
                        InputKind::GlobalChange {
                            step: request.step,
                            expected: request.expected,
                            metrics_before: None,
                            expected_size: request.expected_size,
                        },
                        None,
                    ),
                    crate::global_change::Input::Resize(size) => {
                        let binding = self
                            .owner
                            .binding_for_application(self.application)
                            .context("global resize has no native binding")?;
                        let input_id = {
                            let mut state = self.state.borrow_mut();
                            let before = state
                                .frames
                                .last()
                                .context("global resize has no presented metrics")?
                                .metrics_revision;
                            state.phase = phase;
                            state.inputs.begin(
                                phase,
                                InputKind::GlobalChange {
                                    step: request.step,
                                    expected: request.expected,
                                    metrics_before: Some(before),
                                    expected_size: request.expected_size,
                                },
                                None,
                                Instant::now(),
                            )?
                        };
                        if let NativeWindowSurfaceSizeRequestOutcome::AppliedImmediately { size } =
                            self.owner
                                .request_window_surface_size(
                                    binding,
                                    PhysicalSize::new(size.0, size.1),
                                )
                                .map_err(|failure| {
                                    anyhow::anyhow!("global resize rejected: {failure:?}")
                                })?
                        {
                            self.owner.window_event(
                                event_loop,
                                binding.native(),
                                WindowEvent::SurfaceResized(size),
                            );
                        }
                        ensure!(
                            self.owner.request_window_redraw(binding),
                            "global resize redraw binding became stale"
                        );
                        Ok(input_id)
                    }
                }
            }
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
            Scenario::TypingIme => {
                let request = crate::typing::request(sequence)?;
                self.request_input(
                    phase,
                    InputKind::TypingIme {
                        step: request.step,
                        expected: request.expected,
                    },
                    None,
                    request.events,
                )
            }
            Scenario::NestedOverlay => {
                let request = crate::overlay::request(sequence)?;
                self.request_input(
                    phase,
                    InputKind::NestedOverlay {
                        step: request.step,
                        expected: request.expected,
                    },
                    None,
                    request.events,
                )
            }
            Scenario::ScrollResults => {
                let handle = self
                    .signals
                    .results_scroll
                    .as_ref()
                    .context("scroll-results has no viewport handle")?;
                let before = ScrollSnapshot::capture(handle);
                ensure!(
                    before.is_scrollable(),
                    "scroll-results layout is not scrollable: {before:?}"
                );
                let before_y = if sequence.is_multiple_of(2) {
                    64.0
                } else {
                    0.0
                };
                ensure!(
                    (before.offset.0).abs() <= 0.01 && (before.offset.1 - before_y).abs() <= 0.01,
                    "scroll request {sequence} has unexpected prior offset: {before:?}"
                );
                let delta_y = if sequence.is_multiple_of(2) {
                    64.0
                } else {
                    -64.0
                };
                let expected_offset = (
                    0.0,
                    (before.offset.1 - delta_y).clamp(0.0, before.max_offset.1),
                );
                let expected_revision = before
                    .revision
                    .checked_add(1)
                    .context("scroll handle revision exhausted")?;
                self.request_input(
                    phase,
                    InputKind::ScrollResults {
                        before,
                        expected: ScrollSnapshot {
                            offset: expected_offset,
                            revision: expected_revision,
                            ..before
                        },
                        delta_y,
                    },
                    None,
                    [Event::Pointer(PointerEvent::Wheel {
                        pointer_id: PointerId(1),
                        position: Point::new(Px(20.0), Px(120.0)),
                        delta: Point::new(Px(0.0), Px(delta_y)),
                        modifiers: Default::default(),
                        pointer_type: PointerType::Mouse,
                    })],
                )
            }
            Scenario::Lifecycle => anyhow::bail!("lifecycle uses its complete native script"),
            Scenario::PointerOnly => self.request_input(
                phase,
                InputKind::PointerMotion,
                None,
                [Event::Pointer(PointerEvent::Move {
                    pointer_id: PointerId(1),
                    position: Point::new(Px(20.0 + (sequence % 16) as f32), Px(100.0)),
                    buttons: Default::default(),
                    modifiers: Default::default(),
                    pointer_type: PointerType::Mouse,
                })],
            ),
        }
    }

    fn begin_virtual_or_wait(
        &mut self,
        redraws: u8,
        event_loop: &dyn ActiveEventLoop,
    ) -> Result<()> {
        let ready = self
            .signals
            .virtual_results
            .as_ref()
            .context("virtual setup has no owner")?
            .snapshot(self.signals.local_updates.get())
            .ready_at_start();
        if ready {
            let input_id = self.request_steady(1, event_loop)?;
            self.phase = Journey::Steady {
                sequence: 1,
                input_id,
            };
        } else {
            ensure!(
                redraws < 16,
                "virtual-results initial range failed to stabilize after sixteen setup redraws"
            );
            self.state.borrow_mut().phase = SamplePhase::Setup;
            let after_frame_id = self
                .state
                .borrow()
                .frames
                .last()
                .context("virtual setup has no completed frame")?
                .frame_id;
            self.phase = Journey::VirtualSetup {
                redraws: redraws + 1,
                after_frame_id,
            };
            let binding = self
                .owner
                .binding_for_application(self.application)
                .context("virtual setup has no binding")?;
            ensure!(
                self.owner.request_window_redraw(binding),
                "virtual setup redraw binding became stale"
            );
        }
        Ok(())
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
        let (complete, metrics_revision, latest_frame_id) = {
            let state = self.state.borrow();
            (
                state.all_frames_complete(),
                state
                    .frames
                    .last()
                    .map_or(0, |frame| frame.metrics_revision),
                state.frames.last().map(|frame| frame.frame_id),
            )
        };
        if complete && !self.phase.waits_for_virtual_setup_frame(latest_frame_id) {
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
                    if self.scenario == Scenario::VirtualResults {
                        self.begin_virtual_or_wait(0, event_loop)?;
                    } else if self.scenario == Scenario::TypingIme {
                        let input_id =
                            self.click(100.0, SamplePhase::Setup, InputKind::TextFocus, None)?;
                        self.phase = Journey::TextFocus { input_id };
                    } else {
                        let input_id = self.request_steady(1, event_loop)?;
                        self.phase = Journey::Steady {
                            sequence: 1,
                            input_id,
                        };
                    }
                }
                Journey::TextFocus { input_id }
                    if self.state.borrow().inputs.is_complete(input_id) =>
                {
                    let input_id = self.request_steady(1, event_loop)?;
                    self.phase = Journey::Steady {
                        sequence: 1,
                        input_id,
                    };
                }
                Journey::VirtualSetup { redraws, .. } => {
                    self.begin_virtual_or_wait(redraws, event_loop)?
                }
                Journey::Steady { sequence, input_id }
                    if self.state.borrow().inputs.is_complete(input_id) =>
                {
                    let expected_updates = if self.scenario == Scenario::VirtualResults {
                        let logical_rows =
                            self.signals.virtual_results.as_ref().unwrap().logical_rows;
                        crate::virtual_results::request(sequence, logical_rows)?
                            .expected_panel_updates
                    } else if self.scenario == Scenario::LocalEdit {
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
                        let input_id = self.request_steady(sequence, event_loop)?;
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

impl<F> ApplicationHandler for Probe<F>
where
    F: FnOnce(
        &mut PreparedLifecycle,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<ProbeStartup>,
{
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
                heap_snapshot(self.heap_profile_active),
            )
        });
        self.owner.window_event(event_loop, window, event);
        if let Some((started, before, roots_before, locals_before, heap_before)) = observation {
            // Capture once, immediately after this delegated redraw, before polling callbacks.
            let scroll_observed = self
                .signals
                .results_scroll
                .as_ref()
                .map(ScrollSnapshot::capture);
            let typing_observed = self.signals.connected_text.then(|| TypingSnapshot {
                draft: self.signals.draft_observed.borrow().clone(),
                mirror: self.signals.mirror_observed.borrow().clone(),
                edits: self.signals.text_edits.get(),
            });
            let overlay_observed = self
                .signals
                .nested_overlay
                .as_ref()
                .map(|observed| *observed.borrow());
            let global_observed = self
                .signals
                .global_change
                .as_ref()
                .map(|observed| observed.snapshot());
            let virtual_observed = self
                .signals
                .virtual_results
                .as_ref()
                .map(|observed| observed.snapshot(self.signals.local_updates.get()));
            let after = self.state.borrow().frames.len();
            let unambiguous_observation = after == before + 1;
            if (scroll_observed.is_some()
                || typing_observed.is_some()
                || overlay_observed.is_some()
                || global_observed.is_some()
                || virtual_observed.is_some())
                && after > before + 1
            {
                self.state.borrow_mut().failure.get_or_insert_with(|| {
                    "one redraw produced multiple frames; semantic observations cannot identify each frame".to_string()
                });
            }
            let exact_mounted =
                if let Some(scale) = self.signals.exact_mounted.filter(|_| after > before) {
                    let observed_at = Instant::now();
                    let result = (|| -> Result<_> {
                        ensure!(
                            unambiguous_observation,
                            "exact scale redraw lacks one unambiguous presented frame"
                        );
                        let binding = self
                            .owner
                            .binding_for_application(self.application)
                            .context("exact scale current native binding missing")?;
                        let elements = self
                            .owner
                            .application_mut()
                            .window_publication_elements(binding, self.diagnostics)?
                            .context("exact scale current publication unavailable")?;
                        let mut snapshot = self.exact_observer.observe(
                            scale,
                            &elements,
                            self.signals.panel_created.get(),
                            self.signals.scene_updates.get(),
                            self.signals.local_updates.get(),
                        )?;
                        snapshot.inspection_cpu_us = micros(observed_at.elapsed());
                        Ok(snapshot)
                    })();
                    match result {
                        Ok(snapshot) => Some(snapshot),
                        Err(error) => {
                            self.state.borrow_mut().failure.get_or_insert_with(|| {
                                format!("exact mounted observation failed: {error:#}")
                            });
                            None
                        }
                    }
                } else {
                    None
                };
            let elapsed = micros(started.elapsed());
            let heap_after = heap_snapshot(self.heap_profile_active);
            let timings = self.owner.application().last_frame_timings();
            let ui_costs = self.owner.application().last_ui_frame_costs();
            for frame in &mut self.state.borrow_mut().frames[before..] {
                frame.redraw_cpu_us = elapsed;
                frame.exact_mounted = exact_mounted.clone();
                frame.root_views_authored = self.signals.root_renders.get() - roots_before;
                frame.local_views_authored = self.signals.local_renders.get() - locals_before;
                frame.scene_revision = self.signals.scene_updates.get();
                if unambiguous_observation {
                    frame.scroll_observed = scroll_observed;
                    frame.typing_observed = typing_observed.clone();
                    frame.overlay_observed = overlay_observed;
                    frame.global_observed = global_observed.clone();
                    frame.virtual_observed = virtual_observed.clone();
                }
                frame.native_phases_us = timings.map(Into::into);
                frame.ui_work = ui_costs
                    .filter(|costs| costs.frame_sequence == frame.frame_id)
                    .map(Into::into);
                frame.heap_at_redraw_start = heap_before;
                frame.heap_after_redraw = heap_after;
                frame.heap_delta = heap_before
                    .zip(heap_after)
                    .map(|(before, after)| HeapDelta::between(before, after));
            }
            if let Some((heap_before, heap_after)) = heap_before.zip(heap_after) {
                let mut state = self.state.borrow_mut();
                let after = state.frames.len();
                // Preserve redraws with no presented frame, including failed acquisition.
                state.heap_redraws.push(RedrawHeapSample {
                    presented_frame_index_before: before,
                    presented_frame_index_after: after,
                    before: heap_before,
                    after: heap_after,
                    delta: HeapDelta::between(heap_before, heap_after),
                });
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

    #[cfg(feature = "heap-profile")]
    if let Some(path) = args.heap_profile.as_deref() {
        reserve_heap_profile(path)?;
    }

    #[cfg(feature = "heap-profile")]
    let heap_profile_active = args.heap_profile.is_some();
    #[cfg(not(feature = "heap-profile"))]
    let heap_profile_active = false;

    #[cfg(feature = "heap-profile")]
    let profiler = args
        .heap_profile
        .as_ref()
        .map(|path| dhat::Profiler::builder().file_name(path).build());
    let heap_before_runtime = heap_snapshot(heap_profile_active);
    let state = Rc::new(RefCell::new(ProbeState::default()));
    let exact_scale = args
        .mounted_elements
        .map(crate::exact_mounted::Scale::new)
        .transpose()?;
    let signals = Rc::new(WorkloadSignals {
        exact_mounted: exact_scale,
        virtual_results: (args.scenario == Scenario::VirtualResults)
            .then(|| Rc::new(crate::workload::virtual_results::Signals::new(args.rows))),
        unrelated_image: (args.scenario == Scenario::UnrelatedImage).then(|| {
            Rc::new(RefCell::new(crate::unrelated_image::Control::new(
                args.diagnostics,
            )))
        }),
        global_change: (args.scenario == Scenario::GlobalChange).then(Rc::default),
        connected_text: args.scenario == Scenario::TypingIme,
        nested_overlay: (args.scenario == Scenario::NestedOverlay).then(Rc::default),
        results_scroll: (args.scenario == Scenario::ScrollResults)
            .then(fret_ui::ScrollHandle::default),
        results_viewport_height: if args.scenario == Scenario::ScrollResults {
            440.0
        } else {
            0.0
        },
        ..Default::default()
    });
    let (sender, receiver) = mpsc::channel();
    let application = AppWindowId::from(KeyData::from_ffi(0x26_0001));
    let event_result = (|| -> Result<_> {
        let request = LifecycleWindowRequest::new(
            application,
            ScopeKey::from_u128(0x26_0001),
            "Fret vNext GPU probe",
            None,
        );
        let root = Workbench {
            rows: args.rows,
            signals: Rc::clone(&signals),
            panel: None,
            overlay_panel: None,
            global_panel: None,
            virtual_panel: None,
            scene_revision: 0,
            draft: String::new(),
        };
        let initial = NativeLifecycleInitialWindow::new(
            application,
            WindowAttributes::default()
                .with_title("Fret vNext GPU probe")
                .with_visible(!args.hidden)
                .with_surface_size(PhysicalSize::new(960, 640)),
        );
        let bootstrap = ObservedBootstrap {
            state: Rc::clone(&state),
            completions: sender,
            diagnostics: args.diagnostics,
            bundled_fonts: args.bundled_fonts,
            direct_compact_reference: args.direct_compact_reference,
            unrelated_image: signals.unrelated_image.clone(),
        };
        let mut lifecycle = ApplicationLifecycleBootstrap::new(NativeLifecyclePort::new());
        if args.scenario == Scenario::GlobalChange {
            let mut resources = LifecycleInitialApplicationResources::default();
            resources.push(
                fret_ui::environment::THEME,
                crate::workload::global_change::initial_theme(),
            );
            ensure!(
                matches!(
                    lifecycle.install_application_resources_and_extensions(resources, Vec::new()),
                    LifecycleApplicationStartupOutcome::Installed { change: None }
                ),
                "global Theme Resource bootstrap rejected"
            );
        }
        let lifecycle = lifecycle
            .attach_ui()
            .map_err(|_| anyhow::anyhow!("native UI authority unavailable"))?;
        let (mut app, startup) = NativeLifecycleApplication::new(
            lifecycle,
            vec![initial],
            bootstrap,
            move |lifecycle, targets| {
                let value = lifecycle.open_initial_window_static_batch(
                    LifecycleInitialWindowRequest::new(request, root),
                    |cx| {
                        let window = cx.window(0).expect("probe Window is staged");
                        let root = cx
                            .take_static_roots::<LifecycleInitialWindowRequest<Workbench>>()
                            .expect("probe retains its concrete root");
                        let (port, authorization) = cx
                            .take_port_and_ui_authorization()
                            .expect("one probe publication authorization");
                        port.ui_mut()
                            .publish_initial_window_static_batch(
                                authorization,
                                InitialWindowUiBatchMember::new(
                                    window.platform_window(),
                                    targets[0].bounds,
                                    "Fret vNext GPU probe",
                                    root,
                                ),
                                false,
                            )
                            .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_80))
                    },
                );
                let disposition = match &value {
                    LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
                        NativeInitialWindowPublicationDisposition::Committed {
                            windows: windows.clone(),
                        }
                    }
                    LifecycleInitialWindowStaticOpenOutcome::Rejected { .. } => {
                        NativeInitialWindowPublicationDisposition::Rejected
                    }
                    LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                        windows, ..
                    } => NativeInitialWindowPublicationDisposition::RecoveryRequired {
                        windows: windows.clone(),
                    },
                };
                NativeInitialWindowPublication { disposition, value }
            },
        )
        .map_err(|_| anyhow::anyhow!("native lifecycle startup rejected"))?;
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
            heap_profile_active,
            exact_observer: crate::exact_mounted::Observer::default(),
            diagnostics: args.diagnostics,
        };
        let result = EventLoop::new()
            .context("actual GPU probe requires a native display")?
            .run_app(probe);
        // Keep concrete startup custody alive across the consuming event-loop runner.
        let _startup_outcome = startup.take();
        Ok(result)
    })();
    let heap_after_event_loop = heap_snapshot(heap_profile_active);

    #[cfg(feature = "heap-profile")]
    drop(profiler);

    #[cfg(feature = "heap-profile")]
    let (heap_profile_non_empty, heap_profile_valid_json) = args
        .heap_profile
        .as_deref()
        .map_or((false, false), profile_file_status);
    #[cfg(not(feature = "heap-profile"))]
    let (heap_profile_non_empty, heap_profile_valid_json) = (false, false);
    let heap_profile_written = heap_profile_non_empty && heap_profile_valid_json;

    if heap_profile_active && !heap_profile_written {
        state.borrow_mut().failure.get_or_insert_with(|| {
            "requested heap profile was not written as standard DHAT Rust-heap JSON".to_string()
        });
    }
    let event_result = event_result.and_then(|result| result.map_err(anyhow::Error::from));
    if let Some(control) = &signals.unrelated_image
        && !control.borrow().released
    {
        state
            .borrow_mut()
            .failure
            .get_or_insert_with(|| "unrelated image resources were not explicitly released".into());
    }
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
        && state.frames.iter().all(|frame| {
            frame.flat_scene_ops.is_none()
                && frame.chunk_manifest_entries.is_some()
                && frame.chunk_manifest_ops.is_some()
        })
        && input_counts.admitted == input_counts.completed
        && warmup_counts.completed == args.warmup as usize
        && measured_counts.completed == args.frames as usize
        && state.direct_compact_reference_applied == Some(args.direct_compact_reference)
        && (!heap_profile_active || heap_profile_written);
    let heap_timing_baseline = if cfg!(feature = "scene-storage-diagnostics") {
        "scene storage diagnostics compiled; excluded from unprofiled timing campaign"
    } else if !cfg!(feature = "heap-profile") {
        "probe heap/storage diagnostics features absent; other protocol admission requirements still apply"
    } else if !heap_profile_active {
        "profiler inactive but DHAT allocator compiled; excluded from unprofiled timing campaign"
    } else {
        "heap profiling was active; timing observations include profiler overhead"
    };
    let exact_frames_complete = exact_scale.is_none()
        || state
            .frames
            .iter()
            .all(|frame| frame.exact_mounted.is_some());
    let success = success && exact_frames_complete;
    #[cfg(feature = "scene-encoding-reference")]
    let success = success && state.surface_configuration.is_some();
    let schema_version = if exact_scale.is_some() {
        // CPU/GPU fixture ledgers keep their existing schema independently of this native receipt.
        14
    } else {
        match args.scenario {
            Scenario::VirtualResults => 10,
            Scenario::UnrelatedImage => 9,
            Scenario::GlobalChange => 8,
            Scenario::NestedOverlay => 7,
            Scenario::TypingIme => 6,
            Scenario::ScrollResults => 5,
            _ => 4,
        }
    };
    let workload_version = if exact_scale.is_some() {
        crate::exact_mounted::WORKLOAD_VERSION
    } else {
        match args.scenario {
            Scenario::VirtualResults => 9,
            Scenario::UnrelatedImage => 8,
            Scenario::GlobalChange => 7,
            Scenario::NestedOverlay => 6,
            Scenario::TypingIme => 5,
            Scenario::ScrollResults => 4,
            _ => 3,
        }
    };
    let mut receipt = json!({
        "schema_version": schema_version, "kind": "vnext-real-gpu-probe", "success": success,
        "workload_version": workload_version,
        "frame_input": "complete UI-owned Window manifest; assembly is separate from paint and included in native render-phase CPU time",
        "scope": "U26 integration receipt; not a frozen baseline or U29 performance verdict",
        "adapter": state.adapter, "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "mounted_rows": if args.scenario == Scenario::VirtualResults { None } else { Some(exact_scale.map_or(args.rows,|scale|scale.rows())) },
        "warmup_requests": args.warmup,
        "measured_requests": args.frames, "scenario": args.scenario, "diagnostics": args.diagnostics,
        "visible": !args.hidden,
        "font_environment": {
            "bundled_requested": args.bundled_fonts,
            "system_fonts_setting": std::env::var("FRET_TEXT_SYSTEM_FONTS").ok(),
            "trace_all_setting": std::env::var("FRET_TEXT_FONT_TRACE_ALL").ok(),
            "bootstrap": state.font_environment,
            "first_frame_resolution": state.font_resolution,
            "source_identity": "bundle locator and revision; cryptographic asset/executable hashes belong to the run tuple",
        },
        "heap_profile": {
            "feature_compiled": cfg!(feature = "heap-profile"),
            "requested": args.heap_profile.is_some(),
            "active": heap_profile_active,
            "path": args.heap_profile.as_ref().map(|path| path.display().to_string()),
            "written_non_empty": if heap_profile_active { Some(heap_profile_non_empty) } else { None::<bool> },
            "valid_json": if heap_profile_active { Some(heap_profile_valid_json) } else { None::<bool> },
            "runtime_before": heap_before_runtime,
            "event_loop_returned_after": heap_after_event_loop,
            "redraws": state.heap_redraws,
            "timing_baseline": heap_timing_baseline,
            "unprofiled_timing_build": !cfg!(feature = "heap-profile") && !cfg!(feature = "scene-storage-diagnostics"),
            "attribution": "process-wide Rust global-allocator observations; no exclusive owner attribution",
        },
        "input_source": if args.scenario == Scenario::TypingIme {
            "scripted portable pointer/text/selection/key/IME values and explicit redraw/resize requests; no physical input or live OS input-method timing"
        } else if args.scenario == Scenario::NestedOverlay {
            "scripted portable pointer and keyboard values and explicit redraw/resize requests; no physical input timing"
        } else {
            "scripted portable pointer events and explicit redraw/resize requests; no physical input timing"
        },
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
        "event_loop_error": event_result.err().map(|error| format!("{error:#}")),
        "frames": state.frames,
    });
    receipt["cost_tuple"] = json!(
        "new source/build/reference observations; authored workload versions are unchanged and historical evidence remains immutable"
    );
    receipt["scene_encoding_reference"] = json!({
        "observation_version": 1,
        "feature_compiled": cfg!(feature = "scene-encoding-reference"),
        "requested": args.direct_compact_reference,
        "applied": state.direct_compact_reference_applied,
        "source_choice": state.direct_compact_reference_applied.map(|direct| if direct {
            "direct_compact_reference"
        } else {
            "current"
        }),
    });
    receipt["build_features"] = json!({
        "heap_profile": cfg!(feature = "heap-profile"),
        "scene_storage_diagnostics": cfg!(feature = "scene-storage-diagnostics"),
        "scene_encoding_reference": cfg!(feature = "scene-encoding-reference"),
        "scope": "probe compile-time flags; effective dependency feature unification and runtime trace/dump/profile state belong to the frozen build/run tuple",
    });
    receipt["host_observed_outstanding_upper_bound"] =
        json!(state.host_observed_outstanding_upper_bound());
    receipt["peak_host_observed_outstanding_upper_bound"] =
        json!(state.peak_host_observed_outstanding_upper_bound());
    receipt["host_outstanding_observation_scope"] = json!(
        "successful presented frames awaiting host-accepted queue callbacks; includes callback/event-loop lag and excludes unrelated uploads and failed presents; not physical GPU queue depth or an enforced bound"
    );
    #[cfg(feature = "scene-encoding-reference")]
    {
        receipt["surface_configuration"] = state.surface_configuration.map_or(
            serde_json::Value::Null,
            |config| json!({
                "format": format!("{:?}", config.format),
                "present_mode": format!("{:?}", config.present_mode),
                "alpha_mode": format!("{:?}", config.alpha_mode),
                "desired_maximum_frame_latency": config.desired_maximum_frame_latency,
                "scope": "actual configured wgpu values; desired latency is configuration, not a measured or enforced queue bound or scanout observation",
            }),
        );
    }
    if exact_scale.is_some() {
        receipt["exact_mounted_scale"] = serde_json::to_value(exact_scale)?;
        receipt["exact_mounted_scope"] = json!(
            "entire unchanged committed frame-record complement including synthetic scaffold; dirty LocalPanel2, complete records N+2 after setup; full graph only when diagnostics actually observed; IDs alone do not prove physical no-remount or full memory"
        );
    }
    if args.scenario == Scenario::ScrollResults {
        receipt["scroll_results"] = json!({
            "viewport_height_logical_px": 440,
            "minimum_mounted_rows": 32,
            "wheel_step_logical_px": 64,
            "ownership": "one external ScrollHandle bound to one neutral viewport; observation clones only",
            "sampling_boundary": "scalar snapshot immediately after delegated RedrawRequested returns; only its single presented frame receives the snapshot",
            "oracle": "request before/expected offset, revision and computed extents; validate frozen observed state against the exact presented frame at matching GPU completion",
            "performance_verdict": "not evaluated; authoring, work and latency counters are observations",
        });
    }
    if args.scenario == Scenario::TypingIme {
        receipt["typing_ime"] = json!({
            "requests_per_cycle": crate::typing::CYCLE_REQUESTS,
            "sequence": ["type", "reverse_selection", "preedit", "commit_echo", "preedit_for_cancel", "cancel", "post_cancel_input", "clear"],
            "ownership": "Workbench draft is authoritative; observations never feed authoring",
            "sampling_boundary": "actual draft, authored mirror and edit count frozen immediately after delegated RedrawRequested returns; only its single presented frame receives the snapshot",
            "oracle": "exact committed draft/mirror/edit count on the corresponding presented frame at matching GPU completion; later state cannot repair an earlier frame",
            "limitations": "portable injected input; selection and composition checked through later edits, not independently inspected editor state; no live OS callback/candidate, native text-client, marked-range/caret/pixel or performance admission",
            "final_draft": signals.draft_observed.borrow().as_str(),
            "final_mirror": signals.mirror_observed.borrow().as_str(),
            "accepted_edits": signals.text_edits.get(),
        });
    }
    if args.scenario == Scenario::NestedOverlay {
        receipt["nested_overlay"] = json!({
            "requests_per_cycle": crate::overlay::CYCLE_REQUESTS,
            "ownership": "NestedPanel owns both Dialog states and counters; observations never author the View",
            "sampling_boundary": "state frozen immediately after delegated RedrawRequested returns; only its single presented frame receives the snapshot",
            "oracle": "exact open/action/dismiss/close state and reasons validated on the corresponding presented frame at matching GPU completion; subsequent Enter activation checks autofocus/restoration",
            "limitations": "fixed portable inputs; no native OS input, direct focus observation, arbitrary geometry or release performance admission",
            "final_state": *signals.nested_overlay.as_ref().expect("opt-in overlay observation").borrow(),
        });
    }
    if args.scenario == Scenario::GlobalChange {
        receipt["global_change"] = json!({
            "requests_per_cycle": crate::global_change::CYCLE_REQUESTS,
            "sequence": ["theme_large", "resize_narrow", "theme_base", "resize_wide"],
            "wide_physical_size": crate::global_change::WIDE_SIZE,
            "narrow_physical_size": crate::global_change::NARROW_SIZE,
            "ownership": "App-scoped THEME, actual GlobalPanel update_resource and apply_config; observations never author the View",
            "theme_revision_kind": "Theme internal content revision; exact Resource dependency revision is not independently exported",
            "sampling_boundary": "Theme fields and authored control count frozen after one delegated redraw; only its single presented frame receives the snapshot",
            "oracle": "exact frozen Theme snapshot on matching GPU completion; resize stamp requires expected physical size and strictly newer metrics",
            "limitations": "portable controls and native size requests; no physical input, scanout, cost/memory or general Theme/resize admission",
            "final_state": signals.global_change.as_ref().expect("global observations").snapshot(),
        });
    }
    if let Some(control) = &signals.unrelated_image {
        let control = control.borrow();
        receipt["unrelated_image"] = json!({
            "requests_per_cycle": crate::unrelated_image::CYCLE_REQUESTS,
            "sequence": ["replace_green_128x32", "replace_red_64x32"],
            "ownership": "concrete backend owns registered image and fixed external viewport; ordinary Workbench never references the changing image",
            "sampling_boundary": "actual accepted upload and registry snapshot frozen inside the exact renderer frame, before present; matching GPU completion validates it",
            "upload_accounting": "aligned source/write payload bytes are explicit per replacement; upload CPU is separately observed and included in native render/redraw interval; renderer global counters retain best-effort attribution",
            "generation_accounting": "diagnostics export actual owner generations relative initial frame; diagnostic-off receipts omit those observations",
            "limitations": "portable admitted resource request; direct source texture readback exists only in the separate hardware test, not native timing; no cache/locality/cost or full memory admission",
            "last_applied": control.latest, "resources_released": control.released,
        });
    }
    if let Some(virtual_results) = &signals.virtual_results {
        receipt["virtual_results"] = json!({
            "logical_rows": args.rows, "fixed_visible_rows": 20, "viewport_height": 440,
            "row_height": 22, "requested_overscan": 2, "keep_alive": 0,
            "requests_per_cycle": crate::virtual_results::CYCLE_REQUESTS,
            "ownership": "placement-owned ViewCx virtual_list in a separate Entity; immutable complete keys; observations never author state",
            "sampling_boundary": "scroll/extents, actual row-builder indices and panel count frozen after one synchronous redraw; matching GPU completion validates only that frame",
            "construction_scope": "last invoked row indices are construction evidence, not a direct committed-membership snapshot; owner mounted counts and GPU pixels are separate evidence",
            "setup": "bounded additional setup redraws before the first request; all retained as setup frames, no later-state repair of requested frames",
            "final_state": virtual_results.snapshot(signals.local_updates.get()),
            "limitations": "fixed portable inputs and declared geometry; full-key validation/work/storage are not constant-cost; no native surface, release scaling or complete memory admission",
        });
    }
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
    fn virtual_setup_callbacks_wait_for_a_new_frame_identity() {
        let phase = Journey::VirtualSetup {
            redraws: 1,
            after_frame_id: 3,
        };
        // Device/proxy/wait callbacks can repeat before the requested redraw is dispatched.
        for _ in 0..100 {
            assert!(phase.waits_for_virtual_setup_frame(Some(3)));
        }
        assert!(phase.waits_for_virtual_setup_frame(None));
        assert!(phase.waits_for_virtual_setup_frame(Some(2)));
        assert!(!phase.waits_for_virtual_setup_frame(Some(4)));
        assert!(!Journey::Initial.waits_for_virtual_setup_frame(Some(3)));
    }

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

    #[cfg(feature = "heap-profile")]
    #[test]
    fn standard_heap_profiler_starts_stops_and_refuses_existing_paths() {
        use std::io::Read;
        use std::time::{SystemTime, UNIX_EPOCH};

        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must be after the Unix epoch")
            .as_nanos();
        let existing_path = std::env::temp_dir().join(format!(
            "fret-vnext-render-probe-existing-{}-{suffix}.json",
            std::process::id()
        ));
        let profile_path = std::env::temp_dir().join(format!(
            "fret-vnext-render-probe-profile-{}-{suffix}.json",
            std::process::id()
        ));

        let mut existing = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&existing_path)
            .expect("test path must be new");
        existing
            .write_all(b"keep this profile")
            .expect("test sentinel must be writable");
        drop(existing);
        assert!(reserve_heap_profile(&existing_path).is_err());
        let mut existing_file =
            std::fs::File::open(&existing_path).expect("existing profile must remain readable");
        let mut contents = String::new();
        existing_file
            .read_to_string(&mut contents)
            .expect("existing profile must remain valid text");
        assert_eq!(contents, "keep this profile");

        reserve_heap_profile(&profile_path).expect("new profile path must be reservable");
        let profiler = dhat::Profiler::builder().file_name(&profile_path).build();
        let allocation = vec![0_u8; 4096];
        let stats = dhat::HeapStats::get();
        assert!(stats.total_bytes > 0);
        assert!(stats.curr_bytes >= allocation.len());
        drop(allocation);
        drop(profiler);
        let (non_empty, valid_json) = profile_file_status(&profile_path);
        assert!(non_empty);
        assert!(valid_json);

        std::fs::remove_file(existing_path).expect("test sentinel cleanup must succeed");
        std::fs::remove_file(profile_path).expect("test profile cleanup must succeed");
    }
}
