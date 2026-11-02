//! Native host frame ordering and bounded runtime fixed-point driving.
//!
//! The host does not inspect runtime internals.  It calls one injected port for each phase and
//! keeps the ordering explicit so a native event loop cannot accidentally present before runtime
//! work or run a completion after the safe point.

use std::fmt::Debug;
use std::time::{Duration, Instant};

/// The externally observable order of one native frame turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFramePhase {
    Input,
    Runtime,
    Publication,
    Render,
    Present,
    Completions,
    SafePoint,
}

/// A phase-tagged error returned by an injected native frame port.
#[derive(Debug)]
pub struct NativeFrameError<E> {
    phase: NativeFramePhase,
    source: E,
}

impl<E> NativeFrameError<E> {
    pub const fn new(phase: NativeFramePhase, source: E) -> Self {
        Self { phase, source }
    }

    pub const fn phase(&self) -> NativeFramePhase {
        self.phase
    }

    pub fn source(&self) -> &E {
        &self.source
    }

    pub fn into_source(self) -> E {
        self.source
    }
}

/// Work supplied by the host/runtime integration for one frame.
///
/// Each method is borrowed only for the current host turn.  Implementations must not retain the
/// port borrow or any phase-local values in a later turn.  A `true` result from `poll_runtime`
/// means that another bounded runtime turn may make progress; the host never drains unboundedly.
pub trait NativeFramePort {
    type Error: Debug;

    fn drain_input(&mut self) -> Result<bool, Self::Error>;
    fn poll_runtime(&mut self) -> Result<bool, Self::Error>;
    fn republish(&mut self) -> Result<bool, Self::Error>;
    fn render(&mut self) -> Result<NativeFrameRenderOutcome, Self::Error>;
    fn present(&mut self) -> Result<bool, Self::Error>;
    fn drain_completions(&mut self) -> Result<bool, Self::Error>;
    fn poll_safe_point(&mut self) -> Result<bool, Self::Error>;
}

/// Only a prepared frame permits the Present phase; occlusion still permits maintenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFrameRenderOutcome {
    Prepared,
    Occluded,
}

/// Host wall-clock durations for one complete frame, without runtime or renderer authority.
///
/// Runtime includes the entire bounded fixed-point loop. These are host phase durations, not
/// GPU execution timings. The total includes phase bookkeeping as well as the port calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeFrameTimings {
    input: Duration,
    runtime: Duration,
    publication: Duration,
    render: Duration,
    present: Duration,
    completions: Duration,
    safe_point: Duration,
    total: Duration,
}

impl NativeFrameTimings {
    pub const fn input(self) -> Duration {
        self.input
    }

    pub const fn runtime(self) -> Duration {
        self.runtime
    }

    pub const fn publication(self) -> Duration {
        self.publication
    }

    pub const fn render(self) -> Duration {
        self.render
    }

    pub const fn present(self) -> Duration {
        self.present
    }

    pub const fn completions(self) -> Duration {
        self.completions
    }

    pub const fn safe_point(self) -> Duration {
        self.safe_point
    }

    pub const fn total(self) -> Duration {
        self.total
    }
}

/// Summary of one completed host frame turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeFrameReport {
    input_progress: bool,
    runtime_turns: usize,
    runtime_progress: bool,
    publication_progress: bool,
    render_progress: bool,
    present_progress: bool,
    completion_progress: bool,
    safe_point_progress: bool,
    timings: Option<NativeFrameTimings>,
}

impl NativeFrameReport {
    /// Durations are present only when explicitly enabled for this completed frame.
    pub const fn timings(self) -> Option<NativeFrameTimings> {
        self.timings
    }

    pub const fn input_progress(self) -> bool {
        self.input_progress
    }

    pub const fn runtime_turns(self) -> usize {
        self.runtime_turns
    }

    pub const fn runtime_progress(self) -> bool {
        self.runtime_progress
    }

    pub const fn publication_progress(self) -> bool {
        self.publication_progress
    }

    pub const fn render_progress(self) -> bool {
        self.render_progress
    }

    pub const fn present_progress(self) -> bool {
        self.present_progress
    }

    pub const fn completion_progress(self) -> bool {
        self.completion_progress
    }

    pub const fn safe_point_progress(self) -> bool {
        self.safe_point_progress
    }

    pub const fn made_progress(self) -> bool {
        self.input_progress
            || self.runtime_progress
            || self.publication_progress
            || self.render_progress
            || self.present_progress
            || self.completion_progress
            || self.safe_point_progress
    }
}

/// Native frame driver with an explicit bound for runtime fixed-point work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeFrameDriver {
    runtime_turn_limit: usize,
    timings_enabled: bool,
}

impl Default for NativeFrameDriver {
    fn default() -> Self {
        Self::new(8)
    }
}

impl NativeFrameDriver {
    pub const fn new(runtime_turn_limit: usize) -> Self {
        Self {
            runtime_turn_limit,
            timings_enabled: false,
        }
    }

    /// Opt in to host phase timing. Disabled drivers never read the clock.
    pub const fn with_timings_enabled(mut self, enabled: bool) -> Self {
        self.timings_enabled = enabled;
        self
    }

    pub(crate) const fn timings_enabled(self) -> bool {
        self.timings_enabled
    }

    pub const fn runtime_turn_limit(self) -> usize {
        self.runtime_turn_limit
    }

    /// Drive one frame in the fixed order Input → Runtime → Publication → Render → Present →
    /// Completions → SafePoint.
    pub fn drive<P: NativeFramePort>(
        self,
        port: &mut P,
    ) -> Result<NativeFrameReport, NativeFrameError<P::Error>> {
        let frame_started = self.timings_enabled.then(Instant::now);
        let mut phase_started = frame_started;
        let input_progress = port
            .drain_input()
            .map_err(|error| NativeFrameError::new(NativeFramePhase::Input, error))?;
        let input = finish_phase(&mut phase_started);

        let mut runtime_turns: usize = 0;
        let mut runtime_progress = false;
        for _ in 0..self.runtime_turn_limit {
            runtime_turns = runtime_turns.saturating_add(1);
            let progress = port
                .poll_runtime()
                .map_err(|error| NativeFrameError::new(NativeFramePhase::Runtime, error))?;
            runtime_progress |= progress;
            if !progress {
                break;
            }
        }
        let runtime = finish_phase(&mut phase_started);

        let publication_progress = port
            .republish()
            .map_err(|error| NativeFrameError::new(NativeFramePhase::Publication, error))?;
        let publication = finish_phase(&mut phase_started);
        let rendered = port
            .render()
            .map_err(|error| NativeFrameError::new(NativeFramePhase::Render, error))?;
        let render_progress = rendered == NativeFrameRenderOutcome::Prepared;
        let render = finish_phase(&mut phase_started);
        let (present_progress, present) = if render_progress {
            let progress = port
                .present()
                .map_err(|error| NativeFrameError::new(NativeFramePhase::Present, error))?;
            (progress, finish_phase(&mut phase_started))
        } else {
            (false, Duration::ZERO)
        };
        let completion_progress = port
            .drain_completions()
            .map_err(|error| NativeFrameError::new(NativeFramePhase::Completions, error))?;
        let completions = finish_phase(&mut phase_started);
        let safe_point_progress = port
            .poll_safe_point()
            .map_err(|error| NativeFrameError::new(NativeFramePhase::SafePoint, error))?;
        let safe_point = finish_phase(&mut phase_started);
        let timings = frame_started.map(|started| NativeFrameTimings {
            input,
            runtime,
            publication,
            render,
            present,
            completions,
            safe_point,
            total: started.elapsed(),
        });

        Ok(NativeFrameReport {
            input_progress,
            runtime_turns,
            runtime_progress,
            publication_progress,
            render_progress,
            present_progress,
            completion_progress,
            safe_point_progress,
            timings,
        })
    }
}

fn finish_phase(started: &mut Option<Instant>) -> Duration {
    let Some(started) = started else {
        return Duration::ZERO;
    };
    let finished = Instant::now();
    let elapsed = finished.duration_since(*started);
    *started = finished;
    elapsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingPort {
        phases: Vec<NativeFramePhase>,
        runtime_remaining: usize,
    }

    impl NativeFramePort for RecordingPort {
        type Error = &'static str;

        fn drain_input(&mut self) -> Result<bool, Self::Error> {
            self.phases.push(NativeFramePhase::Input);
            Ok(true)
        }

        fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
            self.phases.push(NativeFramePhase::Runtime);
            let progress = self.runtime_remaining != 0;
            self.runtime_remaining = self.runtime_remaining.saturating_sub(1);
            Ok(progress)
        }

        fn republish(&mut self) -> Result<bool, Self::Error> {
            self.phases.push(NativeFramePhase::Publication);
            Ok(true)
        }

        fn render(&mut self) -> Result<NativeFrameRenderOutcome, Self::Error> {
            self.phases.push(NativeFramePhase::Render);
            Ok(NativeFrameRenderOutcome::Prepared)
        }

        fn present(&mut self) -> Result<bool, Self::Error> {
            self.phases.push(NativeFramePhase::Present);
            Ok(true)
        }

        fn drain_completions(&mut self) -> Result<bool, Self::Error> {
            self.phases.push(NativeFramePhase::Completions);
            Ok(true)
        }

        fn poll_safe_point(&mut self) -> Result<bool, Self::Error> {
            self.phases.push(NativeFramePhase::SafePoint);
            Ok(true)
        }
    }

    #[test]
    fn frame_order_is_fixed_and_runtime_is_bounded() {
        let mut port = RecordingPort {
            runtime_remaining: 9,
            ..RecordingPort::default()
        };
        let report = NativeFrameDriver::new(3)
            .drive(&mut port)
            .expect("frame must complete");

        assert_eq!(report.runtime_turns(), 3);
        assert_eq!(
            port.phases,
            vec![
                NativeFramePhase::Input,
                NativeFramePhase::Runtime,
                NativeFramePhase::Runtime,
                NativeFramePhase::Runtime,
                NativeFramePhase::Publication,
                NativeFramePhase::Render,
                NativeFramePhase::Present,
                NativeFramePhase::Completions,
                NativeFramePhase::SafePoint,
            ]
        );
    }

    #[test]
    fn an_idle_runtime_turn_does_not_report_progress() {
        struct IdlePort;

        impl NativeFramePort for IdlePort {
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
                Ok(NativeFrameRenderOutcome::Occluded)
            }

            fn present(&mut self) -> Result<bool, Self::Error> {
                Ok(false)
            }

            fn drain_completions(&mut self) -> Result<bool, Self::Error> {
                Ok(false)
            }

            fn poll_safe_point(&mut self) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }

        let mut port = IdlePort;
        let report = NativeFrameDriver::default()
            .drive(&mut port)
            .expect("idle frame must complete");

        assert_eq!(report.runtime_turns(), 1);
        assert!(!report.runtime_progress());
        assert!(!report.made_progress());
    }
}
