//! Complete lifecycle script over the real native core and opaque CPU targets.
//! Unit surfaces and NullRenderServices do not prove GPU completion or OS Window execution.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use fret_core::AppWindowId;
use fret_host_winit::{
    NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDisposition,
    NativeInitialWindowCleanup, NativeInitialWindowPublication,
    NativeInitialWindowPublicationDisposition, NativeInitialWindowStartupOutcome,
    NativeInitialWindowTarget, NativeLifecycleApplication, NativeLifecycleInitialWindow,
    NativeLifecyclePort, NativeWindowBinding, NativeWindowEventState, NativeWindowInstallOutcome,
};
use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, NullRenderServices, RenderBackend,
    RenderBackendBootstrap, RenderCapabilities, RenderFrame, RenderFrameId, RenderFrameSource,
    RenderServicePort, SurfaceMetrics, SurfaceMetricsUpdate,
};
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, LifecycleApplicationStartupOutcome,
    LifecycleInitialWindowStaticOpenOutcome, LifecycleRecoveryBegin,
    LifecycleWindowTargetInstallError,
};
use fret_runtime::recovery::{
    RecoveryMode, RecoveryOutcome, RecoveryPoll, RecoveryShutdownDisposition, RecoveryTarget,
};
use fret_runtime::restart::UiWindowExecutionPhase;
use slotmap::KeyData;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::window::{WindowAttributes, WindowId};

use crate::lifecycle_script as script;
use crate::workload::window_transfer as fixture;

type Lifecycle = ApplicationLifecycle<NativeLifecyclePort<MockBackend>>;
type Publication = NativeInitialWindowPublication<fixture::Startup>;
type Host<F> = NativeLifecycleApplication<Bootstrap, F, fixture::Startup>;

#[derive(Default)]
struct Observations {
    frames: RefCell<Vec<(usize, RenderFrameId)>>,
    renders: [Cell<usize>; 2],
    presents: [Cell<usize>; 2],
    surfaces: [Cell<usize>; 2],
    release_starts: [Cell<usize>; 2],
    release_acks: [Cell<usize>; 2],
    discards: [Cell<usize>; 2],
}

struct MockBackend {
    side: usize,
    loss: Rc<Cell<bool>>,
    observed: Rc<Observations>,
    services: NullRenderServices,
}

// SAFETY: this backend retains no raw handles. A release ack certifies only its unit surface.
unsafe impl RenderBackend for MockBackend {
    type Surface = ();
    type PreparedFrame = RenderFrameId;
    type Error = &'static str;

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities {
            chunk_manifest: true,
            ..Default::default()
        }
    }

    fn check_health(&mut self) -> Result<(), Self::Error> {
        if self.loss.get() {
            Err("mock reported device loss")
        } else {
            Ok(())
        }
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        &mut self.services
    }

    fn create_surface(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        assert!(!self.loss.get(), "no new surface after reported loss");
        let count = &self.observed.surfaces[self.side];
        count.set(count.get() + 1);
        Ok(())
    }

    fn update_metrics(
        &mut self,
        _surface: &mut Self::Surface,
        _update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        self.check_health()
    }

    fn render(
        &mut self,
        _surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        assert!(!self.loss.get(), "ordinary render crossed the health fence");
        let RenderFrameSource::ChunkManifest {
            manifest,
            debug_scene,
        } = frame.source()
        else {
            panic!("the real UI owner must submit its complete authored manifest")
        };
        assert!(debug_scene.is_none());
        assert!(!manifest.entries().is_empty());
        self.observed
            .frames
            .borrow_mut()
            .push((self.side, frame.frame_id()));
        let count = &self.observed.renders[self.side];
        count.set(count.get() + 1);
        Ok(frame.frame_id())
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        assert!(
            !self.loss.get(),
            "ordinary present crossed the health fence"
        );
        assert_eq!(
            self.observed.frames.borrow().last(),
            Some(&(self.side, prepared))
        );
        let count = &self.observed.presents[self.side];
        count.set(count.get() + 1);
        Ok(())
    }

    fn discard(&mut self, _prepared: Self::PreparedFrame) {
        let count = &self.observed.discards[self.side];
        count.set(count.get() + 1);
    }

    fn classify_error(&self, _error: &Self::Error) -> BackendFailure {
        BackendFailure::Fatal
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        let count = &self.observed.release_starts[self.side];
        count.set(count.get() + 1);
        self.check_health()
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        if let Err(error) = self.check_health() {
            return Poll::Ready(Err(error));
        }
        let count = &self.observed.release_acks[self.side];
        count.set(count.get() + 1);
        Poll::Ready(Ok(()))
    }
}

struct Bootstrap {
    members: VecDeque<(MockBackend, Rc<Cell<bool>>)>,
    begins: Rc<Cell<usize>>,
}

struct BootstrapFuture {
    backend: Option<MockBackend>,
    ready: Rc<Cell<bool>>,
}

impl Future for BootstrapFuture {
    type Output = Result<MockBackend, &'static str>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if !this.ready.get() {
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        Poll::Ready(Ok(this
            .backend
            .take()
            .expect("each backend transfers exactly once")))
    }
}

impl RenderBackendBootstrap for Bootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = BootstrapFuture;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        assert_eq!(metrics, SurfaceMetrics::initial(320, 240));
        let (backend, ready) = self
            .members
            .pop_front()
            .ok_or("only two bootstrap entries")?;
        self.begins.set(self.begins.get() + 1);
        Ok(BootstrapFuture {
            backend: Some(backend),
            ready,
        })
    }
}

struct TargetDropProbe(Rc<Cell<usize>>);

impl Drop for TargetDropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

fn initial(id: AppWindowId) -> NativeLifecycleInitialWindow {
    NativeLifecycleInitialWindow::new(
        id,
        WindowAttributes::default().with_surface_size(LogicalSize::new(320.0, 240.0)),
    )
}

fn publish(
    lifecycle: &mut Lifecycle,
    target: &NativeInitialWindowTarget,
    side: usize,
    signals: Rc<fixture::Signals>,
) -> Publication {
    let value = fixture::publish(
        lifecycle,
        target.platform_window(),
        side,
        signals,
        target.bounds,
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
        LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { windows, .. } => {
            NativeInitialWindowPublicationDisposition::RecoveryRequired {
                windows: windows.clone(),
            }
        }
    };
    NativeInitialWindowPublication { disposition, value }
}

fn begin_install<F>(
    core: &mut NativeEventLoopCore<Host<F>>,
    native_id: usize,
    id: AppWindowId,
    drops: Rc<Cell<usize>>,
) -> NativeWindowBinding
where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
{
    let binding = core
        .begin_window_install(WindowId::from_raw(native_id), id)
        .expect("fresh core binding");
    // SAFETY: this test owns the complete headless core and never represents a real OS Window.
    let lease = unsafe { core.opaque_target_lease_unchecked(binding) }.expect("exact opaque lease");
    let pending = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        TargetDropProbe(drops),
        SurfaceMetrics::initial(320, 240),
    );
    let transition = core.finish_window_install(binding, pending);
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    assert!(!transition.directive().exits());
    binding
}

fn enqueue_click<F>(
    core: &mut NativeEventLoopCore<Host<F>>,
    binding: NativeWindowBinding,
    x: f32,
    y: f32,
) where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
{
    assert_eq!(
        core.application().pending_window_input_count(binding),
        Some(0)
    );
    for event in fixture::click(x, y) {
        assert!(core.application_mut().enqueue_window_event(binding, event));
    }
    assert_eq!(
        core.application().pending_window_input_count(binding),
        Some(2)
    );
}

fn drive_frame<F>(
    core: &mut NativeEventLoopCore<Host<F>>,
    binding: NativeWindowBinding,
    observed: &Observations,
) where
    F: FnOnce(&mut Lifecycle, &[NativeInitialWindowTarget]) -> Publication,
{
    let sequence = observed.frames.borrow().len() + 1;
    let frame = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(frame.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(!frame.directive().exits());
    assert!(!core.application().recovery_requested());
    assert_eq!(
        core.application().pending_window_input_count(binding),
        Some(0)
    );
    assert_eq!(observed.frames.borrow().len(), sequence);
    let expected_id = RenderFrameId::new(sequence as u64).expect("positive global frame ID");
    assert_eq!(observed.frames.borrow().last().unwrap().1, expected_id);
    assert_eq!(
        observed.renders.each_ref().map(|count| count.get()),
        observed.presents.each_ref().map(|count| count.get())
    );
    assert_eq!(
        core.application()
            .last_ui_frame_costs()
            .expect("actual UI owner measurements")
            .frame_sequence,
        sequence as u64
    );
}

#[test]
fn dynamic_core_runs_the_full_lifecycle_script_and_retains_the_same_owner_after_loss() {
    let loss = Rc::new(Cell::new(false));
    let observed = Rc::new(Observations::default());
    let bootstrap_begins = Rc::new(Cell::new(0));
    let second_ready = Rc::new(Cell::new(false));
    let target_drops: [_; 2] = std::array::from_fn(|_| Rc::new(Cell::new(0)));
    let publish_calls: [_; 2] = std::array::from_fn(|_| Rc::new(Cell::new(0)));
    let signals = Rc::new(fixture::Signals::default());
    let ids =
        [26_151_u64, 26_152].map(|id| AppWindowId::from(KeyData::from_ffi((1_u64 << 32) | id)));
    let bootstrap = Bootstrap {
        members: (0..2)
            .map(|side| {
                (
                    MockBackend {
                        side,
                        loss: Rc::clone(&loss),
                        observed: Rc::clone(&observed),
                        services: NullRenderServices,
                    },
                    if side == 0 {
                        Rc::new(Cell::new(true))
                    } else {
                        Rc::clone(&second_ready)
                    },
                )
            })
            .collect(),
        begins: Rc::clone(&bootstrap_begins),
    };
    let mut prepared =
        ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<MockBackend>::new());
    assert!(matches!(
        prepared.install_application_resources_and_extensions(fixture::app_resources(), Vec::new()),
        LifecycleApplicationStartupOutcome::Installed { change: None }
    ));
    let lifecycle = prepared
        .attach_ui()
        .unwrap_or_else(|_| panic!("one real lifecycle UI authority"));
    let origin = lifecycle.origin();
    let initial_signals = Rc::clone(&signals);
    let initial_calls = Rc::clone(&publish_calls[0]);
    let (mut app, startup) = NativeLifecycleApplication::new(
        lifecycle,
        vec![initial(ids[0])],
        bootstrap,
        move |lifecycle, targets| {
            initial_calls.set(initial_calls.get() + 1);
            assert_eq!(
                targets.len(),
                1,
                "B cannot participate in the initial barrier"
            );
            assert_eq!(targets[0].platform_window(), ids[0]);
            publish(lifecycle, &targets[0], 0, initial_signals)
        },
    )
    .unwrap_or_else(|_| panic!("one initial native request"));
    app.set_frame_timings_enabled(true);
    let mut core = NativeEventLoopCore::new(app);
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), ids[0]);
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    let first = begin_install(&mut core, 26_151, ids[0], Rc::clone(&target_drops[0]));
    assert_eq!(bootstrap_begins.get(), 1);
    for _ in 0..8 {
        if core.state(first) == Some(NativeWindowEventState::Open) {
            break;
        }
        assert!(!core.poll_host_turn().directive().exits());
    }
    assert_eq!(core.state(first), Some(NativeWindowEventState::Open));
    assert_eq!(publish_calls[0].get(), 1);
    let a = core
        .application()
        .lifecycle_window(ids[0])
        .expect("actual committed A");
    drive_frame(&mut core, first, &observed);
    assert!(!signals.snapshot(0).initialized);
    enqueue_click(&mut core, first, 20.0, 60.0);
    drive_frame(&mut core, first, &observed);
    let setup = script::capture(&signals);
    let child = setup
        .child_id
        .expect("A setup created the original child Entity");
    let a_setup = setup.snapshots[0].clone();
    assert!(a_setup.initialized && a_setup.movable_present);
    assert_eq!(observed.frames.borrow().len(), 2);
    assert_eq!(
        observed.surfaces.each_ref().map(|count| count.get()),
        [1, 0]
    );
    assert_eq!(observed.renders.each_ref().map(|count| count.get()), [2, 0]);
    assert_eq!(bootstrap_begins.get(), 1);
    assert_eq!(core.registry().len(), 1);
    assert!(core.application().lifecycle_window(ids[1]).is_none());

    core.application_mut()
        .queue_window_open(initial(ids[1]))
        .expect("queue B after A setup completed");
    assert_eq!(
        bootstrap_begins.get(),
        1,
        "queueing a description cannot bootstrap B"
    );
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), ids[1]);
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    assert_eq!(bootstrap_begins.get(), 1);
    let second = begin_install(&mut core, 26_152, ids[1], Rc::clone(&target_drops[1]));
    assert_eq!(bootstrap_begins.get(), 2);
    let dynamic_signals = Rc::clone(&signals);
    let dynamic_calls = Rc::clone(&publish_calls[1]);
    let mut continuation = Some(
        move |lifecycle: &mut Lifecycle, target: &NativeInitialWindowTarget| {
            dynamic_calls.set(dynamic_calls.get() + 1);
            assert_eq!(target.platform_window(), ids[1]);
            publish(lifecycle, target, 1, dynamic_signals)
        },
    );
    assert!(
        core.application_mut()
            .publish_queued_window(second, &mut continuation)
            .unwrap()
            .is_none()
    );
    assert!(continuation.is_some());
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    assert!(continuation.is_some());
    assert_eq!(publish_calls[1].get(), 0);
    assert_eq!(observed.surfaces[1].get(), 0);
    assert_eq!(signals.snapshot(1).root_renders, 0);
    second_ready.set(true);
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    assert_eq!(observed.surfaces[1].get(), 1);
    assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
    let publication = core
        .application_mut()
        .publish_queued_window(second, &mut continuation)
        .expect("publish the exact ready dynamic target")
        .expect("the same saved continuation is called once");
    assert!(continuation.is_none());
    assert_eq!(publish_calls[1].get(), 1);
    let b = match &publication.value {
        LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("dynamic fixture B returns its complete committed typed result"),
    };
    assert!(
        matches!(publication.disposition, NativeInitialWindowPublicationDisposition::Committed { windows } if windows == vec![b])
    );
    assert_ne!(a.scope(), b.scope());
    assert_eq!(core.application().lifecycle().origin(), origin);
    assert_eq!(signals.snapshot(0), a_setup);
    assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
    let accepted = core.application_mut().poll_window_install(second);
    let NativeWindowInstallOutcome::Accepted {
        installed,
        directive,
    } = accepted
    else {
        panic!("only the real installed receipt can open B")
    };
    assert_eq!(installed.binding(), second);
    let accepted = core.finish_window_install(
        second,
        NativeWindowInstallOutcome::accepted(installed, directive),
    );
    assert_eq!(
        accepted.disposition(),
        NativeEventLoopDisposition::InstallAccepted
    );
    assert!(accepted.requests_redraw());
    assert_eq!(core.state(second), Some(NativeWindowEventState::Open));
    drive_frame(&mut core, second, &observed);
    assert!(!signals.snapshot(1).initialized);
    enqueue_click(&mut core, second, 20.0, 60.0);
    drive_frame(&mut core, second, &observed);
    script::validate_setup(&signals).expect("both real setup frames match the independent oracle");
    assert_eq!(signals.child_id.get(), Some(child));
    assert_eq!(signals.snapshot(0), a_setup);
    assert_eq!(observed.frames.borrow().len(), 4);

    let bindings = [first, second];
    for action in 0..16 {
        let (_, side, x, y) = script::INPUTS[action % 8];
        let prior_handler = signals.last_child_action_scope.get();
        enqueue_click(&mut core, bindings[side], x, y);
        drive_frame(&mut core, bindings[side], &observed);
        let active = script::capture(&signals);
        assert_eq!(active.child_id, Some(child));
        assert_eq!(active.child_drops, 0);
        drive_frame(&mut core, bindings[1 - side], &observed);
        let mut pair = script::capture(&signals);
        pair.snapshots[side] = active.snapshots[side].clone();
        script::validate_pair_observation(action, &pair, child)
            .expect("each Window's own requested frame matches the literal script state");
        script::validate_pair(action, &signals, child)
            .expect("the completed pair matches its literal script state");
        assert_eq!(observed.frames.borrow().len(), 6 + action * 2);
        assert_eq!(core.application().lifecycle_window(ids[0]), Some(a));
        assert_eq!(core.application().lifecycle_window(ids[1]), Some(b));
        assert_eq!(core.application().lifecycle().origin(), origin);
        if action % 8 == 3 {
            assert_eq!(signals.last_child_action_scope.get(), prior_handler);
        }
    }
    assert_eq!(observed.frames.borrow().len(), 36);
    assert_eq!(
        observed.renders.each_ref().map(|count| count.get()),
        [18, 18]
    );
    assert_eq!(signals.child_id.get(), Some(child));
    assert_eq!(signals.child_count.get(), 4);

    let close = core.handle_captured_window_event(second, &WindowEvent::CloseRequested);
    assert!(!close.directive().exits());
    for _ in 0..8 {
        if core.state(second) == Some(NativeWindowEventState::ReleasedAwaitingDestroyed) {
            break;
        }
        assert!(!core.poll_host_turn().directive().exits());
    }
    assert_eq!(
        core.state(second),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        observed.release_starts.each_ref().map(|count| count.get()),
        [0, 1]
    );
    assert_eq!(
        observed.release_acks.each_ref().map(|count| count.get()),
        [0, 1]
    );
    assert_eq!(target_drops.each_ref().map(|count| count.get()), [0, 1]);
    let destroyed = core.handle_captured_window_event(second, &WindowEvent::Destroyed);
    assert_eq!(
        destroyed.disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert!(!destroyed.directive().exits());
    assert_eq!(core.state(second), None);
    assert_eq!(core.registry().resolve_application(ids[1]), None);
    assert_eq!(core.registry().len(), 1);
    assert_eq!(core.application().lifecycle_window(ids[1]), None);
    assert_eq!(
        signals.local_drops.each_ref().map(|count| count.get()),
        [0, 1]
    );
    assert_eq!(signals.child_drops.get(), 0);
    enqueue_click(&mut core, first, 20.0, 140.0);
    drive_frame(&mut core, first, &observed);
    script::validate_after_close(&signals, child)
        .expect("the same child responds after exact B destruction");
    assert_eq!(observed.frames.borrow().len(), 37);
    assert_eq!(
        observed.renders.each_ref().map(|count| count.get()),
        [19, 18]
    );
    assert_eq!(
        observed.presents.each_ref().map(|count| count.get()),
        [19, 18]
    );
    assert_eq!(
        core.application().pending_window_input_count(first),
        Some(0)
    );
    assert_eq!(
        observed.discards.each_ref().map(|count| count.get()),
        [0, 0]
    );

    let publication = core
        .application()
        .lifecycle()
        .current_window_publication(a)
        .expect("exact pre-loss A head");
    let before_loss = script::snapshots(&signals);
    loss.set(true);
    enqueue_click(&mut core, first, 20.0, 60.0);
    let fenced = core.handle_captured_window_event(first, &WindowEvent::RedrawRequested);
    assert_eq!(
        fenced.disposition(),
        NativeEventLoopDisposition::FrameDriven
    );
    assert!(fenced.directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(
        core.application().pending_window_input_count(first),
        Some(2)
    );
    assert!(core.application().last_ui_frame_costs().is_none());
    assert_eq!(observed.frames.borrow().len(), 37);
    assert_eq!(
        observed.renders.each_ref().map(|count| count.get()),
        [19, 18]
    );
    assert_eq!(
        observed.presents.each_ref().map(|count| count.get()),
        [19, 18]
    );
    assert_eq!(script::snapshots(&signals), before_loss);
    assert_eq!(target_drops.each_ref().map(|count| count.get()), [0, 1]);
    let first_failure = RuntimeRestartReason::UiWindowExecutionFailed {
        window: a.scope(),
        publication,
        phase: UiWindowExecutionPhase::Dispatch,
        port_code: 0x13_0f,
    };
    assert!(
        startup.take().is_none(),
        "the live handler still owns the original typed A result"
    );
    drop(core.into_application());
    match startup
        .take()
        .expect("consuming the native application returns original startup T")
    {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
        } => assert_eq!(windows, vec![a]),
        _ => panic!("dynamic B must not overwrite A's original typed startup result"),
    }
    let owner = startup
        .take_owner()
        .expect("the same sole native lifecycle owner is returned");
    assert!(startup.take_owner().is_none());
    assert_eq!(owner.lifecycle().origin(), origin);
    assert!(owner.lifecycle().recovery_requested());
    let mut lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("runtime retains A and B has genuinely released"));
    assert_eq!(lifecycle.origin(), origin);
    assert_eq!(
        lifecycle.with_window_target_install(ids[1], |_| ()),
        Err(LifecycleWindowTargetInstallError::RuntimeRecovery(
            first_failure.clone()
        ))
    );
    let mut recovery = match lifecycle.begin_recovery(RecoveryMode::NativeRestart) {
        LifecycleRecoveryBegin::Coordinating(recovery) => recovery,
        LifecycleRecoveryBegin::Continue(_) => {
            panic!("reported loss keeps the same recovery authority")
        }
    };
    let mut terminal = None;
    for _ in 0..64 {
        if let RecoveryPoll::Outcome(outcome) = recovery.poll() {
            terminal = Some(*outcome);
            break;
        }
    }
    match terminal.expect("same-owner recovery must terminate within 64 polls") {
        RecoveryOutcome::RetainedAtProcessBoundary {
            mode: RecoveryMode::NativeRestart,
            target: RecoveryTarget::Runtime,
            first_failure: observed_failure,
            shutdown,
            ..
        } => {
            assert_eq!(observed_failure, first_failure);
            assert_eq!(
                shutdown.disposition(),
                RecoveryShutdownDisposition::RetainedAtProcessBoundary
            );
            assert_eq!(shutdown.blocked_windows(), 1);
            assert_eq!(shutdown.blocked_window_scopes(), &[a.scope()]);
            assert_eq!(shutdown.leaked_unknown_targets(), 0);
        }
        other => panic!("quarantined A cannot claim successful release or restart: {other:?}"),
    }
    assert_eq!(bootstrap_begins.get(), 2);
    assert_eq!(publish_calls.each_ref().map(|count| count.get()), [1, 1]);
    assert_eq!(observed.frames.borrow().len(), 37);
    assert_eq!(
        observed.release_acks.each_ref().map(|count| count.get()),
        [0, 1]
    );
    assert_eq!(target_drops.each_ref().map(|count| count.get()), [0, 1]);
    drop(recovery);
    assert_eq!(target_drops.each_ref().map(|count| count.get()), [0, 1]);
}
