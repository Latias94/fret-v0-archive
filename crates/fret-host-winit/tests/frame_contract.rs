use fret_host_winit::{NativeFrameDriver, NativeFramePhase, NativeFramePort};

#[derive(Default)]
struct Port {
    phases: Vec<NativeFramePhase>,
    runtime_turns: usize,
}

impl NativeFramePort for Port {
    type Error = &'static str;

    fn drain_input(&mut self) -> Result<bool, Self::Error> {
        self.phases.push(NativeFramePhase::Input);
        Ok(true)
    }

    fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
        self.phases.push(NativeFramePhase::Runtime);
        self.runtime_turns += 1;
        Ok(self.runtime_turns < 3)
    }

    fn republish(&mut self) -> Result<bool, Self::Error> {
        self.phases.push(NativeFramePhase::Publication);
        Ok(true)
    }

    fn render(&mut self) -> Result<bool, Self::Error> {
        self.phases.push(NativeFramePhase::Render);
        Ok(true)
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
fn native_frame_contract_has_one_ordered_turn() {
    let mut port = Port::default();
    let report = NativeFrameDriver::new(8)
        .drive(&mut port)
        .expect("frame contract");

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

    fn render(&mut self) -> Result<bool, Self::Error> {
        Ok(false)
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
