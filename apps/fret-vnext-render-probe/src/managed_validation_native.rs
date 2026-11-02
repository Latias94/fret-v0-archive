//! Opt-in native correctness script; OS execution requires separate console admission.
//! Window release is not a barrier for the independent App-domain controls Entity's Task.
//! Its capture destruction, lifecycle final exit, and Tokio drain are observed separately.

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::future::Future;
use std::io::{BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use fret_core::{AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px};
use fret_executor::TokioSpawner;
use fret_host_winit::{
    NativeEventLoopOwner, NativeInitialWindowCleanup, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowStartupOutcome,
    NativeInitialWindowTarget, NativeLifecycleApplication, NativeLifecycleInitialWindow,
    NativeLifecyclePort, NativeWindowBinding,
};
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleFinalExitOutcome,
    LifecycleInitialWindowRequest, LifecycleInitialWindowStaticBatchOpenOutcome,
    LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::publication::InitialWindowUiBatchMember;
use serde::Serialize;
use serde_json::{Value, json};
use slotmap::KeyData;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{WindowAttributes, WindowId};

use crate::Args;
use crate::backend::{ObservedBackend, ObservedBootstrap};
use crate::managed_validation_execution::{MainDrain, ProbeDispatcher};
use crate::report::{FrameRole, GpuCompletion, ProbeState, SamplePhase};
use crate::workload::WorkloadSignals;
use crate::workload::managed_validation::{
    ManagedValidation, Signals, Snapshot, Status, ThreadControl,
};

type Lifecycle = ApplicationLifecycle<NativeLifecyclePort<ObservedBackend>>;
type Startup = LifecycleInitialWindowStaticBatchOpenOutcome<
    LifecycleInitialWindowRequest<ManagedValidation>,
    LifecyclePortError,
>;
type Publication = NativeInitialWindowPublication<Startup>;
const CLEANUP_LIMIT: Duration = Duration::from_secs(5);
const PANEL_ZERO: &str = "Local panel revision 0 / scene 0";
const PANEL_ONE: &str = "Local panel revision 1 / scene 0";

struct Checkpoint {
    label: &'static str,
    status: Status,
    input_y: Option<f32>,
    panel: Option<&'static str>,
    // Generation, starts, superseded, cancels, worker starts, drops, computations, callbacks.
    counts: [u64; 8],
}

const CHECKPOINTS: [Checkpoint; 10] = [
    Checkpoint {
        label: "startup",
        status: Status::Idle,
        input_y: None,
        panel: None,
        counts: [0; 8],
    },
    Checkpoint {
        label: "create-workbench",
        status: Status::Idle,
        input_y: Some(20.0),
        panel: None,
        counts: [0; 8],
    },
    Checkpoint {
        label: "create-local-panel",
        status: Status::Idle,
        input_y: Some(180.0),
        panel: Some(PANEL_ZERO),
        counts: [0; 8],
    },
    Checkpoint {
        label: "independent-local-edit",
        status: Status::Idle,
        input_y: Some(220.0),
        panel: Some(PANEL_ONE),
        counts: [0; 8],
    },
    Checkpoint {
        label: "start-one",
        status: Status::Pending,
        input_y: Some(60.0),
        panel: Some(PANEL_ONE),
        counts: [1, 1, 0, 0, 1, 0, 0, 0],
    },
    Checkpoint {
        label: "supersede-one",
        status: Status::Pending,
        input_y: Some(60.0),
        panel: Some(PANEL_ONE),
        counts: [2, 2, 1, 0, 2, 1, 0, 0],
    },
    Checkpoint {
        label: "cancel-two",
        status: Status::Cancelled,
        input_y: Some(100.0),
        panel: Some(PANEL_ONE),
        counts: [2, 2, 1, 1, 2, 2, 0, 0],
    },
    Checkpoint {
        label: "start-three",
        status: Status::Pending,
        input_y: Some(60.0),
        panel: Some(PANEL_ONE),
        counts: [3, 3, 1, 1, 3, 2, 0, 0],
    },
    Checkpoint {
        label: "accepted-three",
        status: Status::Valid(7),
        input_y: None,
        panel: Some(PANEL_ONE),
        counts: [3, 3, 1, 1, 3, 3, 1, 1],
    },
    Checkpoint {
        label: "close-pending-four",
        status: Status::Pending,
        input_y: Some(60.0),
        panel: Some(PANEL_ONE),
        counts: [4, 4, 1, 1, 4, 3, 1, 1],
    },
];

fn counts(snapshot: Snapshot) -> [u64; 8] {
    [
        snapshot.generation,
        snapshot.starts,
        snapshot.superseded,
        snapshot.cancels,
        snapshot.future_started as u64,
        snapshot.future_dropped as u64,
        snapshot.future_computed as u64,
        snapshot.callbacks,
    ]
}

fn checkpoint_ready(index: usize, snapshot: Snapshot) -> Result<bool> {
    let expected = &CHECKPOINTS[index];
    ensure!(
        snapshot.status == expected.status,
        "{}: wrong authored status",
        expected.label
    );
    ensure!(
        snapshot.root_dropped == 0 && snapshot.stale_callbacks == 0,
        "early root drop or stale callback"
    );
    ensure!(
        snapshot.accepted_callbacks == expected.counts[7],
        "wrong accepted callback count"
    );
    let actual = counts(snapshot);
    for (field, (&value, &limit)) in actual.iter().zip(&expected.counts).enumerate() {
        if field == 4 || field == 5 {
            ensure!(
                value <= limit,
                "{}: async count {field} exceeded {limit}",
                expected.label
            );
        } else {
            ensure!(
                value == limit,
                "{}: count {field}: {value} != {limit}",
                expected.label
            );
        }
    }
    Ok(actual == expected.counts)
}

/// This object owns only a native notification target, never the dispatcher or author state.
struct ProxyWake {
    proxy: Mutex<Option<EventLoopProxy>>,
    failed: AtomicBool,
}

impl ProxyWake {
    fn new(proxy: EventLoopProxy) -> Arc<Self> {
        Arc::new(Self {
            proxy: Mutex::new(Some(proxy)),
            failed: AtomicBool::new(false),
        })
    }

    fn disable(&self) {
        let retired = self
            .proxy
            .lock()
            .unwrap_or_else(|error| {
                self.failed.store(true, Ordering::SeqCst);
                error.into_inner()
            })
            .take();
        drop(retired);
    }
}

impl Wake for ProxyWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let result = catch_unwind(AssertUnwindSafe(|| {
            // Only the concrete native notification runs under this guard, no Runnable or Waker.
            // disable() linearizes with it; an already queued OS notification is still harmless.
            let proxy = self.proxy.lock().unwrap_or_else(|error| {
                self.failed.store(true, Ordering::SeqCst);
                error.into_inner()
            });
            if let Some(proxy) = proxy.as_ref() {
                proxy.wake_up();
            }
        }));
        if let Err(payload) = result {
            self.failed.store(true, Ordering::SeqCst);
            std::mem::forget(payload);
        }
    }
}

#[derive(Default)]
struct ScriptRelease {
    sender: Option<mpsc::SyncSender<()>>,
    worker: Option<JoinHandle<bool>>,
    released: Arc<AtomicBool>,
    joined: bool,
}

impl ScriptRelease {
    fn prepare(&mut self, control: Arc<ThreadControl>, deadline: Instant) -> Result<()> {
        ensure!(self.worker.is_none(), "result gate armed twice");
        let (sender, receiver) = mpsc::sync_channel(1);
        let released = Arc::clone(&self.released);
        let worker = thread::Builder::new()
            .name("validation-gate-release".into())
            .spawn(move || {
                if receiver
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .is_err()
                {
                    return false;
                }
                released.store(true, Ordering::Release);
                control.release_gate(2)
            })?;
        self.sender = Some(sender);
        self.worker = Some(worker);
        Ok(())
    }

    fn signal_idle(&mut self) -> Result<()> {
        if let Some(sender) = self.sender.take() {
            sender
                .try_send(())
                .context("result gate worker stopped before idle")?;
        }
        Ok(())
    }

    fn join(&mut self, deadline: Instant) -> Result<()> {
        self.sender.take();
        let Some(worker) = self.worker.take() else {
            self.joined = true;
            return Ok(());
        };
        while !worker.is_finished() {
            if Instant::now() >= deadline {
                // The live script worker and its captured control remain explicit failure custody.
                std::mem::forget(worker);
                anyhow::bail!("script worker did not quiesce");
            }
            thread::park_timeout(Duration::from_millis(5));
        }
        let result = worker.join();
        self.joined = true;
        match result {
            Ok(true) => Ok(()),
            Ok(false) => anyhow::bail!("script gate release was cancelled or rejected"),
            Err(payload) => {
                std::mem::forget(payload);
                anyhow::bail!("script gate worker panicked")
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Frame {
        checkpoint: usize,
        presented: Option<u64>,
    },
    AwaitIdle,
    AwaitResult,
    Closing,
}

#[derive(Serialize)]
struct FrameWitness {
    frame_id: u64,
    checkpoint: usize,
    publication: String,
    status: String,
    panel: Option<String>,
    rows: usize,
}

#[derive(Default, Serialize)]
struct Evidence {
    first_failure: Option<String>,
    checkpoints: Vec<Value>,
    frames: Vec<FrameWitness>,
    native_redraws: usize,
    proxy_callbacks: usize,
    result_proxy_callback: Option<usize>,
    result_proxy_witness: Option<Value>,
    result_redraw_requested: bool,
    idle_entries: usize,
    window_closed: bool,
    future_dropped_when_release_observed: Option<usize>,
    sibling_capture_destruction_observed: bool,
}

fn record_failure(evidence: &Rc<RefCell<Evidence>>, message: impl Into<String>) {
    evidence
        .borrow_mut()
        .first_failure
        .get_or_insert_with(|| message.into());
}

// Before arming the proof, actual runtime/main work retains its original scheduling priority.
fn prepare_idle_flow(
    current: ControlFlow,
    deadline: Instant,
    main: &MainDrain,
) -> (ControlFlow, bool) {
    if main.remaining || matches!(current, ControlFlow::Poll) {
        return (ControlFlow::Poll, false);
    }
    let mut next = deadline;
    let mut idle = true;
    if let Some(at) = main.next_deadline {
        next = next.min(at);
        idle = false;
    }
    if let ControlFlow::WaitUntil(at) = current
        && at < deadline
    {
        next = next.min(at);
        idle = false;
    }
    (ControlFlow::WaitUntil(next), idle)
}

fn idle_flow(current: ControlFlow, deadline: Instant, main: &MainDrain) -> Result<ControlFlow> {
    ensure!(
        !main.remaining && main.next_deadline.is_none(),
        "result wait has unrelated scheduled work"
    );
    ensure!(
        !matches!(current, ControlFlow::Poll),
        "owner requires a runtime follow-up during result proof"
    );
    if let ControlFlow::WaitUntil(at) = current {
        ensure!(
            at >= deadline,
            "owner has an earlier deadline during result proof"
        );
    }
    Ok(ControlFlow::WaitUntil(deadline))
}

fn proxy_entry(snapshot: Snapshot, released: bool, pending: bool) -> Result<()> {
    ensure!(
        released && pending,
        "result did not arrive through the armed dispatcher wake"
    );
    ensure!(
        snapshot.generation == 3 && snapshot.status == Status::Pending,
        "wrong result owner/generation"
    );
    ensure!(
        snapshot.callbacks == 0
            && snapshot.accepted_callbacks == 0
            && snapshot.stale_callbacks == 0,
        "a result callback ran before the decisive proxy boundary"
    );
    ensure!(
        snapshot.future_computed == 1 && snapshot.future_dropped == 3,
        "proxy preceded the actual worker result/drop"
    );
    Ok(())
}

struct Probe<F>
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
{
    owner: NativeEventLoopOwner<NativeLifecycleApplication<ObservedBootstrap, F, Startup>>,
    application: AppWindowId,
    gpu: Rc<RefCell<ProbeState>>,
    signals: Rc<Signals>,
    workbench: Rc<WorkloadSignals>,
    completions: mpsc::Receiver<GpuCompletion>,
    dispatcher: Arc<ProbeDispatcher>,
    spawner: Arc<TokioSpawner>,
    proxy: Arc<ProxyWake>,
    script: Rc<RefCell<ScriptRelease>>,
    evidence: Rc<RefCell<Evidence>>,
    phase: Phase,
    deadline: Instant,
    dense_renders: Option<u64>,
    old_gates_released: bool,
}

impl<F> Probe<F>
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
{
    fn terminal(&self, event_loop: &dyn ActiveEventLoop) -> bool {
        event_loop.exiting() || self.evidence.borrow().first_failure.is_some()
    }

    fn binding(&self) -> Result<NativeWindowBinding> {
        self.owner
            .binding_for_application(self.application)
            .context("no current validation binding")
    }

    fn record_native_event(&self, event_loop: &dyn ActiveEventLoop, event: &'static str) {
        let detail = json!({
            "binding_registered": self.owner.binding_for_application(self.application).is_some(),
            "native_windows": self.owner.window_count(),
            "recovery_requested": self.owner.application().recovery_requested(),
            "event_loop_exiting": event_loop.exiting(),
        });
        if let Some(trace) = &mut self.gpu.borrow_mut().native_acquire_trace {
            trace.record(event, detail);
        }
    }

    fn redraw(&self) -> Result<()> {
        ensure!(
            !self.owner.application().recovery_requested(),
            "recovery fenced the validation window"
        );
        ensure!(
            self.owner.request_window_redraw(self.binding()?),
            "validation binding is no longer open"
        );
        Ok(())
    }

    fn request_checkpoint(&mut self, checkpoint: usize) -> Result<()> {
        let y = CHECKPOINTS[checkpoint]
            .input_y
            .context("script cannot synthesize the result redraw")?;
        let binding = self.binding()?;
        self.phase = Phase::Frame {
            checkpoint,
            presented: None,
        };
        self.gpu.borrow_mut().phase = if checkpoint <= 3 {
            SamplePhase::Setup
        } else {
            SamplePhase::Measured
        };
        let position = Point::new(Px(20.0), Px(y));
        for event in [
            PointerEvent::Down {
                pointer_id: PointerId(17),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_type: PointerType::Mouse,
            },
            PointerEvent::Up {
                pointer_id: PointerId(17),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_type: PointerType::Mouse,
            },
        ] {
            ensure!(
                self.owner
                    .application_mut()
                    .enqueue_window_event(binding, Event::Pointer(event)),
                "portable validation input rejected"
            );
        }
        self.redraw()
    }

    fn inspect_frame(&mut self, checkpoint: usize, frame_id: u64) -> Result<()> {
        let binding = self.binding()?;
        let elements = self
            .owner
            .application_mut()
            .window_publication_elements(binding, true)
            .map_err(|error| anyhow::anyhow!("publication inspection: {error:?}"))?
            .context("missing exact current publication")?;
        let inspection = elements.inspection().context("missing full inspection")?;
        let mut pending = inspection.roots().to_vec();
        let mut status = None;
        let mut panel = None;
        let mut rows = Vec::new();
        let mut titles = 0;
        while let Some(id) = pending.pop() {
            let node = inspection.node(id).context("inspection child missing")?;
            ensure!(
                node.actual_tree_matches() && node.is_attached(),
                "publication tree mismatch"
            );
            if node.test_id() == Some("probe.validation.status") {
                ensure!(status.is_none(), "duplicate validation status");
                status = node.text().map(str::to_owned);
            }
            if let Some(text) = node.text() {
                if text.starts_with("Local panel revision ") {
                    ensure!(panel.is_none(), "duplicate independent panel");
                    panel = Some(text.to_owned());
                }
                if text.starts_with("Retained row ") {
                    rows.push(text.to_owned());
                }
                titles += usize::from(text == "Fret vNext — scene revision 0");
            }
            pending.extend_from_slice(node.children());
        }
        let expected = &CHECKPOINTS[checkpoint];
        let label = match expected.status {
            Status::Idle => "Validation: Idle",
            Status::Pending => "Validation: Pending",
            Status::Cancelled => "Validation: Cancelled",
            Status::Valid(7) => "Validation: Valid 7",
            Status::Valid(_) => anyhow::bail!("unfrozen result"),
        };
        ensure!(
            status.as_deref() == Some(label) && panel.as_deref() == expected.panel,
            "{}: current publication text mismatch",
            expected.label
        );
        rows.sort();
        let expected_rows: Vec<_> = (0..if checkpoint == 0 { 0 } else { 32 })
            .map(|row| format!("Retained row {row:05} — scene 0"))
            .collect();
        ensure!(
            rows == expected_rows && titles == usize::from(checkpoint != 0),
            "dense content changed"
        );
        self.evidence.borrow_mut().frames.push(FrameWitness {
            frame_id,
            checkpoint,
            publication: format!("{:?}", elements.publication_id()),
            status: status.context("status text missing")?,
            panel,
            rows: rows.len(),
        });
        Ok(())
    }

    fn poll_gpu_completions(&mut self) -> Result<()> {
        if self.gpu.borrow().host_observed_outstanding_upper_bound() != 0 {
            let device = self
                .gpu
                .borrow()
                .device
                .clone()
                .context("presented frame has no Device")?;
            match catch_unwind(AssertUnwindSafe(|| device.poll(wgpu::PollType::Poll))) {
                Ok(result) => {
                    result.context("native GPU completion poll failed")?;
                }
                Err(payload) => {
                    std::mem::forget(payload);
                    anyhow::bail!("native GPU completion poll panicked");
                }
            }
        }
        while let Ok(completion) = self.completions.try_recv() {
            self.gpu.borrow_mut().accept_completion(completion)?;
        }
        Ok(())
    }

    fn advance(&mut self, event_loop: &dyn ActiveEventLoop) -> Result<()> {
        ensure!(
            !self.dispatcher.failed() && !self.proxy.failed.load(Ordering::SeqCst),
            "native dispatcher failed"
        );
        if let Some(failure) = self.gpu.borrow().failure.clone() {
            anyhow::bail!(failure);
        }
        ensure!(
            !self.owner.application().recovery_requested(),
            "original lifecycle requires recovery"
        );
        ensure!(
            Instant::now() < self.deadline,
            "native validation overall deadline"
        );
        self.spawner.reap_finished();
        if matches!(self.phase, Phase::AwaitIdle | Phase::AwaitResult) {
            ensure!(
                self.signals.snapshot().callbacks == 0,
                "result callback escaped the proxy boundary"
            );
            return Ok(());
        }
        if matches!(self.phase, Phase::Closing) {
            if self.owner.window_count() == 0 && self.gpu.borrow().releases_acknowledged == 1 {
                let snapshot = self.signals.snapshot();
                {
                    let mut evidence = self.evidence.borrow_mut();
                    evidence.window_closed = true;
                    evidence
                        .future_dropped_when_release_observed
                        .get_or_insert(snapshot.future_dropped);
                }
                ensure!(
                    snapshot.callbacks == 1
                        && snapshot.accepted_callbacks == 1
                        && snapshot.stale_callbacks == 0
                        && snapshot.future_computed == 1,
                    "close delivered a late validation result"
                );
                ensure!(
                    (3..=4).contains(&snapshot.future_dropped),
                    "unexpected closing capture count"
                );
                // Root retirement can precede its App-domain sibling's cancellation acknowledgement.
                // Keep the same host/runtime polling and the closed fourth gate until real drop.
                if snapshot.future_dropped != 4 {
                    return Ok(());
                }
                ensure!(self.signals.release_gate(3), "fourth gate missing");
                let settled = self.signals.snapshot();
                ensure!(
                    settled.root_dropped == 1 && settled.future_dropped == 4,
                    "root/sibling capture destruction was not observed"
                );
                ensure!(
                    settled.callbacks == 1
                        && settled.accepted_callbacks == 1
                        && settled.stale_callbacks == 0
                        && settled.future_computed == 1,
                    "fourth gate release delivered a cancelled result"
                );
                ensure!(
                    self.gpu.borrow().all_frames_complete(),
                    "close has incomplete frames"
                );
                self.evidence
                    .borrow_mut()
                    .sibling_capture_destruction_observed = true;
                event_loop.exit();
            }
            return Ok(());
        }
        self.poll_gpu_completions()?;
        let Phase::Frame {
            checkpoint,
            presented: Some(frame_id),
        } = self.phase
        else {
            return Ok(());
        };
        let complete =
            self.gpu.borrow().frames.iter().any(|frame| {
                frame.frame_id == frame_id && frame.gpu_completion_observed_us.is_some()
            });
        if !complete || !self.gpu.borrow().all_frames_complete() {
            return Ok(());
        }
        let snapshot = self.signals.snapshot();
        if !checkpoint_ready(checkpoint, snapshot)? {
            return Ok(());
        }
        if checkpoint >= 3 {
            ensure!(
                self.workbench.local_updates.get() == 1,
                "independent edit was lost"
            );
            if let Some(baseline) = self.dense_renders {
                ensure!(
                    self.workbench.root_renders.get() == baseline,
                    "validation rebuilt dense Workbench"
                );
            } else {
                self.dense_renders = Some(self.workbench.root_renders.get());
            }
        }
        if checkpoint == 6 {
            if self.spawner.retained_driver_count() != 0 {
                return Ok(());
            }
            ensure!(
                self.signals.release_gate(1) && self.signals.release_gate(0),
                "old gates missing"
            );
            self.old_gates_released = true;
        }
        if checkpoint >= 7 {
            ensure!(
                self.old_gates_released,
                "cancelled gates were not exercised"
            );
        }
        if checkpoint == 8 {
            ensure!(
                self.signals.callback_thread.get() == Some(thread::current().id()),
                "callback ran off the UI thread"
            );
            ensure!(
                self.evidence.borrow().result_proxy_callback.is_some(),
                "accepted frame lacks a proxy witness"
            );
        }
        if checkpoint == 9 {
            ensure!(
                self.signals.gate_count() == 4,
                "validation must create exactly four worker gates"
            );
        }
        ensure!(
            self.owner
                .application()
                .pending_window_input_count(self.binding()?)
                == Some(0),
            "checkpoint left queued input"
        );
        self.evidence.borrow_mut().checkpoints.push(json!({
            "index":checkpoint,"label":CHECKPOINTS[checkpoint].label,"frame_id":frame_id,
            "counts":counts(snapshot),"accepted_callbacks":snapshot.accepted_callbacks,
            "stale_callbacks":snapshot.stale_callbacks,"local_updates":self.workbench.local_updates.get()
        }));
        if checkpoint == 7 {
            self.script
                .borrow_mut()
                .prepare(Arc::clone(&self.signals.control), self.deadline)?;
            self.phase = Phase::AwaitIdle;
        } else if checkpoint == 9 {
            self.phase = Phase::Closing;
            self.gpu.borrow_mut().phase = SamplePhase::Close;
            let binding = self.binding()?;
            self.owner
                .window_event(event_loop, binding.native(), WindowEvent::CloseRequested);
        } else {
            self.request_checkpoint(checkpoint + 1)?;
        }
        Ok(())
    }

    fn finish(&mut self, event_loop: &dyn ActiveEventLoop, main: Option<MainDrain>) -> bool {
        if self.evidence.borrow().first_failure.is_some() {
            return false;
        }
        if event_loop.exiting() {
            if !self.evidence.borrow().window_closed
                || !self.evidence.borrow().sibling_capture_destruction_observed
            {
                record_failure(
                    &self.evidence,
                    "native owner exited before clean validation close",
                );
            }
            return false;
        }
        let result = (|| -> Result<bool> {
            self.advance(event_loop)?;
            if event_loop.exiting() {
                return Ok(false);
            }
            let main = main.unwrap_or_else(|| self.dispatcher.drain_main());
            if matches!(self.phase, Phase::AwaitIdle) {
                let (mut flow, mut idle) =
                    prepare_idle_flow(event_loop.control_flow(), self.deadline, &main);
                if !self.dispatcher.is_idle() {
                    flow = ControlFlow::Poll;
                    idle = false;
                }
                event_loop.set_control_flow(flow);
                return Ok(idle);
            } else if matches!(self.phase, Phase::AwaitResult) {
                if main.remaining {
                    event_loop.set_control_flow(ControlFlow::Poll);
                    anyhow::bail!("main work interrupted the decisive idle proof");
                }
                // Never erase a real Yielded/Poll or earlier deadline to manufacture idle evidence.
                event_loop.set_control_flow(idle_flow(
                    event_loop.control_flow(),
                    self.deadline,
                    &main,
                )?);
            } else if main.remaining {
                event_loop.set_control_flow(ControlFlow::Poll);
            } else if !matches!(event_loop.control_flow(), ControlFlow::Poll) {
                let now = Instant::now();
                let mut deadline = (now + Duration::from_millis(1)).min(self.deadline);
                if let Some(next) = main.next_deadline {
                    deadline = deadline.min(next);
                }
                if let ControlFlow::WaitUntil(existing) = event_loop.control_flow()
                    && existing > now
                {
                    deadline = deadline.min(existing);
                }
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
            Ok(false)
        })();
        match result {
            Ok(idle) => idle,
            Err(error) => {
                let prior = self.gpu.borrow().failure.clone();
                record_failure(
                    &self.evidence,
                    prior.unwrap_or_else(|| format!("{error:#}")),
                );
                event_loop.exit();
                false
            }
        }
    }

    fn service_proxy(&mut self, event_loop: &dyn ActiveEventLoop) -> Result<MainDrain> {
        let pending = self.dispatcher.take_wake();
        let decisive = matches!(self.phase, Phase::AwaitResult);
        if decisive {
            proxy_entry(
                self.signals.snapshot(),
                self.script.borrow().released.load(Ordering::Acquire),
                pending,
            )?;
        }
        let main = self.dispatcher.drain_main();
        self.owner.proxy_wake_up(event_loop);
        if decisive {
            ensure!(
                !event_loop.exiting(),
                "proxy boundary exited before result publication"
            );
            ensure!(
                checkpoint_ready(8, self.signals.snapshot())?,
                "result callback did not commit at proxy boundary"
            );
            ensure!(
                self.signals.callback_thread.get() == Some(thread::current().id()),
                "proxy result ran off-thread"
            );
            let mut evidence = self.evidence.borrow_mut();
            evidence.result_proxy_callback = Some(evidence.proxy_callbacks);
            evidence.result_proxy_witness = Some(json!({
                "pending_bit_consumed_before_runtime":pending,
                "script_released_off_thread":self.script.borrow().released.load(Ordering::Acquire),
                "callback_thread":format!("{:?}", self.signals.callback_thread.get()),
                "ui_thread":format!("{:?}", thread::current().id()),
                "after_runtime_counts":counts(self.signals.snapshot()),
                "binding":format!("{:?}", self.binding()?),
            }));
            drop(evidence);
            self.phase = Phase::Frame {
                checkpoint: 8,
                presented: None,
            };
            self.redraw()?;
            self.evidence.borrow_mut().result_redraw_requested = true;
        }
        // Inputs and the accepted result request their own frames. Cancellation-exit wakes
        // advance owner maintenance without manufacturing visible progress or another redraw.
        Ok(main)
    }
}

impl<F> ApplicationHandler for Probe<F>
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
{
    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        if self.terminal(event_loop) {
            return;
        }
        self.owner.new_events(event_loop, cause);
        self.finish(event_loop, None);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        self.record_native_event(event_loop, "resumed-before-owner");
        self.owner.resumed(event_loop);
        self.record_native_event(event_loop, "resumed-after-owner");
        self.finish(event_loop, None);
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        self.record_native_event(event_loop, "can-create-surfaces-before-owner");
        self.owner.can_create_surfaces(event_loop);
        self.record_native_event(event_loop, "can-create-surfaces-after-owner");
        self.finish(event_loop, None);
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        self.evidence.borrow_mut().proxy_callbacks += 1;
        match self.service_proxy(event_loop) {
            Ok(main) => {
                self.finish(event_loop, Some(main));
            }
            Err(error) => {
                record_failure(&self.evidence, format!("{error:#}"));
                event_loop.exit();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        let idle = if !matches!(self.phase, Phase::AwaitResult) {
            self.dispatcher.take_wake();
            let main = self.dispatcher.drain_main();
            self.owner.about_to_wait(event_loop);
            self.finish(event_loop, Some(main))
        } else {
            self.finish(event_loop, None)
        };
        if idle && matches!(self.phase, Phase::AwaitIdle) && !event_loop.exiting() {
            self.phase = Phase::AwaitResult;
            self.evidence.borrow_mut().idle_entries += 1;
            if let Err(error) = self.script.borrow_mut().signal_idle() {
                record_failure(&self.evidence, format!("{error:#}"));
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        native: WindowId,
        event: WindowEvent,
    ) {
        if self.terminal(event_loop) {
            return;
        }
        let observed = match &event {
            WindowEvent::RedrawRequested => Some("redraw"),
            WindowEvent::Occluded(true) => Some("occluded"),
            WindowEvent::Occluded(false) => Some("unoccluded"),
            WindowEvent::Focused(true) => Some("focused"),
            WindowEvent::Focused(false) => Some("unfocused"),
            WindowEvent::SurfaceResized(_) => Some("surface-resized"),
            _ => None,
        };
        if let Some(event) = observed {
            self.record_native_event(event_loop, event);
        }
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        if matches!(self.phase, Phase::AwaitIdle | Phase::AwaitResult) && redraw {
            record_failure(
                &self.evidence,
                "unexpected redraw before the decisive result proxy",
            );
            event_loop.exit();
            return;
        }
        if matches!(event, WindowEvent::CloseRequested) && !matches!(self.phase, Phase::Closing) {
            record_failure(&self.evidence, "Window closed before checkpoint ten");
            event_loop.exit();
            return;
        }
        let before = self.gpu.borrow().frames.len();
        self.owner.window_event(event_loop, native, event);
        if observed.is_some() {
            self.record_native_event(event_loop, "window-event-after-owner");
        }
        if redraw {
            self.evidence.borrow_mut().native_redraws += 1;
            let after = self.gpu.borrow().frames.len();
            let result = (|| -> Result<()> {
                ensure!(
                    after <= before + 1,
                    "one native redraw presented multiple frames"
                );
                if after == before + 1 {
                    let Phase::Frame {
                        checkpoint,
                        presented,
                    } = self.phase
                    else {
                        anyhow::bail!("normal presentation after close fence");
                    };
                    let frame_id = self.gpu.borrow().frames[before].frame_id;
                    {
                        let mut state = self.gpu.borrow_mut();
                        let frame = &mut state.frames[before];
                        ensure!(
                            frame.flat_scene_ops.is_none()
                                && frame.chunk_manifest_entries.is_some()
                                && frame.chunk_manifest_ops.is_some(),
                            "frame bypassed authoritative manifest"
                        );
                        frame.role = if presented.is_some() {
                            FrameRole::ExtraRedraw
                        } else if checkpoint == 0 {
                            FrameRole::Startup
                        } else {
                            FrameRole::Requested
                        };
                    }
                    self.inspect_frame(checkpoint, frame_id)?;
                    self.phase = Phase::Frame {
                        checkpoint,
                        presented: presented.or(Some(frame_id)),
                    };
                }
                Ok(())
            })();
            if let Err(error) = result {
                record_failure(&self.evidence, format!("{error:#}"));
                event_loop.exit();
                return;
            }
        }
        self.finish(event_loop, None);
    }

    fn device_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        device: Option<DeviceId>,
        event: DeviceEvent,
    ) {
        if self.terminal(event_loop) {
            return;
        }
        self.owner.device_event(event_loop, device, event);
        self.finish(event_loop, None);
    }

    fn suspended(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        self.owner.suspended(event_loop);
        self.finish(event_loop, None);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        self.owner.destroy_surfaces(event_loop);
        self.finish(event_loop, None);
    }

    fn memory_warning(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.terminal(event_loop) {
            return;
        }
        self.owner.memory_warning(event_loop);
        self.finish(event_loop, None);
    }
}

struct MainWake(thread::Thread);
impl Wake for MainWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

#[derive(Default, Serialize)]
struct Finalization {
    startup_committed: bool,
    startup_diagnostics: Option<Value>,
    lifecycle_exited: bool,
    lifecycle_terminal: Option<&'static str>,
    lifecycle_failure: Option<String>,
    script_joined: bool,
    executor_drained: bool,
    dispatcher_idle: bool,
    background_remaining: usize,
    proxy_disabled: bool,
    retained: bool,
}

fn startup_diagnostics<F>(
    outcome: Option<&NativeInitialWindowStartupOutcome<F, Startup>>,
    failure: Option<fret_host_winit::NativeInitialWindowFailure>,
) -> Value {
    // Inspect only closed errors and native disposition; author values/continuations stay owned.
    let disposition = match outcome {
        Some(NativeInitialWindowStartupOutcome::Uncalled {
            failure, cleanup, ..
        }) => json!({
            "kind":"Uncalled", "failure":format!("{failure:?}"),
            "cleanup":format!("{cleanup:?}")
        }),
        Some(NativeInitialWindowStartupOutcome::Completed { value, cleanup }) => {
            let publication = match value {
                LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
                    json!({"kind":"Committed", "windows":windows.len()})
                }
                LifecycleInitialWindowStaticOpenOutcome::Rejected { error, .. } => {
                    json!({"kind":"Rejected", "error":format!("{error:?}")})
                }
                LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                    windows,
                    error,
                    ..
                } => json!({
                    "kind":"RecoveryRequired", "windows":windows.len(),
                    "error":format!("{error:?}")
                }),
            };
            json!({"kind":"Completed", "cleanup":format!("{cleanup:?}"), "publication":publication})
        }
        Some(NativeInitialWindowStartupOutcome::Panicked { cleanup }) => {
            json!({"kind":"Panicked", "cleanup":format!("{cleanup:?}")})
        }
        None => json!({"kind":"Missing"}),
    };
    json!({
        "owner_failure":failure.map(|failure| format!("{failure:?}")),
        "outcome":disposition
    })
}

fn finalize_lifecycle(
    lifecycle: Lifecycle,
    dispatcher: &ProbeDispatcher,
    deadline: Instant,
    result: &mut Finalization,
) {
    let mut exit = lifecycle.begin_final_exit();
    loop {
        match exit.poll() {
            LifecycleFinalExitOutcome::Exited => {
                result.lifecycle_exited = true;
                result.lifecycle_terminal = Some("Exited");
                break;
            }
            LifecycleFinalExitOutcome::Pending { first_failure, .. } => {
                if let Some(failure) = first_failure {
                    result
                        .lifecycle_failure
                        .get_or_insert_with(|| format!("{failure:?}"));
                }
                if Instant::now() >= deadline {
                    result
                        .lifecycle_failure
                        .get_or_insert_with(|| "final exit deadline".into());
                    result.retained = true;
                    result.lifecycle_terminal = Some("PendingAtDeadline");
                    std::mem::forget(exit);
                    break;
                }
                dispatcher.drain_main();
                thread::park_timeout(Duration::from_millis(5));
            }
            LifecycleFinalExitOutcome::ExitedWithFailure { first_failure, .. } => {
                result.lifecycle_terminal = Some("ExitedWithFailure");
                result
                    .lifecycle_failure
                    .get_or_insert_with(|| format!("{first_failure:?}"));
                break;
            }
            LifecycleFinalExitOutcome::RetainedAtProcessBoundary { first_failure, .. } => {
                result.lifecycle_terminal = Some("RetainedAtProcessBoundary");
                result
                    .lifecycle_failure
                    .get_or_insert_with(|| format!("{first_failure:?}"));
                result.retained = true;
                break;
            }
        }
    }
}

pub(crate) fn run(args: Args) -> Result<()> {
    ensure!(
        args.bundled_fonts
            && args.mounted_elements.is_none()
            && !args.direct_compact_reference
            && args.heap_profile.is_none(),
        "native validation requires its fixed bundled-font workload"
    );
    ensure!(
        (1..=300).contains(&args.timeout_secs),
        "timeout must be 1..=300 seconds"
    );
    crate::font_environment::validate_request(true, args.diagnostics)?;
    let output = args
        .output
        .as_ref()
        .map(|path| OpenOptions::new().create_new(true).write(true).open(path))
        .transpose()?;
    let event_loop = EventLoop::new()
        .context("managed validation requires an admitted drawable native console")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()?;
    let proxy = ProxyWake::new(event_loop.create_proxy());
    let dispatcher =
        ProbeDispatcher::new(runtime.handle().clone(), Waker::from(Arc::clone(&proxy)));
    let spawner = Arc::new(TokioSpawner::new(runtime.handle().clone()));
    let evidence = Rc::new(RefCell::new(Evidence::default()));
    let script = Rc::new(RefCell::new(ScriptRelease::default()));
    let gpu = Rc::new(RefCell::new(ProbeState::default()));
    gpu.borrow_mut().native_acquire_trace = Some(Default::default());
    let signals = Rc::new(Signals::default());
    let workbench = Rc::new(WorkloadSignals::default());
    let application = AppWindowId::from(KeyData::from_ffi(0x26_a511));
    let deadline = Instant::now() + Duration::from_secs(args.timeout_secs);
    let mut terminal = Finalization::default();
    let execution = (|| -> Result<Lifecycle> {
        let (sender, completions) = mpsc::channel();
        let lifecycle = ApplicationLifecycleBootstrap::new_with_execution_ports(
            NativeLifecyclePort::new(),
            dispatcher.clone(),
            spawner.clone(),
        )
        .attach_ui()
        .map_err(|rejected| {
            let reason = format!("{:?}", rejected.error());
            std::mem::forget(rejected);
            anyhow::anyhow!(
                "native validation UI attachment rejected: {reason}; original bootstrap retained"
            )
        })?;
        let root = ManagedValidation::new(Rc::clone(&signals), Rc::clone(&workbench));
        let request = LifecycleWindowRequest::new(
            application,
            ScopeKey::from_u128(0x26_a511),
            "managed validation",
            None,
        );
        let backend = ObservedBootstrap {
            state: Rc::clone(&gpu),
            completions: sender,
            diagnostics: args.diagnostics,
            bundled_fonts: true,
            direct_compact_reference: false,
            unrelated_image: None,
        };
        let (mut app, startup) = NativeLifecycleApplication::new(
            lifecycle,
            vec![NativeLifecycleInitialWindow::new(
                application,
                WindowAttributes::default()
                    .with_title("Fret managed validation")
                    .with_visible(!args.hidden)
                    .with_surface_size(LogicalSize::new(640.0, 480.0)),
            )],
            backend,
            move |lifecycle: &mut Lifecycle, targets: &[NativeInitialWindowTarget]| {
                let value = lifecycle.open_initial_window_static_batch(
                    LifecycleInitialWindowRequest::new(request, root),
                    |cx| {
                        let window = cx.window(0).expect("one staged validation Window");
                        let root = cx
                            .take_static_roots::<LifecycleInitialWindowRequest<ManagedValidation>>()
                            .expect("the original concrete validation root");
                        let (port, authorization) = cx
                            .take_port_and_ui_authorization()
                            .expect("one initial authorization");
                        port.ui_mut()
                            .publish_initial_window_static_batch(
                                authorization,
                                InitialWindowUiBatchMember::new(
                                    window.platform_window(),
                                    targets[0].bounds,
                                    "managed validation",
                                    root,
                                ),
                                false,
                            )
                            .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_a511))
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
        .map_err(|rejected| {
            let reason = rejected.reason;
            std::mem::forget(rejected);
            anyhow::anyhow!(
                "native validation constructor rejected: {reason:?}; original custody retained"
            )
        })?;
        app.set_frame_timings_enabled(args.diagnostics);
        let handler = Probe {
            owner: NativeEventLoopOwner::new(app),
            application,
            gpu: Rc::clone(&gpu),
            signals: Rc::clone(&signals),
            workbench: Rc::clone(&workbench),
            completions,
            dispatcher: Arc::clone(&dispatcher),
            spawner: Arc::clone(&spawner),
            proxy: Arc::clone(&proxy),
            script: Rc::clone(&script),
            evidence: Rc::clone(&evidence),
            phase: Phase::Frame {
                checkpoint: 0,
                presented: None,
            },
            deadline,
            dense_renders: None,
            old_gates_released: false,
        };
        if let Err(error) = event_loop.run_app(handler) {
            record_failure(&evidence, format!("native run_app: {error}"));
        }
        let startup_result = startup.take();
        terminal.startup_diagnostics = Some(startup_diagnostics(
            startup_result.as_ref(),
            startup.failure(),
        ));
        terminal.startup_committed = matches!(&startup_result,
            Some(NativeInitialWindowStartupOutcome::Completed {
                value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
                cleanup: NativeInitialWindowCleanup::Released,
            }) if windows.len() == 1 && windows[0].platform_window() == application);
        if !terminal.startup_committed {
            record_failure(
                &evidence,
                "startup did not return the original committed/released Window",
            );
            std::mem::forget(startup_result);
        }
        let owner = startup
            .take_owner()
            .context("native runner did not hand back original owner")?;
        owner.into_lifecycle().map_err(|owner| {
            std::mem::forget(owner);
            anyhow::anyhow!("original native custody could not enter final exit")
        })
    })();
    let cleanup_deadline = Instant::now() + CLEANUP_LIMIT;
    match script.borrow_mut().join(cleanup_deadline) {
        Ok(()) => {}
        Err(error) => {
            terminal.retained = true;
            record_failure(&evidence, format!("{error:#}"));
        }
    }
    terminal.script_joined = script.borrow().joined;
    match execution {
        Ok(lifecycle) => {
            finalize_lifecycle(lifecycle, &dispatcher, cleanup_deadline, &mut terminal)
        }
        Err(error) => {
            terminal.retained = true;
            record_failure(&evidence, format!("{error:#}"));
        }
    }
    let waker = Waker::from(Arc::new(MainWake(thread::current())));
    match spawner.begin_close() {
        Ok(drain) => {
            let mut drain = Box::pin(drain);
            loop {
                match drain.as_mut().poll(&mut TaskContext::from_waker(&waker)) {
                    Poll::Ready(Ok(())) => {
                        terminal.executor_drained = true;
                        break;
                    }
                    Poll::Ready(Err(error)) => {
                        record_failure(&evidence, format!("Tokio drain: {error}"));
                        break;
                    }
                    Poll::Pending if Instant::now() < cleanup_deadline => {
                        thread::park_timeout(Duration::from_millis(5))
                    }
                    Poll::Pending => {
                        terminal.retained = true;
                        std::mem::forget(drain);
                        record_failure(&evidence, "Tokio drain deadline");
                        break;
                    }
                }
            }
        }
        Err(error) => record_failure(&evidence, format!("Tokio drain claim: {error}")),
    }
    dispatcher.close();
    while dispatcher.outstanding_background() != 0 && Instant::now() < cleanup_deadline {
        thread::park_timeout(Duration::from_millis(5));
    }
    terminal.background_remaining = dispatcher.outstanding_background();
    terminal.dispatcher_idle = dispatcher.is_idle() && !dispatcher.failed();
    if terminal.script_joined && terminal.executor_drained && terminal.background_remaining == 0 {
        proxy.disable();
        terminal.proxy_disabled = true;
    } else {
        terminal.retained = true;
    }
    if dispatcher.failed() || proxy.failed.load(Ordering::SeqCst) {
        record_failure(
            &evidence,
            "native notification/dispatcher failure during cleanup",
        );
        terminal.retained = true;
    }
    if let Some(failure) = terminal.lifecycle_failure.as_ref() {
        record_failure(&evidence, failure.clone());
    }
    let snapshot = signals.snapshot();
    let final_counts = counts(snapshot);
    let state = gpu.borrow();
    let proof = evidence.borrow();
    let success = proof.first_failure.is_none()
        && state.failure.is_none()
        && proof.checkpoints.len() == 10
        && proof.window_closed
        && proof.sibling_capture_destruction_observed
        && proof.idle_entries > 0
        && proof.result_proxy_callback.is_some()
        && proof.result_redraw_requested
        && final_counts == [4, 4, 1, 1, 4, 4, 1, 1]
        && snapshot.root_dropped == 1
        && snapshot.accepted_callbacks == 1
        && snapshot.stale_callbacks == 0
        && terminal.startup_committed
        && terminal.lifecycle_exited
        && terminal.lifecycle_failure.is_none()
        && terminal.script_joined
        && terminal.executor_drained
        && terminal.dispatcher_idle
        && terminal.proxy_disabled
        && !terminal.retained
        && !proxy.failed.load(Ordering::SeqCst)
        && spawner.retained_driver_count() == 0
        && state.surface_creations == 1
        && state.releases_started == 1
        && state.releases_acknowledged == 1
        && state.all_frames_complete();
    let report = json!({
        "kind":"native-managed-validation-v1", "success":success,
        "workload":"connected-managed-validation", "actual_os_surface":state.surface_creations == 1,
        "single_tokio_worker":true, "script_input":"portable pointer through original native owner",
        "script_worker":"one bounded gate-release thread, joined independently",
        "window_close_is_sibling_task_barrier":false,
        "receipt_limits":"Window/root release, App-domain sibling capture destruction, lifecycle final exit, Tokio drain and dispatcher quiescence are distinct facts",
        "proof":&*proof,"terminal":terminal,"final_counts":final_counts,
        "root_dropped":snapshot.root_dropped,"stale_callbacks":snapshot.stale_callbacks,
        "accepted_callbacks":snapshot.accepted_callbacks,"local_updates":workbench.local_updates.get(),
        "adapter":state.adapter,"frames":state.frames,"font_environment":state.font_environment,
        "native_acquire_trace":state.native_acquire_trace,
        "font_resolution":state.font_resolution,"backend_failure":state.failure,
        "surface_creations":state.surface_creations,"release_acknowledgements":state.releases_acknowledged,
        "native_pixels_compared":false,"independent_pixels":"separate offscreen literal control",
        "performance_verdict":false,"memory_verdict":false
    });
    if terminal.retained || !terminal.executor_drained || terminal.background_remaining != 0 {
        // Decide retention before fallible evidence I/O; shutdown cannot invent missing receipts.
        std::mem::forget(runtime);
    }
    if let Some(file) = output {
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, &report)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    } else {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    ensure!(
        success,
        "native managed validation failed; original failure and custody recorded"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use winit::event_loop::EventLoopProxyProvider;

    #[test]
    fn startup_diagnostics_preserve_typed_failure_without_consuming_author_custody() {
        struct Retained(Arc<AtomicUsize>);
        impl Drop for Retained {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let outcome = NativeInitialWindowStartupOutcome::<_, Startup>::Uncalled {
            continuation: Retained(Arc::clone(&drops)),
            failure: fret_host_winit::NativeInitialWindowFailure::TargetInstall,
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
        };
        let diagnostics = startup_diagnostics(
            Some(&outcome),
            Some(fret_host_winit::NativeInitialWindowFailure::TargetBootstrap),
        );
        assert_eq!(diagnostics["owner_failure"], "TargetBootstrap");
        assert_eq!(diagnostics["outcome"]["failure"], "TargetInstall");
        assert_eq!(diagnostics["outcome"]["cleanup"], "RetainedForRecovery");
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(outcome);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[derive(Debug, Default)]
    struct Notifications(AtomicUsize);
    impl EventLoopProxyProvider for Notifications {
        fn wake_up(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn proxy_guard_releases_target_and_ignores_late_wakers_without_an_os_loop() {
        let target = Arc::new(Notifications::default());
        let weak = Arc::downgrade(&target);
        let guard = ProxyWake::new(EventLoopProxy::new(target.clone()));
        let waker = Waker::from(Arc::clone(&guard));
        waker.wake_by_ref();
        assert_eq!(target.0.load(Ordering::SeqCst), 1);
        guard.disable();
        waker.wake_by_ref();
        assert_eq!(target.0.load(Ordering::SeqCst), 1);
        drop(target);
        assert!(
            weak.upgrade().is_none(),
            "a retained Waker must not pin the disabled target"
        );
        assert!(!guard.failed.load(Ordering::SeqCst));
    }

    #[test]
    fn decisive_idle_wait_has_only_the_overall_deadline() {
        let deadline = Instant::now() + Duration::from_secs(30);
        assert_eq!(
            idle_flow(
                ControlFlow::Wait,
                deadline,
                &MainDrain {
                    remaining: false,
                    next_deadline: None
                }
            )
            .unwrap(),
            ControlFlow::WaitUntil(deadline)
        );
        assert!(
            idle_flow(
                ControlFlow::Wait,
                deadline,
                &MainDrain {
                    remaining: true,
                    next_deadline: None
                }
            )
            .is_err()
        );
        assert!(
            idle_flow(
                ControlFlow::Wait,
                deadline,
                &MainDrain {
                    remaining: false,
                    next_deadline: Some(Instant::now())
                }
            )
            .is_err()
        );
    }

    #[test]
    fn preparing_idle_preserves_owner_yield_main_work_and_earlier_deadlines() {
        let deadline = Instant::now() + Duration::from_secs(30);
        let earlier = deadline - Duration::from_secs(10);
        let empty = MainDrain {
            remaining: false,
            next_deadline: None,
        };
        assert_eq!(
            prepare_idle_flow(ControlFlow::Poll, deadline, &empty),
            (ControlFlow::Poll, false)
        );
        assert_eq!(
            prepare_idle_flow(
                ControlFlow::Wait,
                deadline,
                &MainDrain {
                    remaining: true,
                    next_deadline: None
                }
            ),
            (ControlFlow::Poll, false)
        );
        assert_eq!(
            prepare_idle_flow(ControlFlow::WaitUntil(earlier), deadline, &empty),
            (ControlFlow::WaitUntil(earlier), false)
        );
        assert_eq!(
            prepare_idle_flow(
                ControlFlow::Wait,
                deadline,
                &MainDrain {
                    remaining: false,
                    next_deadline: Some(earlier)
                }
            ),
            (ControlFlow::WaitUntil(earlier), false)
        );
        assert_eq!(
            prepare_idle_flow(ControlFlow::Wait, deadline, &empty),
            (ControlFlow::WaitUntil(deadline), true)
        );
        assert!(idle_flow(ControlFlow::Poll, deadline, &empty).is_err());
        assert!(idle_flow(ControlFlow::WaitUntil(earlier), deadline, &empty).is_err());
    }

    #[test]
    fn proxy_proof_rejects_early_callback_and_uncomputed_result() {
        let mut snapshot = Signals::default().snapshot();
        snapshot.generation = 3;
        snapshot.status = Status::Pending;
        snapshot.future_dropped = 3;
        assert!(proxy_entry(snapshot, true, true).is_err());
        snapshot.future_computed = 1;
        assert!(proxy_entry(snapshot, true, true).is_ok());
        snapshot.callbacks = 1;
        assert!(proxy_entry(snapshot, true, true).is_err());
        snapshot.callbacks = 0;
        assert!(proxy_entry(snapshot, true, false).is_err());
        assert!(proxy_entry(snapshot, false, true).is_err());
    }
}
