//! Dynamic Window tests over the real native core with opaque mock targets.
//! Mock render/present counts are not evidence of real GPU or OS Window execution.

use super::*;

use fret_core::Px;
use fret_host_winit::{
    NativeInitialWindowFailure, NativeWindowInstallOutcome, NativeWindowRegistry,
};
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{LifecycleFinalExitOutcome, LifecycleWindowTargetInstallError};
use fret_runtime::recovery::{RecoveryMode, RecoveryTarget};
use fret_ui::ParentElement;
use fret_ui::action::ActivateReason;
use fret_ui::authoring::{ActivateOutcome, pressable};
use fret_ui::element::{LayoutStyle, Length, PressableProps, SizeStyle};
use winit::dpi::PhysicalPosition;
use winit::event::{ButtonSource, ElementState, MouseButton, PointerKind};

struct DynamicRoot<const KIND: u8> {
    clicks: Rc<Cell<usize>>,
    renders: Rc<Cell<usize>>,
    drops: Rc<Cell<usize>>,
}

impl<const KIND: u8> View for DynamicRoot<KIND> {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<KIND> {
        self.renders.set(self.renders.get() + 1);
        pressable(PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(40.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        })
        .on_activate(cx.listener(|view, reason, _| {
            assert_eq!(reason, ActivateReason::Pointer);
            view.clicks.set(view.clicks.get() + 1);
            Ok(ActivateOutcome::none())
        }))
        .child(TextProps::new(format!("dynamic root {KIND}")))
    }
}

impl<const KIND: u8> Drop for DynamicRoot<KIND> {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

fn request(raw: u64) -> LifecycleWindowRequest {
    LifecycleWindowRequest::new(
        application(raw),
        ScopeKey::from_u128(0x16_0000 + u128::from(raw)),
        "dynamic native Window",
        None,
    )
}

fn initial(raw: u64) -> NativeLifecycleInitialWindow {
    NativeLifecycleInitialWindow::new(
        application(raw),
        WindowAttributes::default().with_title(format!("dynamic {raw}")),
    )
}

fn publish_root<R: View>(
    lifecycle: &mut BootstrapLifecycle<FamilyBootstrap>,
    target: &NativeInitialWindowTarget,
    request: LifecycleWindowRequest,
    root: R,
) -> RootPublication<R> {
    assert_eq!(target.platform_window(), request.platform_window());
    let value = lifecycle.open_initial_window_static_batch(
        LifecycleInitialWindowRequest::new(request, root),
        |cx| {
            let window = cx.window(0).expect("one exact staged dynamic Window");
            let root = cx
                .take_static_roots::<LifecycleInitialWindowRequest<R>>()
                .expect("the concrete dynamic root type");
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one initial-publication authorization for the new Window");
            port.ui_mut()
                .publish_initial_window_static_batch(
                    authorization,
                    InitialWindowUiBatchMember::new(
                        window.platform_window(),
                        target.bounds,
                        "dynamic-root",
                        root,
                    ),
                    false,
                )
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_90))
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
        LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired { windows, .. } => {
            NativeInitialWindowPublicationDisposition::RecoveryRequired {
                windows: windows.clone(),
            }
        }
    };
    NativeInitialWindowPublication { disposition, value }
}

fn publisher<R: View>(
    request: LifecycleWindowRequest,
    root: R,
    calls: Rc<Cell<usize>>,
) -> impl FnOnce(
    &mut BootstrapLifecycle<FamilyBootstrap>,
    &NativeInitialWindowTarget,
) -> RootPublication<R> {
    move |lifecycle, target| {
        calls.set(calls.get() + 1);
        publish_root(lifecycle, target, request, root)
    }
}

fn begin_opaque_install<F, T>(
    core: &mut NativeEventLoopCore<StartupApplication<FamilyBootstrap, F, T>>,
    raw: u64,
    drops: Rc<Cell<usize>>,
) -> NativeWindowBinding
where
    F: FnOnce(
        &mut BootstrapLifecycle<FamilyBootstrap>,
        &InitialTargets,
    ) -> NativeInitialWindowPublication<T>,
{
    let binding = core
        .begin_window_install(native(raw as usize), application(raw))
        .expect("fresh core-issued binding");
    let lease = opaque_target_lease(core, binding).expect("original opaque target authority");
    let outcome = core.application_mut().begin_opaque_window_install(
        binding,
        lease,
        support::DropProbe(drops),
        SurfaceMetrics::initial(320, 200),
    );
    assert_eq!(
        core.finish_window_install(binding, outcome).disposition(),
        NativeEventLoopDisposition::InstallPending
    );
    binding
}

fn accept_initial<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) {
    for _ in 0..4 {
        if core.state(binding) == Some(NativeWindowEventState::Open) {
            return;
        }
        let poll = core.poll_host_turn();
        assert!(!poll.directive().exits());
    }
    assert_eq!(core.state(binding), Some(NativeWindowEventState::Open));
}

fn frame<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) {
    let frame = core.handle_captured_window_event(binding, &WindowEvent::RedrawRequested);
    assert_eq!(frame.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(!frame.directive().exits());
}

fn click<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) {
    let position = PhysicalPosition::new(16.0, 16.0);
    for event in [
        WindowEvent::Focused(true),
        WindowEvent::PointerEntered {
            device_id: None,
            position,
            primary: true,
            kind: PointerKind::Mouse,
        },
        WindowEvent::PointerButton {
            device_id: None,
            state: ElementState::Pressed,
            position,
            primary: true,
            button: ButtonSource::Mouse(MouseButton::Left),
        },
        WindowEvent::PointerButton {
            device_id: None,
            state: ElementState::Released,
            position,
            primary: true,
            button: ButtonSource::Mouse(MouseButton::Left),
        },
    ] {
        let turn = core.handle_captured_window_event(binding, &event);
        assert_eq!(
            turn.disposition(),
            NativeEventLoopDisposition::EventDispatched
        );
        assert!(!turn.directive().exits());
    }
}

fn close<A: NativeEventLoopApplication>(
    core: &mut NativeEventLoopCore<A>,
    binding: NativeWindowBinding,
) {
    let close = core.handle_captured_window_event(binding, &WindowEvent::CloseRequested);
    assert!(!close.directive().exits());
    for _ in 0..4 {
        if core.state(binding) == Some(NativeWindowEventState::ReleasedAwaitingDestroyed) {
            break;
        }
        assert!(!core.poll_host_turn().directive().exits());
    }
    assert_eq!(
        core.state(binding),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        core.handle_captured_window_event(binding, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
}

#[test]
fn queued_window_bootstraps_after_the_first_frame_and_keeps_its_exact_receipt() {
    let first_backend = MockBackend::new(0);
    let second_backend = MockBackend::new(0);
    let first_render = Rc::clone(&first_backend.render_calls);
    let first_present = Rc::clone(&first_backend.present_calls);
    let second_render = Rc::clone(&second_backend.render_calls);
    let second_present = Rc::clone(&second_backend.present_calls);
    let second_bind = Rc::clone(&second_backend.create_surface_calls);
    let second_release = Rc::clone(&second_backend.poll_release_calls);
    let second_ready = Rc::new(Cell::new(false));
    let first_target_drops = Rc::new(Cell::new(0));
    let second_target_drops = Rc::new(Cell::new(0));
    let first_root_drops = Rc::new(Cell::new(0));
    let second_root_drops = Rc::new(Cell::new(0));
    let first_clicks = Rc::new(Cell::new(0));
    let second_clicks = Rc::new(Cell::new(0));
    let first_authoring = Rc::new(Cell::new(0));
    let second_authoring = Rc::new(Cell::new(0));
    let bootstrap = FamilyBootstrap {
        members: [
            (first_backend, Rc::new(Cell::new(true)), false),
            (second_backend, Rc::clone(&second_ready), false),
        ]
        .into(),
    };
    let app = single_application(
        request(701),
        DynamicRoot::<1> {
            clicks: Rc::clone(&first_clicks),
            renders: Rc::clone(&first_authoring),
            drops: Rc::clone(&first_root_drops),
        },
        bootstrap,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), application(701));
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    let first = begin_opaque_install(&mut core, 701, Rc::clone(&first_target_drops));
    assert!(
        core.application_mut()
            .window_publication_elements(first, true)
            .unwrap()
            .is_none(),
        "unaccepted targets grant no current observation"
    );
    accept_initial(&mut core, first);
    frame(&mut core, first);
    let count = core
        .application_mut()
        .window_publication_elements(first, false)
        .unwrap()
        .expect("accepted current observation");
    assert!(count.inspection().is_none());
    let full = core
        .application_mut()
        .window_publication_elements(first, true)
        .unwrap()
        .expect("explicit full observation");
    assert_eq!(full.publication_id(), count.publication_id());
    assert_eq!(full.record_count(), count.record_count());
    assert_eq!(full.platform_window(), first.application());
    assert!(full.inspection().unwrap().node(full.root()).is_some());
    assert_eq!(first_render.get(), 1);
    assert_eq!(first_present.get(), 1);
    assert_eq!(second_render.get(), 0);
    assert_eq!(
        second_bind.get(),
        0,
        "B has no prebound target before it is queued"
    );
    let first_window = core
        .application()
        .lifecycle_window(application(701))
        .unwrap();

    core.application_mut()
        .queue_window_open(initial(702))
        .expect("A committed before B is queued");
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), application(702));
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    let second = begin_opaque_install(&mut core, 702, Rc::clone(&second_target_drops));
    assert!(
        core.application_mut()
            .window_publication_elements(second, true)
            .unwrap()
            .is_none()
    );
    let calls = Rc::new(Cell::new(0));
    let mut continuation = Some(publisher(
        request(702),
        DynamicRoot::<2> {
            clicks: Rc::clone(&second_clicks),
            renders: Rc::clone(&second_authoring),
            drops: Rc::clone(&second_root_drops),
        },
        Rc::clone(&calls),
    ));
    assert!(
        core.application_mut()
            .publish_queued_window(second, &mut continuation)
            .unwrap()
            .is_none()
    );
    assert!(continuation.is_some());
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    assert_eq!(calls.get(), 0);
    assert_eq!(second_authoring.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    second_ready.set(true);
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    assert_eq!(second_bind.get(), 1);
    assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
    assert_eq!(
        core.handle_captured_window_event(second, &WindowEvent::RedrawRequested)
            .disposition(),
        NativeEventLoopDisposition::RejectedWindowState
    );
    let publication = core
        .application_mut()
        .publish_queued_window(second, &mut continuation)
        .expect("the exact dynamic target admits its caller-owned continuation")
        .expect("ready dynamic bootstrap publishes synchronously");
    assert!(continuation.is_none());
    assert_eq!(calls.get(), 1);
    let second_window = match publication.value {
        LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("concrete View B must commit through the same lifecycle"),
    };
    assert_eq!(second_window.platform_window(), application(702));
    assert_ne!(second_window, first_window);
    assert_eq!(core.application().lifecycle().origin(), origin);
    assert_eq!(
        core.application().lifecycle_window(application(701)),
        Some(first_window)
    );
    assert_eq!(
        core.application().lifecycle_window(application(702)),
        Some(second_window)
    );
    assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
    let outcome = core.application_mut().poll_window_install(second);
    let NativeWindowInstallOutcome::Accepted {
        installed,
        directive,
    } = outcome
    else {
        panic!("only the original dynamic install receipt can authorize Open");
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
    frame(&mut core, second);
    assert_eq!(second_render.get(), 1);
    assert_eq!(second_present.get(), 1);

    click(&mut core, second);
    assert!(
        core.application()
            .pending_window_input_count(second)
            .unwrap()
            >= 2
    );
    frame(&mut core, second);
    assert_eq!(second_clicks.get(), 1);
    assert_eq!(first_clicks.get(), 0);
    assert_eq!(
        core.application().pending_window_input_count(second),
        Some(0)
    );
    click(&mut core, first);
    frame(&mut core, first);
    assert_eq!(first_clicks.get(), 1);
    assert_eq!(second_clicks.get(), 1);
    close(&mut core, second);
    assert!(
        core.application_mut()
            .window_publication_elements(second, true)
            .unwrap()
            .is_none(),
        "closed binding has no publication observation"
    );
    assert_eq!(second_release.get(), 1);
    assert_eq!(second_target_drops.get(), 1);
    assert_eq!(second_root_drops.get(), 1);
    assert_eq!(first_target_drops.get(), 0);
    assert_eq!(core.application().lifecycle_window(application(702)), None);
    let error = core
        .application_mut()
        .queue_window_open(initial(702))
        .expect_err("closed platform IDs remain reserved for the lifetime of this owner");
    let (failure, returned) = *error;
    assert_eq!(failure, NativeInitialWindowFailure::InvalidFamily);
    assert_eq!(returned.platform_window(), application(702));
    click(&mut core, first);
    frame(&mut core, first);
    assert_eq!(first_clicks.get(), 2);
    assert_eq!(first_render.get(), 3);
    assert_eq!(first_present.get(), 3);
    assert_eq!(second_render.get(), 2);
    assert!(!core.application().recovery_requested());
    close(&mut core, first);
    assert_eq!(first_target_drops.get(), 1);
    assert_eq!(first_root_drops.get(), 1);
    assert!(
        startup.take().is_none(),
        "dynamic T cannot overwrite or expose initial T early"
    );
    drop(core);
    match startup.take().expect("original initial result") {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
            cleanup: NativeInitialWindowCleanup::Released,
        } => assert_eq!(windows, vec![first_window]),
        _ => panic!("the initial slot retains only A's original typed result"),
    }
    let owner = startup
        .take_owner()
        .expect("the same native owner is returned");
    assert_eq!(owner.lifecycle().origin(), origin);
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("both exact targets were released"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}

#[test]
fn queued_admission_and_foreign_bindings_leave_the_original_continuation_untouched() {
    let second_ready = Rc::new(Cell::new(false));
    let bootstrap = FamilyBootstrap {
        members: [
            (MockBackend::new(0), Rc::new(Cell::new(true)), false),
            (MockBackend::new(0), Rc::clone(&second_ready), false),
        ]
        .into(),
    };
    let app = single_application(request(711), RootView, bootstrap);
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    let error = core
        .application_mut()
        .queue_window_open(initial(712))
        .expect_err("dynamic requests cannot enter the initial barrier");
    let (failure, returned) = *error;
    assert_eq!(failure, NativeInitialWindowFailure::LifecycleUnavailable);
    assert_eq!(returned.platform_window(), application(712));
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let first = begin_opaque_install(&mut core, 711, Rc::new(Cell::new(0)));
    accept_initial(&mut core, first);
    frame(&mut core, first);
    core.application_mut().queue_window_open(returned).unwrap();
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), application(712));
    for raw in [711, 712] {
        let (failure, returned) = *core
            .application_mut()
            .queue_window_open(initial(raw))
            .expect_err("queued and accepted platform IDs cannot be duplicated");
        assert_eq!(failure, NativeInitialWindowFailure::InvalidFamily);
        assert_eq!(returned.platform_window(), application(raw));
    }
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    let second = begin_opaque_install(&mut core, 712, Rc::new(Cell::new(0)));
    let drops = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let mut continuation = Some(publisher(
        request(712),
        CountedRootView {
            drops: Rc::clone(&drops),
        },
        Rc::clone(&calls),
    ));
    let mut foreign_registry = NativeWindowRegistry::default();
    let foreign = foreign_registry
        .bind(native(999), application(999))
        .unwrap();
    let stale = foreign_registry
        .bind(second.native(), second.application())
        .unwrap();
    foreign_registry
        .unbind(stale.native(), stale.generation())
        .unwrap();
    let different_generation = foreign_registry
        .bind(second.native(), second.application())
        .unwrap();
    assert_ne!(different_generation.generation(), second.generation());
    for binding in [foreign, different_generation] {
        assert!(
            core.application_mut()
                .window_publication_elements(binding, true)
                .unwrap()
                .is_none(),
            "foreign generations have no observation"
        );
        assert!(matches!(
            core.application_mut()
                .publish_queued_window(binding, &mut continuation),
            Err(NativeInitialWindowFailure::TargetInstall)
        ));
        assert!(continuation.is_some());
        assert_eq!(calls.get(), 0);
        assert_eq!(drops.get(), 0);
        assert!(!core.application().recovery_requested());
    }
    assert!(matches!(
        core.application_mut()
            .publish_queued_window(first, &mut continuation),
        Err(NativeInitialWindowFailure::PublicationProtocol)
    ));
    assert!(
        core.application_mut()
            .publish_queued_window(second, &mut continuation)
            .unwrap()
            .is_none()
    );
    assert!(continuation.is_some());
    assert_eq!(calls.get(), 0);
    assert_eq!(drops.get(), 0);

    // Entries are bounded over the owner's entire lifetime, not merely its open native Windows.
    for raw in 713..=718 {
        core.application_mut()
            .queue_window_open(initial(raw))
            .unwrap();
    }
    let (failure, returned) = *core
        .application_mut()
        .queue_window_open(initial(719))
        .expect_err("the ninth lifetime entry must reject");
    assert_eq!(failure, NativeInitialWindowFailure::InvalidFamily);
    assert_eq!(returned.platform_window(), application(719));
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(
        requests
            .iter()
            .map(|request| request.application())
            .collect::<Vec<_>>(),
        (713..=718).map(application).collect::<Vec<_>>()
    );
    assert!(
        core.application_mut()
            .take_window_open_requests()
            .is_empty()
    );
    assert!(!core.application().recovery_requested());
    drop(continuation);
    assert_eq!(
        drops.get(),
        1,
        "only composition drops an uncalled dynamic root"
    );
    drop(core);
    assert!(matches!(
        startup.take(),
        Some(NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { .. },
            ..
        })
    ));
}

#[test]
fn dynamic_publication_panic_or_recovery_retains_the_same_owner_without_false_acceptance() {
    for panics in [false, true] {
        let first_backend = MockBackend::new(0);
        let second_backend = MockBackend::new(0);
        let release_calls = [
            Rc::clone(&first_backend.poll_release_calls),
            Rc::clone(&second_backend.poll_release_calls),
        ];
        let first_target_drops = Rc::new(Cell::new(0));
        let second_target_drops = Rc::new(Cell::new(0));
        let root_drops = Rc::new(Cell::new(0));
        let calls = Rc::new(Cell::new(0));
        let bootstrap = FamilyBootstrap {
            members: [
                (first_backend, Rc::new(Cell::new(true)), false),
                (second_backend, Rc::new(Cell::new(true)), false),
            ]
            .into(),
        };
        let app = single_application(request(721), RootView, bootstrap);
        let origin = app.lifecycle().origin();
        let startup = app.startup_custody();
        let mut core = NativeEventLoopCore::new(app);
        assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
        let first = begin_opaque_install(&mut core, 721, Rc::clone(&first_target_drops));
        accept_initial(&mut core, first);
        frame(&mut core, first);
        let first_window = core
            .application()
            .lifecycle_window(application(721))
            .unwrap();
        core.application_mut()
            .queue_window_open(initial(722))
            .unwrap();
        assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
        let second = begin_opaque_install(&mut core, 722, Rc::clone(&second_target_drops));
        assert_eq!(core.poll_host_turn().pending_installs(), 1);
        let root = CountedRootView {
            drops: Rc::clone(&root_drops),
        };
        let observed_calls = Rc::clone(&calls);
        let mut continuation = Some(
            move |lifecycle: &mut BootstrapLifecycle<FamilyBootstrap>,
                  target: &NativeInitialWindowTarget| {
                observed_calls.set(observed_calls.get() + 1);
                let mut publication = publish_root(lifecycle, target, request(722), root);
                let NativeInitialWindowPublicationDisposition::Committed { windows } =
                    &publication.disposition
                else {
                    panic!("the dynamic Window commits before the injected publication failure");
                };
                let windows = windows.clone();
                if panics {
                    panic!("dynamic publisher panicked after committing the real Window");
                }
                lifecycle.request_recovery(
                    RecoveryMode::NativeRestart,
                    RecoveryTarget::Runtime,
                    RuntimeRestartReason::UiPlacementWorkFailed,
                );
                publication.disposition =
                    NativeInitialWindowPublicationDisposition::RecoveryRequired { windows };
                publication
            },
        );
        let result = core
            .application_mut()
            .publish_queued_window(second, &mut continuation);
        if panics {
            assert!(matches!(
                result,
                Err(NativeInitialWindowFailure::PublicationPanicked)
            ));
        } else {
            let publication = match result {
                Ok(Some(publication)) => publication,
                _ => panic!("a called recovery continuation returns its complete typed result"),
            };
            assert!(matches!(
                publication.disposition,
                NativeInitialWindowPublicationDisposition::RecoveryRequired { .. }
            ));
            assert!(
                matches!(publication.value, LifecycleInitialWindowStaticOpenOutcome::Committed { ref windows } if windows.len() == 1 && windows[0].platform_window() == application(722))
            );
        }
        assert!(continuation.is_none());
        assert_eq!(calls.get(), 1);
        assert!(core.application().recovery_requested());
        assert_eq!(core.application().lifecycle().origin(), origin);
        assert_eq!(root_drops.get(), 0);
        assert_eq!(first_target_drops.get(), 0);
        assert_eq!(second_target_drops.get(), 0);
        assert_eq!(release_calls.each_ref().map(|calls| calls.get()), [0; 2]);
        assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
        let failed = core.application_mut().poll_window_install(second);
        assert!(matches!(
            failed,
            NativeWindowInstallOutcome::RecoveryRequired { .. }
        ));
        let transition = core.finish_window_install(second, failed);
        assert_eq!(
            transition.disposition(),
            NativeEventLoopDisposition::InstallRecoveryRequired
        );
        assert!(!transition.releases_window());
        assert_eq!(core.state(second), Some(NativeWindowEventState::Closing));
        assert_eq!(
            startup.cleanup(),
            NativeInitialWindowCleanup::RetainedForRecovery
        );

        let retained_drops = Rc::new(Cell::new(0));
        let retained_calls = Rc::new(Cell::new(0));
        let mut uncalled = Some(publisher(
            request(723),
            CountedRootView {
                drops: Rc::clone(&retained_drops),
            },
            Rc::clone(&retained_calls),
        ));
        assert!(matches!(
            core.application_mut()
                .publish_queued_window(second, &mut uncalled),
            Err(NativeInitialWindowFailure::LifecycleUnavailable)
        ));
        assert!(uncalled.is_some());
        assert_eq!(retained_calls.get(), 0);
        assert_eq!(retained_drops.get(), 0);
        let (failure, returned) = *core
            .application_mut()
            .queue_window_open(initial(723))
            .expect_err("recovery forbids another target request");
        assert_eq!(failure, NativeInitialWindowFailure::LifecycleUnavailable);
        assert_eq!(returned.platform_window(), application(723));
        drop(uncalled);
        assert_eq!(retained_drops.get(), 1);
        drop(core);
        assert_eq!(first_target_drops.get(), 0);
        assert_eq!(second_target_drops.get(), 0);
        assert_eq!(root_drops.get(), 0);
        match startup
            .take()
            .expect("the initial slot remains the original successful T")
        {
            NativeInitialWindowStartupOutcome::Completed {
                value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
                cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
            } => assert_eq!(windows, vec![first_window]),
            _ => panic!("dynamic failure cannot replace A's initial typed result or F state"),
        }
        let owner = startup
            .take_owner()
            .expect("consuming Drop returns the sole original owner");
        assert_eq!(owner.lifecycle().origin(), origin);
        assert!(owner.lifecycle().recovery_requested());
        assert_eq!(release_calls.each_ref().map(|calls| calls.get()), [0; 2]);
        let lifecycle = owner.into_lifecycle().unwrap_or_else(|_| {
            panic!("both committed targets are retained by the same runtime lifecycle")
        });
        let mut lifecycle = lifecycle;
        assert_eq!(
            lifecycle.with_window_target_install(application(723), |_| ()),
            Err(LifecycleWindowTargetInstallError::RuntimeRecovery(
                RuntimeRestartReason::UiPlacementWorkFailed
            ))
        );
        drop(lifecycle);
        assert_eq!(first_target_drops.get(), 0);
        assert_eq!(second_target_drops.get(), 0);
        assert_eq!(root_drops.get(), 0);
    }
}

#[test]
fn closing_an_installed_dynamic_window_before_publication_drains_the_original_owner() {
    let first_backend = MockBackend::new(1);
    let second_backend = MockBackend::new(1);
    let first_render = Rc::clone(&first_backend.render_calls);
    let second_render = Rc::clone(&second_backend.render_calls);
    let first_release = Rc::clone(&first_backend.begin_release_calls);
    let first_release_polls = Rc::clone(&first_backend.poll_release_calls);
    let second_release = Rc::clone(&second_backend.begin_release_calls);
    let second_release_polls = Rc::clone(&second_backend.poll_release_calls);
    let first_target_drops = Rc::new(Cell::new(0));
    let second_target_drops = Rc::new(Cell::new(0));
    let first_root_drops = Rc::new(Cell::new(0));
    let second_root_drops = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let bootstrap = FamilyBootstrap {
        members: [
            (first_backend, Rc::new(Cell::new(true)), false),
            (second_backend, Rc::new(Cell::new(true)), false),
        ]
        .into(),
    };
    let app = single_application(
        request(731),
        CountedRootView {
            drops: Rc::clone(&first_root_drops),
        },
        bootstrap,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let first = begin_opaque_install(&mut core, 731, Rc::clone(&first_target_drops));
    accept_initial(&mut core, first);
    frame(&mut core, first);
    assert_eq!(first_render.get(), 1);
    let first_window = core
        .application()
        .lifecycle_window(application(731))
        .unwrap();

    core.application_mut()
        .queue_window_open(initial(732))
        .unwrap();
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let second = begin_opaque_install(&mut core, 732, Rc::clone(&second_target_drops));
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
    assert_eq!(core.application().lifecycle_window(application(732)), None);
    let mut continuation = Some(publisher(
        request(732),
        CountedRootView {
            drops: Rc::clone(&second_root_drops),
        },
        Rc::clone(&calls),
    ));

    let closed = core.handle_captured_window_event(second, &WindowEvent::CloseRequested);
    assert_eq!(
        closed.disposition(),
        NativeEventLoopDisposition::ClosePending
    );
    assert!(
        !closed.releases_window(),
        "one pending backend poll is not a release acknowledgement"
    );
    assert!(!closed.directive().exits());
    assert_eq!(core.state(second), Some(NativeWindowEventState::Closing));
    assert_eq!(second_release.get(), 1);
    assert_eq!(second_release_polls.get(), 1);
    assert_eq!(second_target_drops.get(), 0);
    assert_eq!(first_target_drops.get(), 0);
    assert_eq!(calls.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    assert_eq!(
        startup.failure(),
        Some(NativeInitialWindowFailure::WindowClosedBeforePublication)
    );
    assert!(matches!(
        core.application_mut()
            .publish_queued_window(second, &mut continuation),
        Err(NativeInitialWindowFailure::LifecycleUnavailable)
    ));
    assert!(
        continuation.is_some(),
        "stopping never takes composition's uncalled G"
    );

    for _ in 0..8 {
        if startup.cleanup() == NativeInitialWindowCleanup::Released {
            break;
        }
        let poll = core.poll_host_turn();
        for transition in poll.transitions() {
            assert_ne!(
                transition.disposition(),
                NativeEventLoopDisposition::InstallAccepted
            );
            if transition.binding() == Some(second) && transition.releases_window() {
                assert_eq!(second_release_polls.get(), 2);
                assert_eq!(second_target_drops.get(), 1);
            }
        }
        assert_eq!(calls.get(), 0);
        assert_eq!(second_root_drops.get(), 0);
    }
    assert_eq!(startup.cleanup(), NativeInitialWindowCleanup::Released);
    assert!(
        !core.application().recovery_requested(),
        "clean failure cleanup requires no fabricated runtime fault"
    );
    assert_eq!(core.application().lifecycle().origin(), origin);
    assert_eq!(core.application().lifecycle_window(application(731)), None);
    assert_eq!(core.application().lifecycle_window(application(732)), None);
    assert_eq!(first_release.get(), 1);
    assert_eq!(first_release_polls.get(), 2);
    assert_eq!(second_release.get(), 1);
    assert_eq!(second_release_polls.get(), 2);
    assert_eq!(first_target_drops.get(), 1);
    assert_eq!(second_target_drops.get(), 1);
    assert_eq!(first_root_drops.get(), 1);
    assert_eq!(second_root_drops.get(), 0);
    assert_eq!(second_render.get(), 0, "B never published or rendered");
    assert_eq!(
        core.state(second),
        Some(NativeWindowEventState::ReleasedAwaitingDestroyed)
    );
    assert_eq!(
        core.handle_captured_window_event(second, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    let first_closed = core.handle_captured_window_event(first, &WindowEvent::CloseRequested);
    assert!(
        first_closed.releases_window(),
        "A's original failure cleanup already acknowledged release"
    );
    assert_eq!(
        core.handle_captured_window_event(first, &WindowEvent::Destroyed)
            .disposition(),
        NativeEventLoopDisposition::DestroyedAfterRelease
    );
    assert_eq!(first_target_drops.get(), 1);
    assert_eq!(second_target_drops.get(), 1);
    drop(core);
    assert!(continuation.is_some());
    assert_eq!(calls.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    match startup
        .take()
        .expect("initial A's typed result survives failed dynamic opening")
    {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
            cleanup: NativeInitialWindowCleanup::Released,
        } => assert_eq!(windows, vec![first_window]),
        _ => panic!("closing uncalled B cannot replace the original successful T"),
    }
    let owner = startup
        .take_owner()
        .expect("the original owner returns after cleanup");
    assert_eq!(owner.lifecycle().origin(), origin);
    let lifecycle = owner
        .into_lifecycle()
        .unwrap_or_else(|_| panic!("both original targets completed real mock release"));
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    drop(continuation);
    assert_eq!(
        second_root_drops.get(),
        1,
        "only the caller drops B's uncalled root"
    );
}

#[test]
fn runtime_fatal_before_dynamic_acceptance_retains_the_original_receipt_and_first_failure() {
    let first_backend = MockBackend::new(0);
    let second_backend = MockBackend::new(0);
    let first_health = Rc::clone(&first_backend.health_mode);
    let first_render = Rc::clone(&first_backend.render_calls);
    let first_present = Rc::clone(&first_backend.present_calls);
    let second_render = Rc::clone(&second_backend.render_calls);
    let second_present = Rc::clone(&second_backend.present_calls);
    let ordinary_calls = [
        Rc::clone(&first_backend.services_calls),
        Rc::clone(&first_backend.metrics_calls),
        Rc::clone(&first_backend.render_calls),
        Rc::clone(&first_backend.present_calls),
        Rc::clone(&first_backend.discard_calls),
        Rc::clone(&first_backend.begin_release_calls),
        Rc::clone(&first_backend.poll_release_calls),
        Rc::clone(&second_backend.services_calls),
        Rc::clone(&second_backend.metrics_calls),
        Rc::clone(&second_backend.render_calls),
        Rc::clone(&second_backend.present_calls),
        Rc::clone(&second_backend.discard_calls),
        Rc::clone(&second_backend.begin_release_calls),
        Rc::clone(&second_backend.poll_release_calls),
    ];
    let first_target_drops = Rc::new(Cell::new(0));
    let second_target_drops = Rc::new(Cell::new(0));
    let first_root_drops = Rc::new(Cell::new(0));
    let second_root_drops = Rc::new(Cell::new(0));
    let second_calls = Rc::new(Cell::new(0));
    let bootstrap = FamilyBootstrap {
        members: [
            (first_backend, Rc::new(Cell::new(true)), false),
            (second_backend, Rc::new(Cell::new(true)), false),
        ]
        .into(),
    };
    let app = single_application(
        request(741),
        CountedRootView {
            drops: Rc::clone(&first_root_drops),
        },
        bootstrap,
    );
    let origin = app.lifecycle().origin();
    let startup = app.startup_custody();
    let mut core = NativeEventLoopCore::new(app);
    assert_eq!(core.application_mut().take_window_open_requests().len(), 1);
    let first = begin_opaque_install(&mut core, 741, Rc::clone(&first_target_drops));
    accept_initial(&mut core, first);
    frame(&mut core, first);
    assert_eq!(first_render.get(), 1);
    assert_eq!(first_present.get(), 1);
    let first_window = core
        .application()
        .lifecycle_window(application(741))
        .unwrap();
    let first_publication = core
        .application()
        .lifecycle()
        .current_window_publication(first_window)
        .expect("A has an exact healthy publication before the injected loss");

    core.application_mut()
        .queue_window_open(initial(742))
        .unwrap();
    let requests = core.application_mut().take_window_open_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].application(), application(742));
    let second = begin_opaque_install(&mut core, 742, Rc::clone(&second_target_drops));
    assert_eq!(core.poll_host_turn().pending_installs(), 1);
    let mut publish_second = Some(publisher(
        request(742),
        CountedRootView {
            drops: Rc::clone(&second_root_drops),
        },
        Rc::clone(&second_calls),
    ));
    let publication = core
        .application_mut()
        .publish_queued_window(second, &mut publish_second)
        .expect("the healthy dynamic B target admits its original continuation")
        .expect("B publishes synchronously after bootstrap");
    assert!(publish_second.is_none());
    assert_eq!(second_calls.get(), 1);
    let second_window = match publication.value {
        LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("B must have an actual runtime Window before testing install acceptance"),
    };
    assert_eq!(second_window.platform_window(), application(742));
    assert_eq!(
        core.application().lifecycle_window(application(742)),
        Some(second_window)
    );
    assert_eq!(core.state(second), Some(NativeWindowEventState::Installing));
    assert_eq!(second_render.get(), 0);
    assert_eq!(second_present.get(), 0);
    assert!(!core.application().recovery_requested());
    let before_failure = ordinary_calls.each_ref().map(|calls| calls.get());

    // Drive A directly: no host poll may accept B between its commit and A's health failure.
    first_health.set(FrameMode::Fatal);
    let lost = core.handle_captured_window_event(first, &WindowEvent::RedrawRequested);
    assert_eq!(lost.disposition(), NativeEventLoopDisposition::FrameDriven);
    assert!(lost.directive().exits());
    assert!(core.application().recovery_requested());
    assert_eq!(
        startup.failure(),
        None,
        "the ordinary frame requests runtime recovery without calling host fail"
    );
    assert_eq!(core.application().lifecycle().origin(), origin);
    assert_eq!(
        ordinary_calls.each_ref().map(|calls| calls.get()),
        before_failure
    );
    assert_eq!(first_target_drops.get(), 0);
    assert_eq!(second_target_drops.get(), 0);

    let uncalled_drops = Rc::new(Cell::new(0));
    let uncalled_calls = Rc::new(Cell::new(0));
    let mut uncalled = Some(publisher(
        request(743),
        CountedRootView {
            drops: Rc::clone(&uncalled_drops),
        },
        Rc::clone(&uncalled_calls),
    ));
    assert!(matches!(
        core.application_mut()
            .publish_queued_window(second, &mut uncalled),
        Err(NativeInitialWindowFailure::LifecycleUnavailable)
    ));
    assert!(uncalled.is_some());
    assert_eq!(uncalled_calls.get(), 0);
    assert_eq!(uncalled_drops.get(), 0);

    assert!(
        core.application_mut()
            .window_publication_elements(first, true)
            .unwrap()
            .is_none(),
        "recovery fences observation without replacing first failure"
    );
    assert!(
        core.application_mut()
            .window_publication_elements(second, false)
            .unwrap()
            .is_none()
    );
    let outcome = core.application_mut().poll_window_install(second);
    assert!(
        matches!(
            &outcome,
            NativeWindowInstallOutcome::RecoveryRequired { .. }
        ),
        "runtime recovery must fence B before its original receipt is consumed as Accepted"
    );
    assert_eq!(first_target_drops.get(), 0);
    assert_eq!(second_target_drops.get(), 0);
    assert_eq!(first_root_drops.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    assert_eq!(
        ordinary_calls.each_ref().map(|calls| calls.get()),
        before_failure
    );
    let transition = core.finish_window_install(second, outcome);
    assert_eq!(
        transition.disposition(),
        NativeEventLoopDisposition::InstallRecoveryRequired
    );
    assert!(!transition.requests_redraw());
    assert!(!transition.releases_window());
    assert_eq!(core.state(second), Some(NativeWindowEventState::Closing));

    let poll = core.poll_host_turn();
    assert!(poll.transitions().iter().all(|transition| {
        transition.disposition() != NativeEventLoopDisposition::InstallAccepted
            && !transition.releases_window()
    }));
    assert_eq!(
        ordinary_calls.each_ref().map(|calls| calls.get()),
        before_failure
    );
    assert_eq!(first_target_drops.get(), 0);
    assert_eq!(second_target_drops.get(), 0);
    assert_eq!(first_root_drops.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    assert!(matches!(
        core.application_mut()
            .publish_queued_window(second, &mut uncalled),
        Err(NativeInitialWindowFailure::LifecycleUnavailable)
    ));
    assert!(uncalled.is_some());
    assert_eq!(uncalled_calls.get(), 0);
    assert_eq!(uncalled_drops.get(), 0);
    drop(core);

    match startup
        .take()
        .expect("the initial typed result survives the runtime fault")
    {
        NativeInitialWindowStartupOutcome::Completed {
            value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
            cleanup: NativeInitialWindowCleanup::RetainedForRecovery,
        } => assert_eq!(windows, vec![first_window]),
        _ => panic!("B's failed acceptance cannot overwrite A's initial result"),
    }
    let owner = startup
        .take_owner()
        .expect("the original native owner is handed back");
    assert_eq!(owner.lifecycle().origin(), origin);
    let mut lifecycle = owner.into_lifecycle().unwrap_or_else(|_| {
        panic!("both already-published Windows remain in the same runtime lifecycle")
    });
    let expected = RuntimeRestartReason::UiWindowExecutionFailed {
        window: first_window.scope(),
        publication: first_publication,
        phase: fret_runtime::restart::UiWindowExecutionPhase::Dispatch,
        port_code: 0x13_0f,
    };
    assert_eq!(
        lifecycle.with_window_target_install(application(743), |_| ()),
        Err(LifecycleWindowTargetInstallError::RuntimeRecovery(expected)),
        "the install recovery guard must preserve A's exact primary health failure"
    );
    assert_eq!(
        ordinary_calls.each_ref().map(|calls| calls.get()),
        before_failure
    );
    drop(lifecycle);
    assert_eq!(first_target_drops.get(), 0);
    assert_eq!(second_target_drops.get(), 0);
    assert_eq!(first_root_drops.get(), 0);
    assert_eq!(second_root_drops.get(), 0);
    drop(uncalled);
    assert_eq!(
        uncalled_drops.get(),
        1,
        "only composition drops the unrelated uncalled G"
    );
    assert_eq!(uncalled_calls.get(), 0);
}
