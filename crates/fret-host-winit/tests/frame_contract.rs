use fret_host_winit::{
    NativeFrameDriver, NativeFramePhase, NativeFramePort, NativeFrameRenderOutcome,
};

#[derive(Default)]
struct Port {
    phases: Vec<NativeFramePhase>,
    runtime_turns: usize,
    fail_at: Option<NativeFramePhase>,
    occluded: bool,
}

impl Port {
    fn record(&mut self, phase: NativeFramePhase) -> Result<(), &'static str> {
        self.phases.push(phase);
        if self.fail_at == Some(phase) {
            Err("phase failed")
        } else {
            Ok(())
        }
    }
}

impl NativeFramePort for Port {
    type Error = &'static str;

    fn drain_input(&mut self) -> Result<bool, Self::Error> {
        self.record(NativeFramePhase::Input)?;
        Ok(true)
    }

    fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
        self.record(NativeFramePhase::Runtime)?;
        self.runtime_turns += 1;
        Ok(self.runtime_turns < 3)
    }

    fn republish(&mut self) -> Result<bool, Self::Error> {
        self.record(NativeFramePhase::Publication)?;
        Ok(true)
    }

    fn render(&mut self) -> Result<NativeFrameRenderOutcome, Self::Error> {
        self.record(NativeFramePhase::Render)?;
        Ok(if self.occluded {
            NativeFrameRenderOutcome::Occluded
        } else {
            NativeFrameRenderOutcome::Prepared
        })
    }

    fn present(&mut self) -> Result<bool, Self::Error> {
        self.record(NativeFramePhase::Present)?;
        Ok(true)
    }

    fn drain_completions(&mut self) -> Result<bool, Self::Error> {
        self.record(NativeFramePhase::Completions)?;
        Ok(true)
    }

    fn poll_safe_point(&mut self) -> Result<bool, Self::Error> {
        self.record(NativeFramePhase::SafePoint)?;
        Ok(true)
    }
}

#[test]
fn occluded_frame_skips_present_but_completes_maintenance_and_preserves_later_failures() {
    let mut port = Port {
        occluded: true,
        ..Default::default()
    };
    let report = NativeFrameDriver::default()
        .with_timings_enabled(true)
        .drive(&mut port)
        .expect("occluded turn still completes maintenance");
    assert!(!report.render_progress());
    assert!(!report.present_progress());
    assert_eq!(
        report.timings().unwrap().present(),
        std::time::Duration::ZERO
    );
    assert!(report.completion_progress() && report.safe_point_progress());
    assert!(!port.phases.contains(&NativeFramePhase::Present));
    assert_eq!(
        &port.phases[port.phases.len() - 2..],
        &[NativeFramePhase::Completions, NativeFramePhase::SafePoint]
    );

    let mut failed = Port {
        occluded: true,
        fail_at: Some(NativeFramePhase::Completions),
        ..Default::default()
    };
    let error = NativeFrameDriver::default()
        .drive(&mut failed)
        .expect_err("deferral cannot mask maintenance failure");
    assert_eq!(error.phase(), NativeFramePhase::Completions);
    assert!(!failed.phases.contains(&NativeFramePhase::Present));
    assert!(!failed.phases.contains(&NativeFramePhase::SafePoint));
}

#[test]
fn native_frame_contract_has_one_ordered_turn() {
    let mut port = Port::default();
    let report = NativeFrameDriver::new(8)
        .drive(&mut port)
        .expect("frame contract");

    assert_eq!(report.runtime_turns(), 3);
    assert_eq!(report.timings(), None);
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
fn enabled_timings_preserve_fixed_point_and_phase_order() {
    let mut untimed_port = Port::default();
    let untimed = NativeFrameDriver::default()
        .drive(&mut untimed_port)
        .expect("untimed frame");
    let mut timed_port = Port::default();
    let timed = NativeFrameDriver::default()
        .with_timings_enabled(true)
        .drive(&mut timed_port)
        .expect("timed frame");

    assert_eq!(untimed.timings(), None);
    assert_eq!(timed_port.phases, untimed_port.phases);
    assert_eq!(timed.runtime_turns(), untimed.runtime_turns());
    assert_eq!(timed.made_progress(), untimed.made_progress());
    let timings = timed.timings().expect("explicitly enabled timings");
    let phase_total = timings.input()
        + timings.runtime()
        + timings.publication()
        + timings.render()
        + timings.present()
        + timings.completions()
        + timings.safe_point();
    assert!(timings.total() >= phase_total);
}

#[test]
fn timings_can_be_disabled_again_without_a_timing_report() {
    let driver = NativeFrameDriver::new(0)
        .with_timings_enabled(true)
        .with_timings_enabled(false);
    let mut port = Port::default();
    let report = driver.drive(&mut port).expect("untimed frame");

    assert_eq!(report.timings(), None);
    assert_eq!(report.runtime_turns(), 0);
    assert!(!port.phases.contains(&NativeFramePhase::Runtime));
}

#[test]
fn enabled_timings_keep_runtime_work_bounded() {
    for limit in [0, 2] {
        let mut port = Port::default();
        let report = NativeFrameDriver::new(limit)
            .with_timings_enabled(true)
            .drive(&mut port)
            .expect("bounded timed frame");

        assert!(report.timings().is_some());
        assert_eq!(report.runtime_turns(), limit);
        assert_eq!(port.runtime_turns, limit);
        assert_eq!(port.phases.last(), Some(&NativeFramePhase::SafePoint));
    }
}

#[test]
fn timing_configuration_preserves_every_error_and_stops_at_its_phase() {
    let phases = [
        NativeFramePhase::Input,
        NativeFramePhase::Runtime,
        NativeFramePhase::Publication,
        NativeFramePhase::Render,
        NativeFramePhase::Present,
        NativeFramePhase::Completions,
        NativeFramePhase::SafePoint,
    ];
    for timings_enabled in [false, true] {
        for (index, phase) in phases.into_iter().enumerate() {
            let mut port = Port {
                runtime_turns: 2,
                fail_at: Some(phase),
                ..Port::default()
            };
            let error = NativeFrameDriver::default()
                .with_timings_enabled(timings_enabled)
                .drive(&mut port)
                .expect_err("configured phase must fail");

            assert_eq!(error.phase(), phase);
            assert_eq!(error.into_source(), "phase failed");
            assert_eq!(port.phases, phases[..=index]);
        }
    }
}

struct FailingPort;

impl NativeFramePort for FailingPort {
    type Error = &'static str;

    fn drain_input(&mut self) -> Result<bool, Self::Error> {
        Ok(false)
    }

    fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
        Err("runtime failed")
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

#[test]
fn native_frame_error_keeps_the_failing_phase() {
    let error = NativeFrameDriver::default()
        .drive(&mut FailingPort)
        .expect_err("runtime failure");
    assert_eq!(error.phase(), NativeFramePhase::Runtime);
    assert_eq!(error.into_source(), "runtime failed");
}
