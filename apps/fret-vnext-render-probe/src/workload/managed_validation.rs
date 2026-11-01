//! Internal connected workload using an Entity-owned Task and fixture-controlled progress gates.
//! Observations contain no Entity, Task, result callback, or authoritative authoring state.

use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use fret_core::Color;
use fret_runtime::{Entity, Task, UpdateCx};
use fret_ui::{
    ActionFailure, ActivateOutcome, EitherElement, IntoElement, ParentElement, View, ViewCx,
};
use fret_ui_primitives::{column, container, pressable, text};

use super::{Workbench, WorkloadSignals, fixed_height};

pub(crate) const CONTROLS_HEIGHT: f32 = 160.0;
pub(crate) const WORKBENCH_ROWS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Idle,
    Pending,
    Cancelled,
    Valid(usize),
}

impl Status {
    fn label(self) -> String {
        match self {
            Self::Idle => "Validation: Idle".into(),
            Self::Pending => "Validation: Pending".into(),
            Self::Cancelled => "Validation: Cancelled".into(),
            Self::Valid(characters) => format!("Validation: Valid {characters}"),
        }
    }

    fn color(self) -> Color {
        Color::from_srgb_hex_rgb(match self {
            Self::Idle => 0x334155,
            Self::Pending => 0xc49a36,
            Self::Cancelled => 0xc56363,
            Self::Valid(_) => 0x3dbb99,
        })
    }
}

#[derive(Default)]
pub(crate) struct Signals {
    pub generation: Cell<u64>,
    pub status: Cell<Status>,
    pub starts: Cell<u64>,
    pub superseded: Cell<u64>,
    pub cancels: Cell<u64>,
    pub callbacks: Cell<u64>,
    pub accepted_callbacks: Cell<u64>,
    pub stale_callbacks: Cell<u64>,
    pub callback_thread: Cell<Option<std::thread::ThreadId>>,
    pub view_renders: Cell<u64>,
    // Root destructor observation only; asynchronous driver exit is a separate owner boundary.
    pub root_dropped: Cell<u64>,
    pub control: Arc<ThreadControl>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub generation: u64,
    pub status: Status,
    pub starts: u64,
    pub superseded: u64,
    pub cancels: u64,
    pub callbacks: u64,
    pub accepted_callbacks: u64,
    pub stale_callbacks: u64,
    pub view_renders: u64,
    pub root_dropped: u64,
    pub future_started: usize,
    pub future_dropped: usize,
    pub future_computed: usize,
}

impl Signals {
    /// Copy observations only; independently loaded counters do not prove quiescence.
    pub(crate) fn snapshot(&self) -> Snapshot {
        let (future_started, future_dropped, future_computed) = self.control.future_counts();
        Snapshot {
            generation: self.generation.get(),
            status: self.status.get(),
            starts: self.starts.get(),
            superseded: self.superseded.get(),
            cancels: self.cancels.get(),
            callbacks: self.callbacks.get(),
            accepted_callbacks: self.accepted_callbacks.get(),
            stale_callbacks: self.stale_callbacks.get(),
            view_renders: self.view_renders.get(),
            root_dropped: self.root_dropped.get(),
            future_started,
            future_dropped,
            future_computed,
        }
    }

    pub(crate) fn gate_count(&self) -> usize {
        self.control.gate_count()
    }

    pub(crate) fn release_gate(&self, index: usize) -> bool {
        self.control.release_gate(index)
    }
}

#[derive(Default)]
pub(crate) struct ThreadControl {
    gates: Mutex<Vec<Arc<Gate>>>,
}

impl ThreadControl {
    fn next_gate(&self) -> Arc<Gate> {
        let gate = Arc::new(Gate::default());
        self.gates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Arc::clone(&gate));
        gate
    }

    fn gate(&self, index: usize) -> Option<Arc<Gate>> {
        self.gates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(index)
            .cloned()
    }

    pub(crate) fn gate_count(&self) -> usize {
        self.gates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// Release one zero-based request's gate; this never supplies a validation result.
    pub(crate) fn release_gate(&self, index: usize) -> bool {
        let Some(gate) = self.gate(index) else {
            return false;
        };
        let waker = {
            let mut state = gate
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.released = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        true
    }

    fn future_counts(&self) -> (usize, usize, usize) {
        self.gates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .fold((0, 0, 0), |(started, dropped, computed), gate| {
                (
                    started + gate.started.load(Ordering::Acquire),
                    dropped + gate.dropped.load(Ordering::Acquire),
                    computed + gate.computed.load(Ordering::Acquire),
                )
            })
    }
}

#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
    started: AtomicUsize,
    dropped: AtomicUsize,
    computed: AtomicUsize,
}

#[derive(Default)]
struct GateState {
    released: bool,
    waker: Option<Waker>,
}

struct GateWait(Arc<Gate>);

impl Future for GateWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let next = cx.waker().clone();
        let (released, previous) = {
            // Checking release and registering the waiter share the release_gate() lock.
            let mut state = self
                .0
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.released {
                (true, state.waker.take())
            } else {
                (false, state.waker.replace(next))
            }
        };
        drop(previous);
        if released {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

struct CapturedInput {
    input: String,
    gate: Arc<Gate>,
}

impl Drop for CapturedInput {
    fn drop(&mut self) {
        let waker = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .waker
            .take();
        // Do not let the observer retain an executor waker after cancellation or completion.
        drop(waker);
        drop(std::mem::take(&mut self.input));
        self.gate.dropped.fetch_add(1, Ordering::Release);
    }
}

struct ValidationResult {
    generation: u64,
    characters: usize,
}

pub(crate) struct ManagedValidation {
    workbench: Option<Entity<Workbench>>,
    controls: Option<Entity<ValidationControls>>,
    workbench_signals: Rc<WorkloadSignals>,
    signals: Rc<Signals>,
}

impl ManagedValidation {
    pub(crate) fn new(signals: Rc<Signals>, workbench_signals: Rc<WorkloadSignals>) -> Self {
        signals.generation.set(0);
        signals.status.set(Status::Idle);
        signals.accepted_callbacks.set(0);
        Self {
            workbench: None,
            controls: None,
            workbench_signals,
            signals,
        }
    }
}

// Task updates belong to this sibling placement, so they never rebuild the dense Workbench.
struct ValidationControls {
    signals: Rc<Signals>,
    input: String,
    generation: u64,
    task: Option<Task>,
    status: Status,
    accepted: u64,
}

impl ValidationControls {
    fn new(signals: Rc<Signals>) -> Self {
        let view = Self {
            signals,
            input: "checked".into(),
            generation: 0,
            task: None,
            status: Status::Idle,
            accepted: 0,
        };
        view.observe();
        view
    }

    fn observe(&self) {
        self.signals.generation.set(self.generation);
        self.signals.status.set(self.status);
        self.signals.accepted_callbacks.set(self.accepted);
    }

    fn start(&mut self, cx: &mut UpdateCx<'_, Self>) -> Result<ActivateOutcome, ActionFailure> {
        let generation = self.generation.checked_add(1).ok_or_else(|| {
            ActionFailure::new(
                "probe.validation.generation",
                "Validation generation exhausted",
            )
        })?;
        if let Some(previous) = self.task.take() {
            previous.cancel();
            self.signals
                .superseded
                .set(self.signals.superseded.get() + 1);
        }
        self.generation = generation;
        self.status = Status::Idle;
        self.observe();
        // Construct the capture before submission, so even an unpolled cancellation drops it.
        let captured = CapturedInput {
            input: self.input.clone(),
            gate: self.signals.control.next_gate(),
        };
        let future = async move {
            captured.gate.started.fetch_add(1, Ordering::Release);
            GateWait(Arc::clone(&captured.gate)).await;
            let result = ValidationResult {
                generation,
                characters: captured.input.chars().count(),
            };
            captured.gate.computed.fetch_add(1, Ordering::Release);
            drop(captured);
            result
        };
        let task = cx
            .task("probe.validation", future, |view, result, _cx| {
                view.signals
                    .callback_thread
                    .set(Some(std::thread::current().id()));
                view.signals.callbacks.set(view.signals.callbacks.get() + 1);
                if view.generation != result.generation
                    || view.status != Status::Pending
                    || view.task.is_none()
                {
                    view.signals
                        .stale_callbacks
                        .set(view.signals.stale_callbacks.get() + 1);
                    return;
                }
                view.status = Status::Valid(result.characters);
                view.accepted += 1;
                view.task.take();
                view.observe();
            })
            .map_err(ActionFailure::from_task_error)?;
        self.task = Some(task);
        self.status = Status::Pending;
        self.signals.starts.set(self.signals.starts.get() + 1);
        self.observe();
        Ok(ActivateOutcome::none())
    }
}

impl Drop for ManagedValidation {
    fn drop(&mut self) {
        self.signals
            .root_dropped
            .set(self.signals.root_dropped.get() + 1);
    }
}

impl Drop for ValidationControls {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.cancel();
        }
    }
}

fn status_marker(status: Status) -> impl IntoElement {
    container()
        .layout(fixed_height(40.0))
        .background(status.color())
        .test_id("probe.validation.status-marker")
        .child(
            text(status.label())
                .color(Color::from_srgb_hex_rgb(0xffffff))
                .test_id("probe.validation.status"),
        )
}

impl View for ValidationControls {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.observe();
        column()
            .layout(fixed_height(CONTROLS_HEIGHT - 40.0))
            .children((
                pressable()
                    .layout(fixed_height(40.0))
                    .test_id("probe.validation.start")
                    .on_activate(cx.listener(|view, _, cx| view.start(cx)))
                    .child(text("Start validation")),
                pressable()
                    .layout(fixed_height(40.0))
                    .test_id("probe.validation.cancel")
                    .on_activate(cx.listener(|view, _, _cx| {
                        if let Some(task) = view.task.take() {
                            task.cancel();
                            view.status = Status::Cancelled;
                            view.signals.cancels.set(view.signals.cancels.get() + 1);
                            view.observe();
                        }
                        Ok(ActivateOutcome::none())
                    }))
                    .child(text("Cancel validation")),
                status_marker(self.status),
            ))
    }
}

impl View for ManagedValidation {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.signals
            .view_renders
            .set(self.signals.view_renders.get() + 1);
        let create = if self.workbench.is_some() {
            EitherElement::left(
                container()
                    .layout(fixed_height(40.0))
                    .child(text("Workbench ready")),
            )
        } else {
            EitherElement::right(
                pressable()
                    .layout(fixed_height(40.0))
                    .test_id("probe.validation.create-workbench")
                    .on_activate(cx.listener(|view, _, cx| {
                        if view.workbench.is_none() {
                            let workbench = Workbench {
                                rows: WORKBENCH_ROWS,
                                signals: Rc::clone(&view.workbench_signals),
                                panel: None,
                                overlay_panel: None,
                                global_panel: None,
                                virtual_panel: None,
                                scene_revision: 0,
                                draft: String::new(),
                            };
                            let workbench = cx.try_new_entity(workbench).map_err(|failure| {
                                ActionFailure::from_entity_error(failure.into_parts().0)
                            })?;
                            let controls = cx
                                .try_new_entity(ValidationControls::new(Rc::clone(&view.signals)))
                                .map_err(|failure| {
                                    ActionFailure::from_entity_error(failure.into_parts().0)
                                })?;
                            // Publish both handles only after both Entity creations succeed.
                            view.workbench = Some(workbench);
                            view.controls = Some(controls);
                        }
                        Ok(ActivateOutcome::none())
                    }))
                    .child(text("Create workbench")),
            )
        };
        let validation = if let Some(controls) = &self.controls {
            EitherElement::left(controls.clone())
        } else {
            // Before creation, render the identical idle bands without executable callbacks.
            EitherElement::right(
                column()
                    .layout(fixed_height(CONTROLS_HEIGHT - 40.0))
                    .children((
                        pressable()
                            .layout(fixed_height(40.0))
                            .enabled(false)
                            .test_id("probe.validation.start")
                            .child(text("Start validation")),
                        pressable()
                            .layout(fixed_height(40.0))
                            .enabled(false)
                            .test_id("probe.validation.cancel")
                            .child(text("Cancel validation")),
                        status_marker(Status::Idle),
                    )),
            )
        };
        // The outer create band is 40px; the sibling controls occupy the next 120px.
        let controls = column()
            .layout(fixed_height(CONTROLS_HEIGHT))
            .children((create, validation));
        container()
            .fill()
            .background(Color::from_srgb_hex_rgb(0x171b24))
            .test_id("probe.validation.root")
            .child(
                column()
                    .fill()
                    .child(controls)
                    .optional_child(self.workbench.clone()),
            )
    }
}
