use fret_host_winit::{NativeFrameDriver, NativeFramePort, NativeFrameRenderOutcome};

struct NonCooperativeRuntime {
    polls: usize,
}

impl NativeFramePort for NonCooperativeRuntime {
    type Error = &'static str;

    fn drain_input(&mut self) -> Result<bool, Self::Error> {
        Ok(false)
    }

    fn poll_runtime(&mut self) -> Result<bool, Self::Error> {
        self.polls += 1;
        Ok(true)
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
fn non_cooperative_runtime_is_bounded_to_one_host_turn() {
    let mut runtime = NonCooperativeRuntime { polls: 0 };
    let report = NativeFrameDriver::new(4)
        .drive(&mut runtime)
        .expect("bounded host turn");
    assert_eq!(runtime.polls, 4);
    assert_eq!(report.runtime_turns(), 4);
}
