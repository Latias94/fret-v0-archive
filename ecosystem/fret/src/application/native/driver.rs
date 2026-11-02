//! Framework execution at the existing native event-loop application's scheduling boundary.

use super::*;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct RunState {
    pub(super) explicit_exit: bool,
    pub(super) exit_deadline: Option<Instant>,
    pub(super) error: Option<RunError>,
    pub(super) committed: bool,
}

pub(super) struct NativeApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    native: NativeLifecycleApplication<S, F, T>,
    platforms: Vec<AppWindowId>,
    closing: Vec<AppWindowId>,
    redraw: Vec<AppWindowId>,
    dispatcher: Arc<TokioDispatcher>,
    spawner: Arc<TokioSpawner>,
    wake: NativeEventLoopWake,
    state: Rc<RefCell<RunState>>,
    startup_deadline: Instant,
    main_deadline: Option<Instant>,
}

impl<S, F, T> NativeApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: fmt::Debug,
    <S::Backend as RenderBackend>::Error: fmt::Debug,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    pub(super) fn new(
        native: NativeLifecycleApplication<S, F, T>,
        platforms: Vec<AppWindowId>,
        dispatcher: Arc<TokioDispatcher>,
        spawner: Arc<TokioSpawner>,
        wake: NativeEventLoopWake,
        state: Rc<RefCell<RunState>>,
        startup_deadline: Instant,
    ) -> Self {
        Self {
            native,
            platforms,
            closing: Vec::new(),
            redraw: Vec::new(),
            dispatcher,
            spawner,
            wake,
            state,
            startup_deadline,
            main_deadline: None,
        }
    }

    fn observe_commit(&self) {
        if self.native.startup_custody().cleanup() == NativeInitialWindowCleanup::Live {
            self.state.borrow_mut().committed = true;
        }
    }

    fn begin_close(&mut self, platform: AppWindowId) {
        self.observe_commit();
        if !self.state.borrow().committed || self.closing.contains(&platform) {
            return;
        }
        self.closing.push(platform);
        if self.closing.len() == self.platforms.len() {
            let mut state = self.state.borrow_mut();
            state.explicit_exit = true;
            state
                .exit_deadline
                .get_or_insert(Instant::now() + CLEANUP_LIMIT);
        }
    }

    fn stopped(&self) -> NativeEventLoopDirective {
        if self.native.startup_custody().cleanup() == NativeInitialWindowCleanup::Released
            && self.state.borrow().committed
        {
            NativeEventLoopDirective::EXIT
        } else {
            NativeEventLoopDirective::WAIT
        }
    }
}

impl<S, F, T> NativeEventLoopApplication for NativeApplication<S, F, T>
where
    S: RenderBackendBootstrap,
    S::Future: Future<Output = Result<S::Backend, S::Error>> + 'static,
    S::Error: fmt::Debug,
    <S::Backend as RenderBackend>::Error: fmt::Debug,
    F: FnOnce(
        &mut ApplicationLifecycle<NativeLifecyclePort<S::Backend>>,
        &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<T>,
{
    fn observe_window_occlusion(
        &mut self,
        binding: NativeWindowBinding,
        occluded: bool,
    ) -> NativeEventLoopDirective {
        self.native.observe_window_occlusion(binding, occluded)
    }

    fn take_window_open_requests(&mut self) -> Vec<NativeWindowOpenRequest> {
        self.native.take_window_open_requests()
    }

    fn take_window_redraw_requests(&mut self) -> Vec<AppWindowId> {
        let mut redraw = self.native.take_window_redraw_requests();
        redraw.append(&mut self.redraw);
        redraw.sort_by_key(|platform| {
            use slotmap::Key;
            platform.data().as_ffi()
        });
        redraw.dedup();
        redraw
    }

    fn install_window(
        &mut self,
        binding: NativeWindowBinding,
        target: NativeWindowTargetLease<'_>,
    ) -> NativeWindowInstallOutcome {
        self.native.install_window(binding, target)
    }

    fn poll_window_install(&mut self, binding: NativeWindowBinding) -> NativeWindowInstallOutcome {
        self.native.poll_window_install(binding)
    }

    fn dispatch_window_event(
        &mut self,
        binding: NativeWindowBinding,
        event: &WindowEvent,
    ) -> NativeEventLoopDirective {
        self.native.dispatch_window_event(binding, event)
    }

    fn drive_window_frame(&mut self, binding: NativeWindowBinding) -> NativeEventLoopDirective {
        self.native.drive_window_frame(binding)
    }

    fn sync_window_ime(
        &mut self,
        binding: NativeWindowBinding,
        native_focused: bool,
        send: &mut dyn FnMut(ImeRequest) -> Result<(), ImeRequestError>,
    ) -> NativeEventLoopDirective {
        self.native.sync_window_ime(binding, native_focused, send)
    }

    fn begin_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        self.begin_close(binding.application());
        self.native.begin_window_close(binding)
    }

    fn poll_window_close(&mut self, binding: NativeWindowBinding) -> NativeWindowCloseOutcome {
        self.native.poll_window_close(binding)
    }

    fn window_destroyed(
        &mut self,
        binding: NativeWindowBinding,
        disposition: NativeWindowDestroyedDisposition,
    ) -> NativeEventLoopDirective {
        let directive = self.native.window_destroyed(binding, disposition);
        directive.merge(self.stopped())
    }

    fn window_request_rejected(
        &mut self,
        rejected: Box<NativeWindowOpenRejected>,
    ) -> NativeEventLoopDirective {
        self.native.window_request_rejected(rejected)
    }

    fn window_creation_failed(
        &mut self,
        application: AppWindowId,
        error: &RequestError,
    ) -> NativeEventLoopDirective {
        self.native.window_creation_failed(application, error)
    }

    fn window_registration_failed(
        &mut self,
        application: AppWindowId,
        native: WindowId,
        error: NativeWindowRegistrationError,
    ) -> NativeEventLoopDirective {
        self.native
            .window_registration_failed(application, native, error)
    }

    fn poll_host(&mut self) -> NativeEventLoopDirective {
        // Clear before running work: a wake produced during this poll belongs to the next turn.
        let woke = self.dispatcher.take_wake();
        let deadline_due = self.main_deadline.is_some_and(|at| at <= Instant::now());
        let main = self.dispatcher.drain_main();
        self.main_deadline = main.next_deadline;
        self.spawner.reap_finished();
        self.observe_commit();
        if self.dispatcher.failed() || self.wake.failed() {
            self.state
                .borrow_mut()
                .error
                .get_or_insert(RunError::ExecutionDrain);
            return NativeEventLoopDirective::EXIT;
        }
        let mut directive = self.native.poll_host().merge(self.stopped());
        if woke || deadline_due {
            self.redraw
                .extend(self.platforms.iter().copied().filter(|platform| {
                    !self.closing.contains(platform)
                        && self.native.lifecycle_window(*platform).is_some()
                }));
        }
        let state = self.state.borrow();
        let deadline = state
            .exit_deadline
            .or((!state.committed).then_some(self.startup_deadline));
        if let Some(deadline) = deadline {
            if Instant::now() >= deadline {
                let error = if state.explicit_exit {
                    RunError::ShutdownTimedOut
                } else {
                    RunError::StartupTimedOut
                };
                drop(state);
                self.state.borrow_mut().error.get_or_insert(error);
                return NativeEventLoopDirective::EXIT;
            }
            directive = directive.merge(NativeEventLoopDirective::wait_until(deadline));
        }
        if main.remaining {
            directive = directive.merge(NativeEventLoopDirective::POLL);
        } else if let Some(deadline) = main.next_deadline {
            directive = directive.merge(NativeEventLoopDirective::wait_until(deadline));
        }
        directive
    }

    fn new_events(&mut self, cause: StartCause) -> NativeEventLoopDirective {
        self.native.new_events(cause)
    }
    fn resumed(&mut self) -> NativeEventLoopDirective {
        self.native.resumed()
    }
    fn suspended(&mut self) -> NativeEventLoopDirective {
        self.native.suspended()
    }
    fn surfaces_available(&mut self) -> NativeEventLoopDirective {
        self.native.surfaces_available()
    }
    fn surfaces_destroyed(&mut self) -> NativeEventLoopDirective {
        self.native.surfaces_destroyed()
    }
    fn memory_warning(&mut self) -> NativeEventLoopDirective {
        self.native.memory_warning()
    }
}
