//! Ordered native frame composition over the shared runtime lifecycle.
//!
//! This module keeps the public host loop small: callers enqueue already-translated portable
//! events and drive one exact lifecycle Window. The implementation owns bounded input, runtime,
//! publication, render, present, completion, and recovery-safe-point ordering.

use std::any::Any;
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU64;
use std::panic::{AssertUnwindSafe, catch_unwind};

use fret_core::Event;
use fret_render::RenderBackend;
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, LifecycleWindowEventOutcome, LifecycleWindowFrameOutcome,
    LifecycleWindowId, LifecycleWindowPresentOutcome, LifecycleWindowPresentation,
    LifecycleWindowRenderOutcome, LifecycleWindowTargetAccessError,
};
use fret_runtime::platform_completion::{PlatformCompletionPayload, RejectedPlatformCompletion};
use fret_runtime::recovery::{RecoveryMode, RecoveryTarget};
use fret_runtime::restart::UiWindowExecutionPhase;
use fret_ui::publication::WindowUiFrameCosts;

use crate::frame::{
    NativeFrameDriver, NativeFrameError, NativeFramePhase, NativeFramePort,
    NativeFrameRenderOutcome, NativeFrameReport, NativeFrameTimings,
};
use crate::lifecycle_port::PORT_BACKEND_HEALTH;
use crate::lifecycle_port::{NativeLifecyclePort, NativeWindowPresentation};

/// Code-free failure produced while composing one lifecycle-owned native frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeLifecycleFrameFailure {
    WindowRejected,
    RebindRequired,
    RecoveryRequired,
    MissingPresentation,
    FrameSequenceExhausted,
}

/// Completed native lifecycle frame and its next-turn scheduling disposition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeLifecycleFrameOutcome {
    report: NativeFrameReport,
    frame_sequence: u64,
    needs_redraw: bool,
    needs_poll: bool,
    dropped_stale_completions: usize,
}

impl NativeLifecycleFrameOutcome {
    pub const fn report(self) -> NativeFrameReport {
        self.report
    }

    pub const fn frame_sequence(self) -> u64 {
        self.frame_sequence
    }

    pub const fn needs_redraw(self) -> bool {
        self.needs_redraw
    }

    pub const fn needs_poll(self) -> bool {
        self.needs_poll
    }

    pub const fn dropped_stale_completions(self) -> usize {
        self.dropped_stale_completions
    }
}

/// Deep native frame module used by the event-loop composition.
///
/// Input and rejected-completion custody remain owned here between host turns. No callback,
/// Application reference, renderer value, or borrowed event survives [`Self::drive_window`].
pub struct NativeLifecycleFrameDriver {
    driver: NativeFrameDriver,
    input_budget: usize,
    completion_budget: usize,
    next_frame_sequence: Option<NonZeroU64>,
    pending_input: HashMap<LifecycleWindowId, VecDeque<Event>>,
    drawable_gates: HashMap<LifecycleWindowId, DrawableGate>,
    rejected_completions: VecDeque<RejectedPlatformCompletion>,
    last_frame_timings: Option<NativeFrameTimings>,
    last_ui_frame_costs: Option<WindowUiFrameCosts>,
}

impl Default for NativeLifecycleFrameDriver {
    fn default() -> Self {
        Self::new(8)
    }
}

impl NativeLifecycleFrameDriver {
    pub fn new(runtime_turn_limit: usize) -> Self {
        Self {
            driver: NativeFrameDriver::new(runtime_turn_limit),
            input_budget: 64,
            completion_budget: 64,
            next_frame_sequence: NonZeroU64::new(1),
            pending_input: HashMap::new(),
            drawable_gates: HashMap::new(),
            rejected_completions: VecDeque::new(),
            last_frame_timings: None,
            last_ui_frame_costs: None,
        }
    }

    /// Enable host frame timings explicitly; disabling also discards the previous sample.
    pub fn set_frame_timings_enabled(&mut self, enabled: bool) {
        self.driver = self.driver.with_timings_enabled(enabled);
        if !enabled {
            self.last_frame_timings = None;
            self.last_ui_frame_costs = None;
        }
    }

    /// Timings of the latest attempted frame, or `None` after failure or while disabled.
    pub const fn last_frame_timings(&self) -> Option<NativeFrameTimings> {
        self.last_frame_timings
    }

    /// Scalar UI-owner observations from the latest successful frame, when timing is enabled.
    pub const fn last_ui_frame_costs(&self) -> Option<WindowUiFrameCosts> {
        self.last_ui_frame_costs
    }

    pub const fn with_input_budget(mut self, budget: usize) -> Self {
        self.input_budget = budget;
        self
    }

    pub const fn with_completion_budget(mut self, budget: usize) -> Self {
        self.completion_budget = budget;
        self
    }

    pub fn enqueue_window_event(&mut self, window: LifecycleWindowId, event: Event) {
        self.pending_input
            .entry(window)
            .or_default()
            .push_back(event);
    }

    pub fn pending_input_count(&self, window: LifecycleWindowId) -> usize {
        self.pending_input.get(&window).map_or(0, VecDeque::len)
    }

    pub fn windows_with_pending_input(&self) -> Vec<LifecycleWindowId> {
        let mut windows: Vec<_> = self
            .pending_input
            .iter()
            .filter_map(|(&window, events)| (!events.is_empty()).then_some(window))
            .collect();
        windows.sort_by_key(|window| window.stable_order_key());
        windows
    }

    /// Remove and return every still-pending input for one retired Window.
    pub fn take_window_input(&mut self, window: LifecycleWindowId) -> Vec<Event> {
        self.drawable_gates.remove(&window);
        self.pending_input
            .remove(&window)
            .map_or_else(Vec::new, |events| events.into_iter().collect())
    }

    pub(crate) fn discard_window_input(&mut self, window: LifecycleWindowId) {
        self.pending_input.remove(&window);
        self.drawable_gates.remove(&window);
    }

    pub(crate) fn observe_window_occlusion(&mut self, window: LifecycleWindowId, occluded: bool) {
        self.drawable_gates
            .entry(window)
            .or_default()
            .visibility_permit = !occluded;
    }

    pub(crate) fn reset_window_drawable(&mut self, window: LifecycleWindowId) {
        self.drawable_gates.remove(&window);
    }

    pub fn rejected_completion_count(&self) -> usize {
        self.rejected_completions.len()
    }

    /// Return exact sealed completions rejected by runtime origin admission.
    pub fn take_rejected_completions(&mut self) -> Vec<RejectedPlatformCompletion> {
        self.rejected_completions.drain(..).collect()
    }

    /// Drive one complete native frame through the exact lifecycle Window.
    pub fn drive_window<B: RenderBackend>(
        &mut self,
        lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<B>>,
        window: LifecycleWindowId,
    ) -> Result<NativeLifecycleFrameOutcome, NativeFrameError<NativeLifecycleFrameFailure>> {
        self.last_frame_timings = None;
        self.last_ui_frame_costs = None;
        let Some(frame_sequence) = self.next_frame_sequence else {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                lifecycle.request_recovery(
                    RecoveryMode::NativeRestart,
                    RecoveryTarget::Runtime,
                    RuntimeRestartReason::UiPlacementWorkFailed,
                )
            }));
            return Err(NativeFrameError::new(
                NativeFramePhase::Render,
                NativeLifecycleFrameFailure::FrameSequenceExhausted,
            ));
        };
        let frame_sequence = frame_sequence.get();
        let _ = lifecycle.with_window_target(window, |port, _| {
            port.ui_mut().begin_frame_measurements(
                window.platform_window(),
                frame_sequence,
                self.driver.timings_enabled(),
            );
        });
        let mut turn = NativeLifecycleFrameTurn {
            lifecycle,
            window,
            input_budget: self.input_budget,
            completion_budget: self.completion_budget,
            frame_sequence,
            pending_input: &mut self.pending_input,
            rejected_completions: &mut self.rejected_completions,
            presentation: None,
            drawable_gate: self.drawable_gates.entry(window).or_default(),
            frame_attempted: false,
            runtime_needs_repoll: false,
            completion_remaining: 0,
            dropped_stale_completions: 0,
        };
        let result = match drive_catching_unwind(self.driver, &mut turn) {
            Ok(result) => result,
            Err(panic) => {
                let phase = panic.phase;
                if turn.frame_attempted {
                    self.next_frame_sequence =
                        frame_sequence.checked_add(1).and_then(NonZeroU64::new);
                }
                let recovery = if let Some(presentation) = turn.presentation.take() {
                    catch_unwind(AssertUnwindSafe(|| {
                        turn.lifecycle.abandon_window_presentation(presentation)
                    }))
                } else {
                    catch_unwind(AssertUnwindSafe(|| {
                        turn.lifecycle.request_recovery(
                            RecoveryMode::NativeRestart,
                            RecoveryTarget::Runtime,
                            RuntimeRestartReason::UiPlacementWorkFailed,
                        )
                    }))
                    .map(|_| ())
                };
                if let Err(secondary) = recovery {
                    std::mem::forget(secondary);
                }
                drop(panic);
                return Err(NativeFrameError::new(
                    phase,
                    NativeLifecycleFrameFailure::RecoveryRequired,
                ));
            }
        };
        if turn.frame_attempted {
            self.next_frame_sequence = frame_sequence.checked_add(1).and_then(NonZeroU64::new);
        }
        let report = result?;
        self.last_frame_timings = report.timings();
        let needs_redraw = (turn.drawable_gate.parked && turn.drawable_gate.visibility_permit)
            || turn
                .pending_input
                .get(&window)
                .is_some_and(|events| !events.is_empty());
        let needs_poll = turn.runtime_needs_repoll || turn.completion_remaining != 0;
        if self.driver.timings_enabled() {
            self.last_ui_frame_costs = turn
                .lifecycle
                .with_window_target(window, |port, _| {
                    port.ui_mut()
                        .frame_measurements(window.platform_window(), frame_sequence)
                })
                .ok()
                .flatten();
        }
        Ok(NativeLifecycleFrameOutcome {
            report,
            frame_sequence,
            needs_redraw,
            needs_poll,
            dropped_stale_completions: turn.dropped_stale_completions,
        })
    }
}

#[derive(Default)]
struct DrawableGate {
    parked: bool,
    visibility_permit: bool,
}

struct NativeLifecycleFrameTurn<'a, B: RenderBackend> {
    lifecycle: &'a mut ApplicationLifecycle<NativeLifecyclePort<B>>,
    window: LifecycleWindowId,
    input_budget: usize,
    completion_budget: usize,
    frame_sequence: u64,
    pending_input: &'a mut HashMap<LifecycleWindowId, VecDeque<Event>>,
    rejected_completions: &'a mut VecDeque<RejectedPlatformCompletion>,
    presentation: Option<LifecycleWindowPresentation<NativeWindowPresentation>>,
    drawable_gate: &'a mut DrawableGate,
    frame_attempted: bool,
    runtime_needs_repoll: bool,
    completion_remaining: usize,
    dropped_stale_completions: usize,
}

impl<B: RenderBackend> NativeLifecycleFrameTurn<'_, B> {
    fn check_normal_work(
        &mut self,
        phase: UiWindowExecutionPhase,
    ) -> Result<(), NativeLifecycleFrameFailure> {
        let publication = self
            .lifecycle
            .current_window_publication(self.window)
            .ok_or(NativeLifecycleFrameFailure::WindowRejected)?;
        let result = self
            .lifecycle
            .with_window_target(self.window, |port, target| {
                port.check_backend_health(target)
            });
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) if error.is_rebind_required() => {
                Err(NativeLifecycleFrameFailure::RebindRequired)
            }
            Ok(Err(error)) if !error.is_fatal() => Err(NativeLifecycleFrameFailure::WindowRejected),
            Ok(Err(_)) => {
                self.lifecycle.request_recovery(
                    RecoveryMode::NativeRestart,
                    RecoveryTarget::Runtime,
                    RuntimeRestartReason::UiWindowExecutionFailed {
                        window: self.window.scope(),
                        publication,
                        phase,
                        port_code: PORT_BACKEND_HEALTH,
                    },
                );
                Err(NativeLifecycleFrameFailure::RecoveryRequired)
            }
            Err(LifecycleWindowTargetAccessError::Protocol(_)) => {
                Err(NativeLifecycleFrameFailure::WindowRejected)
            }
            Err(_) => Err(NativeLifecycleFrameFailure::RecoveryRequired),
        }
    }
}

/// Finish an adjacent key/text, matching echo, or scale/size packet at the budget boundary.
/// Only two extra queued events may be consumed; unrelated tail work stays in the next turn.
fn input_batch_len(events: &VecDeque<Event>, budget: usize) -> usize {
    let mut end = budget.min(events.len());
    if end == 0 {
        return 0;
    }
    let limit = end.saturating_add(2).min(events.len());
    while end < limit {
        let continues = match (events.get(end - 1), events.get(end)) {
            (Some(Event::KeyDown { .. }), Some(Event::TextInput(_))) => true,
            (Some(Event::WindowScaleFactorChanged(_)), Some(Event::WindowResized { .. })) => true,
            (
                Some(Event::Ime(fret_core::ImeEvent::Commit(commit))),
                Some(Event::TextInput(text)),
            )
            | (
                Some(Event::TextInput(text)),
                Some(Event::Ime(fret_core::ImeEvent::Commit(commit))),
            ) => commit == text,
            (
                Some(Event::Ime(fret_core::ImeEvent::Commit(commit))),
                Some(Event::KeyDown { .. }),
            ) => {
                limit - end >= 2
                    && matches!(events.get(end + 1), Some(Event::TextInput(text)) if commit == text)
            }
            _ => false,
        };
        if !continues {
            break;
        }
        end += 1;
    }
    end
}

impl<B: RenderBackend> NativeFramePort for NativeLifecycleFrameTurn<'_, B> {
    type Error = NativeLifecycleFrameFailure;

    fn drain_input(&mut self) -> Result<bool, Self::Error> {
        self.check_normal_work(UiWindowExecutionPhase::Dispatch)?;
        self.lifecycle
            .begin_input_turn()
            .map_err(|_| NativeLifecycleFrameFailure::RecoveryRequired)?;
        let batch_len = self
            .pending_input
            .get(&self.window)
            .map_or(0, |events| input_batch_len(events, self.input_budget));
        let mut dispatched: usize = 0;
        for _ in 0..batch_len {
            let Some(event) = self
                .pending_input
                .get_mut(&self.window)
                .and_then(VecDeque::pop_front)
            else {
                break;
            };
            match self.lifecycle.dispatch_window_event(self.window, &event) {
                LifecycleWindowEventOutcome::Dispatched => {
                    dispatched = dispatched.saturating_add(1);
                }
                LifecycleWindowEventOutcome::Rejected => {
                    self.pending_input
                        .entry(self.window)
                        .or_default()
                        .push_front(event);
                    return Err(NativeLifecycleFrameFailure::WindowRejected);
                }
                LifecycleWindowEventOutcome::RecoveryRequired => {
                    self.pending_input
                        .entry(self.window)
                        .or_default()
                        .push_front(event);
                    return Err(NativeLifecycleFrameFailure::RecoveryRequired);
                }
            }
        }
        Ok(dispatched != 0)
    }

    fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
        let poll = self.lifecycle.poll_async_work();
        self.runtime_needs_repoll = poll.needs_repoll();
        Ok(self.runtime_needs_repoll)
    }

    fn republish(&mut self) -> Result<bool, Self::Error> {
        self.check_normal_work(UiWindowExecutionPhase::Publication)?;
        match self.lifecycle.republish_invalidated_window(self.window) {
            LifecycleWindowFrameOutcome::Idle => Ok(false),
            LifecycleWindowFrameOutcome::Published { .. } => Ok(true),
            LifecycleWindowFrameOutcome::Rejected { .. } => {
                Err(NativeLifecycleFrameFailure::WindowRejected)
            }
            LifecycleWindowFrameOutcome::RecoveryRequired { .. } => {
                Err(NativeLifecycleFrameFailure::RecoveryRequired)
            }
        }
    }

    fn render(&mut self) -> Result<NativeFrameRenderOutcome, Self::Error> {
        if self.drawable_gate.parked {
            if !self.drawable_gate.visibility_permit {
                self.check_normal_work(UiWindowExecutionPhase::Render)?;
                return Ok(NativeFrameRenderOutcome::Occluded);
            }
            self.drawable_gate.visibility_permit = false;
        }
        self.frame_attempted = true;
        match self
            .lifecycle
            .render_window_frame(self.window, self.frame_sequence)
        {
            LifecycleWindowRenderOutcome::Rendered(presentation) => {
                self.drawable_gate.parked = false;
                self.drawable_gate.visibility_permit = false;
                self.presentation = Some(presentation);
                Ok(NativeFrameRenderOutcome::Prepared)
            }
            LifecycleWindowRenderOutcome::Occluded => {
                self.drawable_gate.parked = true;
                Ok(NativeFrameRenderOutcome::Occluded)
            }
            LifecycleWindowRenderOutcome::Rejected => {
                Err(NativeLifecycleFrameFailure::WindowRejected)
            }
            LifecycleWindowRenderOutcome::RebindRequired => {
                Err(NativeLifecycleFrameFailure::RebindRequired)
            }
            LifecycleWindowRenderOutcome::RecoveryRequired => {
                Err(NativeLifecycleFrameFailure::RecoveryRequired)
            }
        }
    }

    fn present(&mut self) -> Result<bool, Self::Error> {
        if self.presentation.is_none() {
            return Err(NativeLifecycleFrameFailure::MissingPresentation);
        }
        match self
            .lifecycle
            .present_window_frame(self.window, &mut self.presentation)
        {
            LifecycleWindowPresentOutcome::Presented => Ok(true),
            LifecycleWindowPresentOutcome::Rejected => {
                Err(NativeLifecycleFrameFailure::WindowRejected)
            }
            LifecycleWindowPresentOutcome::RecoveryRequired => {
                Err(NativeLifecycleFrameFailure::RecoveryRequired)
            }
        }
    }

    fn drain_completions(&mut self) -> Result<bool, Self::Error> {
        let mut accepted = Vec::new();
        let report = self
            .lifecycle
            .drain_platform_completions(self.completion_budget, |_, _, window, payload| {
                accepted.push((window, completion_event(payload)))
            });
        self.completion_remaining = report.remaining();
        let made_progress = report.made_progress();
        self.rejected_completions.extend(report.into_rejected());
        for (platform_window, event) in accepted {
            if let Some(window) = self.lifecycle.window_for_platform(platform_window) {
                self.pending_input
                    .entry(window)
                    .or_default()
                    .push_back(event);
            } else {
                self.dropped_stale_completions = self.dropped_stale_completions.saturating_add(1);
            }
        }
        Ok(made_progress)
    }

    fn poll_safe_point(&mut self) -> Result<bool, Self::Error> {
        if self.lifecycle.recovery_requested() {
            Err(NativeLifecycleFrameFailure::RecoveryRequired)
        } else {
            Ok(false)
        }
    }
}

struct CaughtFramePanic {
    phase: NativeFramePhase,
    payload: Option<Box<dyn Any + Send + 'static>>,
}

impl Drop for CaughtFramePanic {
    fn drop(&mut self) {
        if let Some(payload) = self.payload.take() {
            std::mem::forget(payload);
        }
    }
}

fn drive_catching_unwind<P: NativeFramePort>(
    driver: NativeFrameDriver,
    port: &mut P,
) -> Result<Result<NativeFrameReport, NativeFrameError<P::Error>>, CaughtFramePanic> {
    let phase = Cell::new(NativeFramePhase::Input);
    let mut tracked = PhaseTrackingFramePort {
        inner: port,
        phase: &phase,
    };
    match catch_unwind(AssertUnwindSafe(|| driver.drive(&mut tracked))) {
        Ok(result) => Ok(result),
        Err(payload) => Err(CaughtFramePanic {
            phase: phase.get(),
            payload: Some(payload),
        }),
    }
}

struct PhaseTrackingFramePort<'a, P> {
    inner: &'a mut P,
    phase: &'a Cell<NativeFramePhase>,
}

impl<P: NativeFramePort> NativeFramePort for PhaseTrackingFramePort<'_, P> {
    type Error = P::Error;

    fn drain_input(&mut self) -> Result<bool, Self::Error> {
        self.phase.set(NativeFramePhase::Input);
        self.inner.drain_input()
    }

    fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
        self.phase.set(NativeFramePhase::Runtime);
        self.inner.poll_runtime()
    }

    fn republish(&mut self) -> Result<bool, Self::Error> {
        self.phase.set(NativeFramePhase::Publication);
        self.inner.republish()
    }

    fn render(&mut self) -> Result<NativeFrameRenderOutcome, Self::Error> {
        self.phase.set(NativeFramePhase::Render);
        self.inner.render()
    }

    fn present(&mut self) -> Result<bool, Self::Error> {
        self.phase.set(NativeFramePhase::Present);
        self.inner.present()
    }

    fn drain_completions(&mut self) -> Result<bool, Self::Error> {
        self.phase.set(NativeFramePhase::Completions);
        self.inner.drain_completions()
    }

    fn poll_safe_point(&mut self) -> Result<bool, Self::Error> {
        self.phase.set(NativeFramePhase::SafePoint);
        self.inner.poll_safe_point()
    }
}

fn completion_event(payload: PlatformCompletionPayload) -> Event {
    match payload {
        PlatformCompletionPayload::ClipboardReadText { token, text } => {
            Event::ClipboardReadText { token, text }
        }
        PlatformCompletionPayload::ClipboardReadFailed { token, error } => {
            Event::ClipboardReadFailed { token, error }
        }
        PlatformCompletionPayload::ExternalDropData(event) => Event::ExternalDropData(event),
        PlatformCompletionPayload::FileDialogSelection(selection) => {
            Event::FileDialogSelection(selection)
        }
        PlatformCompletionPayload::FileDialogData(event) => Event::FileDialogData(event),
        PlatformCompletionPayload::FileDialogCanceled => Event::FileDialogCanceled,
        PlatformCompletionPayload::Timer { token } => Event::Timer { token },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PanickingPresentPort;

    impl NativeFramePort for PanickingPresentPort {
        type Error = &'static str;

        fn drain_input(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn republish(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn render(&mut self) -> Result<NativeFrameRenderOutcome, Self::Error> {
            Ok(NativeFrameRenderOutcome::Prepared)
        }

        fn present(&mut self) -> Result<bool, Self::Error> {
            panic!("unexpected native presentation panic")
        }

        fn drain_completions(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn poll_safe_point(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
    }

    #[test]
    fn unexpected_phase_panic_is_contained_and_classified() {
        for timings_enabled in [false, true] {
            let mut port = PanickingPresentPort;
            let driver = NativeFrameDriver::default().with_timings_enabled(timings_enabled);
            let panic = match drive_catching_unwind(driver, &mut port) {
                Err(panic) => panic,
                Ok(_) => panic!("the injected presentation panic must be contained"),
            };
            assert_eq!(panic.phase, NativeFramePhase::Present);
        }
    }
}
