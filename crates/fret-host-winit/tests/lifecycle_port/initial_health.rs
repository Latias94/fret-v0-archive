//! Initial-publication admission over real native owners and mock backend health observations.
//! These tests exercise opaque targets, not a real Device or native OS surface.

use super::*;

use std::cell::Cell;
use std::rc::Rc;

use fret_core::{Point, Px, Rect, Size};
use fret_runtime::RuntimeRestartReason;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, LifecycleFinalExitOutcome, LifecycleInitialWindowBatchPublishCx,
    LifecycleInitialWindowBatchPublishOutcome, LifecycleInitialWindowStaticOpenOutcome,
    LifecycleTargetReleaseOutcome, LifecycleWindowCloseOutcome, LifecycleWindowOpenError,
    LifecycleWindowTargetInstallError,
};
use slotmap::KeyData;

use support::{DropProbe, FrameMode};

struct InitialRoot<const KIND: u8> {
    renders: Rc<Cell<usize>>,
    drops: Rc<Cell<usize>>,
}

impl<const KIND: u8> View for InitialRoot<KIND> {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<KIND> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(format!("initial health root {KIND}"))
    }
}

impl<const KIND: u8> Drop for InitialRoot<KIND> {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

fn platform_window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn request(raw: u64) -> LifecycleWindowRequest {
    LifecycleWindowRequest::new(
        platform_window(raw),
        ScopeKey::from_u128(0x13_4000 + u128::from(raw)),
        "native initial health",
        None,
    )
}

fn bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(200.0)),
    )
}

fn register_bound_target(
    port: &mut NativeLifecyclePort<MockBackend>,
    platform_window: AppWindowId,
    backend: MockBackend,
    drops: Rc<Cell<usize>>,
) {
    port.register_opaque(
        platform_window,
        DropProbe(drops),
        SurfaceMetrics::initial(320, 200),
        backend,
    )
    .expect("mock target registration");
    port.bind_registered_target(platform_window)
        .expect("healthy target binds before its initial Window is requested");
}

fn publish_single<const KIND: u8>(
    cx: &mut LifecycleInitialWindowBatchPublishCx<
        '_,
        NativeLifecyclePort<MockBackend>,
        InitialRoot<KIND>,
    >,
) -> LifecycleInitialWindowBatchPublishOutcome<InitialRoot<KIND>> {
    let window = cx.window(0).expect("one staged Window");
    let root = cx.take_root(0).expect("one exact root");
    let members = vec![InitialWindowUiBatchMember::new(
        window.platform_window(),
        bounds(),
        "initial-health-root",
        root,
    )];
    let (port, authorization) = cx
        .take_port_and_ui_authorization()
        .expect("one exact initial UI authorization");
    port.ui_mut()
        .publish_initial_window_batch(authorization, members)
        .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_76))
}

fn assert_sticky_initial_recovery(
    lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<MockBackend>>,
    platform_window: AppWindowId,
) {
    assert!(lifecycle.recovery_requested());
    assert_eq!(
        lifecycle.with_window_target_install(platform_window, |_| ()),
        Err(LifecycleWindowTargetInstallError::RuntimeRecovery(
            RuntimeRestartReason::UiPlacementWorkFailed
        ))
    );
    assert_eq!(lifecycle.window_for_platform(platform_window), None);
}

#[test]
fn fatal_initial_health_returns_the_unallocated_root_and_retains_the_exact_target() {
    let id = platform_window(1);
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let health_calls = Rc::clone(&backend.health_calls);
    let work_calls = [
        Rc::clone(&backend.services_calls),
        Rc::clone(&backend.metrics_calls),
        Rc::clone(&backend.render_calls),
        Rc::clone(&backend.present_calls),
        Rc::clone(&backend.discard_calls),
        Rc::clone(&backend.begin_release_calls),
        Rc::clone(&backend.poll_release_calls),
    ];
    let target_drops = Rc::new(Cell::new(0));
    let root_drops = Rc::new(Cell::new(0));
    let renders = Rc::new(Cell::new(0));
    let publications = Cell::new(0);
    let mut port = NativeLifecyclePort::new();
    register_bound_target(&mut port, id, backend, Rc::clone(&target_drops));
    let initial_health_calls = health_calls.get();
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("UI authority attaches once"));
    health.set(FrameMode::Fatal);

    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            request(1),
            InitialRoot::<1> {
                renders: Rc::clone(&renders),
                drops: Rc::clone(&root_drops),
            },
        )],
        |cx| {
            publications.set(publications.get() + 1);
            publish_single(cx)
        },
    );
    let values = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => {
            assert!(
                windows.is_empty(),
                "health is checked before allocating a logical Window"
            );
            assert_eq!(error.member(), Some(0));
            assert!(matches!(
                error.cause(),
                LifecycleWindowOpenError::TargetPreparation(port)
                    if *port == LifecyclePortError::fatal(0x13_0f)
            ));
            values
        }
        _ => panic!("reported Fatal before first authoring requires typed startup recovery"),
    };
    assert_eq!(values.len(), 1);
    let root = values[0]
        .as_ref()
        .expect("the unallocated author value is returned");
    assert!(Rc::ptr_eq(&root.renders, &renders));
    assert!(Rc::ptr_eq(&root.drops, &root_drops));
    assert_eq!(health_calls.get(), initial_health_calls + 1);
    assert_eq!(publications.get(), 0);
    assert_eq!(renders.get(), 0);
    assert_eq!(root_drops.get(), 0);
    assert_eq!(target_drops.get(), 0);
    assert_eq!(work_calls.each_ref().map(|calls| calls.get()), [0; 7]);
    assert_sticky_initial_recovery(&mut lifecycle, id);

    health.set(FrameMode::Accept);
    for _ in 0..2 {
        assert!(matches!(
            lifecycle.retry_quarantined_target_release(id),
            LifecycleTargetReleaseOutcome::RecoveryRequired { platform_window, .. }
                if platform_window == id
        ));
    }
    assert_sticky_initial_recovery(&mut lifecycle, id);
    assert_eq!(work_calls.each_ref().map(|calls| calls.get()), [0; 7]);
    drop(lifecycle);
    assert_eq!(
        target_drops.get(),
        0,
        "the actual target remains retained without acknowledgement"
    );
    assert_eq!(root_drops.get(), 0);
    drop(values);
    assert_eq!(
        root_drops.get(),
        1,
        "only the caller drops the returned root value"
    );
}

#[test]
fn heterogeneous_static_health_checks_block_the_whole_batch_before_publication() {
    type Pair = (
        LifecycleInitialWindowRequest<InitialRoot<1>>,
        LifecycleInitialWindowRequest<InitialRoot<2>>,
    );

    for fail_after_staging in [false, true] {
        let first = MockBackend::new(0);
        let second = MockBackend::new(0);
        let first_health_calls = Rc::clone(&first.health_calls);
        let second_health_calls = Rc::clone(&second.health_calls);
        let health_change = Rc::clone(&second.health_change_at);
        let failed_target_calls = [
            Rc::clone(&second.services_calls),
            Rc::clone(&second.metrics_calls),
            Rc::clone(&second.render_calls),
            Rc::clone(&second.present_calls),
            Rc::clone(&second.discard_calls),
            Rc::clone(&second.begin_release_calls),
            Rc::clone(&second.poll_release_calls),
        ];
        let first_renders = Rc::new(Cell::new(0));
        let second_renders = Rc::new(Cell::new(0));
        let first_root_drops = Rc::new(Cell::new(0));
        let second_root_drops = Rc::new(Cell::new(0));
        let first_target_drops = Rc::new(Cell::new(0));
        let second_target_drops = Rc::new(Cell::new(0));
        let publications = Cell::new(0);
        let mut port = NativeLifecyclePort::new();
        register_bound_target(
            &mut port,
            platform_window(2),
            first,
            Rc::clone(&first_target_drops),
        );
        register_bound_target(
            &mut port,
            platform_window(3),
            second,
            Rc::clone(&second_target_drops),
        );
        let first_baseline = first_health_calls.get();
        let second_baseline = second_health_calls.get();
        let checks_to_failure = if fail_after_staging { 2 } else { 1 };
        health_change.set(Some((
            second_baseline + checks_to_failure,
            FrameMode::Fatal,
        )));
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("one static-batch UI authority"));

        let outcome = lifecycle.open_initial_window_static_batch(
            (
                LifecycleInitialWindowRequest::new(
                    request(2),
                    InitialRoot::<1> {
                        renders: Rc::clone(&first_renders),
                        drops: Rc::clone(&first_root_drops),
                    },
                ),
                LifecycleInitialWindowRequest::new(
                    request(3),
                    InitialRoot::<2> {
                        renders: Rc::clone(&second_renders),
                        drops: Rc::clone(&second_root_drops),
                    },
                ),
            ),
            |cx| {
                publications.set(publications.get() + 1);
                let first = cx.window(0).expect("first staged Window");
                let second = cx.window(1).expect("second staged Window");
                let roots = cx
                    .take_static_roots::<Pair>()
                    .expect("the two concrete root types");
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one atomic pair authorization");
                port.ui_mut()
                    .publish_initial_window_static_batch(
                        authorization,
                        (
                            InitialWindowUiBatchMember::new(
                                first.platform_window(),
                                bounds(),
                                "first-health",
                                roots.0,
                            ),
                            InitialWindowUiBatchMember::new(
                                second.platform_window(),
                                bounds(),
                                "second-health",
                                roots.1,
                            ),
                        ),
                        false,
                    )
                    .into_lifecycle_outcome(|_| LifecyclePortError::new(0x13_77))
            },
        );
        let (windows, values) = match outcome {
            LifecycleInitialWindowStaticOpenOutcome::RecoveryRequired {
                windows,
                values,
                error,
            } => {
                assert_eq!(error.member(), Some(1));
                if fail_after_staging {
                    assert!(
                        matches!(
                            error.cause(),
                            LifecycleWindowOpenError::Publication(port)
                                if *port == LifecyclePortError::fatal(0x13_0f)
                        ),
                        "cleanup errors must not replace the primary pre-publication Fatal"
                    );
                } else {
                    assert!(matches!(
                        error.cause(),
                        LifecycleWindowOpenError::TargetPreparation(port)
                            if *port == LifecyclePortError::fatal(0x13_0f)
                    ));
                }
                (windows, values)
            }
            _ => panic!("one member's Fatal health blocks the entire heterogeneous batch"),
        };
        assert_eq!(first_health_calls.get(), first_baseline + checks_to_failure);
        assert_eq!(
            second_health_calls.get(),
            second_baseline + checks_to_failure
        );
        assert_eq!(
            health_change.get(),
            None,
            "the scheduled boundary observation was reached"
        );
        assert_eq!(publications.get(), 0);
        assert_eq!(first_renders.get(), 0);
        assert_eq!(second_renders.get(), 0);
        assert_eq!(first_root_drops.get(), 0);
        assert_eq!(second_root_drops.get(), 0);
        assert_eq!(second_target_drops.get(), 0);
        assert_eq!(
            failed_target_calls.each_ref().map(|calls| calls.get()),
            [0; 7]
        );
        if let Some(root) = &values.0 {
            assert!(Rc::ptr_eq(&root.renders, &first_renders));
        } else {
            assert!(
                windows
                    .iter()
                    .any(|window| window.platform_window() == platform_window(2)),
                "an unreclaimed first root remains owned by its exact recovery Window"
            );
        }
        if let Some(root) = &values.1 {
            assert!(Rc::ptr_eq(&root.renders, &second_renders));
        } else {
            assert!(
                fail_after_staging,
                "early rejection returns the second unallocated value"
            );
            assert!(
                windows
                    .iter()
                    .any(|window| window.platform_window() == platform_window(3)),
                "an unreclaimed second root remains owned by its exact recovery Window"
            );
        }
        assert_sticky_initial_recovery(&mut lifecycle, platform_window(3));
        drop(lifecycle);
        assert_eq!(first_root_drops.get(), 0);
        assert_eq!(second_root_drops.get(), 0);
        assert_eq!(
            second_target_drops.get(),
            0,
            "Fatal target custody survives rollback and owner Drop"
        );
    }
}

#[test]
fn transient_initial_health_releases_the_target_and_retries_the_same_window_identity() {
    let id = platform_window(4);
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let health_calls = Rc::clone(&backend.health_calls);
    let release_calls = Rc::clone(&backend.begin_release_calls);
    let release_polls = Rc::clone(&backend.poll_release_calls);
    let services_calls = Rc::clone(&backend.services_calls);
    let target_drops = Rc::new(Cell::new(0));
    let root_drops = Rc::new(Cell::new(0));
    let renders = Rc::new(Cell::new(0));
    let publications = Cell::new(0);
    let mut port = NativeLifecyclePort::new();
    register_bound_target(&mut port, id, backend, Rc::clone(&target_drops));
    let health_baseline = health_calls.get();
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("one retryable UI authority"));
    health.set(FrameMode::Reject);

    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            request(4),
            InitialRoot::<1> {
                renders: Rc::clone(&renders),
                drops: Rc::clone(&root_drops),
            },
        )],
        |cx| {
            publications.set(publications.get() + 1);
            publish_single(cx)
        },
    );
    let mut values = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::Rejected { values, error } => {
            assert_eq!(error.member(), Some(0));
            assert!(matches!(
                error.cause(),
                LifecycleWindowOpenError::TargetPreparation(port)
                    if *port == LifecyclePortError::new(0x13_0f)
            ));
            values
        }
        _ => panic!("a clean Transient health rejection remains reversible"),
    };
    assert_eq!(health_calls.get(), health_baseline + 1);
    assert_eq!(publications.get(), 0);
    assert_eq!(renders.get(), 0);
    assert_eq!(root_drops.get(), 0);
    assert_eq!(services_calls.get(), 0);
    assert_eq!(
        release_calls.get(),
        1,
        "rollback really starts backend release"
    );
    assert_eq!(
        release_polls.get(),
        1,
        "rollback really obtains its exact release acknowledgement"
    );
    assert_eq!(target_drops.get(), 1);
    assert!(!lifecycle.recovery_requested());
    assert!(matches!(lifecycle.retry_quarantined_target_release(id),
        LifecycleTargetReleaseOutcome::NotQuarantined { platform_window } if platform_window == id));
    assert_eq!(values.len(), 1);
    let root = values.pop().unwrap();
    assert!(Rc::ptr_eq(&root.renders, &renders));
    assert!(Rc::ptr_eq(&root.drops, &root_drops));
    lifecycle
        .with_window_target_install(id, |port| {
            register_bound_target(port, id, MockBackend::new(0), Rc::clone(&target_drops));
        })
        .expect("clean rollback permits registering the same platform identity again");

    let retried = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(request(4), root)],
        |cx| {
            publications.set(publications.get() + 1);
            publish_single(cx)
        },
    );
    let window = match retried {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("the original root and Window identity can commit after re-registration"),
    };
    assert_eq!(window.platform_window(), id);
    assert_eq!(publications.get(), 1);
    assert_eq!(renders.get(), 1);
    assert!(!lifecycle.recovery_requested());
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert_eq!(target_drops.get(), 2);
    assert_eq!(root_drops.get(), 1);
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}

#[test]
fn initial_backend_health_panic_is_contained_before_first_publication() {
    let id = platform_window(5);
    let backend = MockBackend::new(0);
    let health = Rc::clone(&backend.health_mode);
    let health_calls = Rc::clone(&backend.health_calls);
    let work_calls = [
        Rc::clone(&backend.services_calls),
        Rc::clone(&backend.metrics_calls),
        Rc::clone(&backend.render_calls),
        Rc::clone(&backend.present_calls),
        Rc::clone(&backend.discard_calls),
        Rc::clone(&backend.begin_release_calls),
        Rc::clone(&backend.poll_release_calls),
    ];
    let target_drops = Rc::new(Cell::new(0));
    let root_drops = Rc::new(Cell::new(0));
    let renders = Rc::new(Cell::new(0));
    let publications = Cell::new(0);
    let mut port = NativeLifecyclePort::new();
    register_bound_target(&mut port, id, backend, Rc::clone(&target_drops));
    let health_baseline = health_calls.get();
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("one panic-containment UI authority"));
    health.set(FrameMode::Panic);

    let outcome = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            request(5),
            InitialRoot::<1> {
                renders: Rc::clone(&renders),
                drops: Rc::clone(&root_drops),
            },
        )],
        |cx| {
            publications.set(publications.get() + 1);
            publish_single(cx)
        },
    );
    let values = match outcome {
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired {
            windows,
            values,
            error,
        } => {
            assert!(windows.is_empty());
            assert_eq!(error.member(), Some(0));
            // The coordinator contains the backend panic; the native hook returns typed Fatal.
            assert!(matches!(
                error.cause(),
                LifecycleWindowOpenError::TargetPreparation(port)
                    if *port == LifecyclePortError::fatal(0x13_0f)
            ));
            values
        }
        _ => panic!("a backend health panic cannot escape or become reversible startup rejection"),
    };
    assert_eq!(health_calls.get(), health_baseline + 1);
    assert_eq!(values.len(), 1);
    let root = values[0]
        .as_ref()
        .expect("health panic precedes root allocation");
    assert!(Rc::ptr_eq(&root.renders, &renders));
    assert_eq!(publications.get(), 0);
    assert_eq!(renders.get(), 0);
    assert_eq!(root_drops.get(), 0);
    assert_eq!(work_calls.each_ref().map(|calls| calls.get()), [0; 7]);
    assert_sticky_initial_recovery(&mut lifecycle, id);
    assert!(matches!(lifecycle.retry_quarantined_target_release(id),
        LifecycleTargetReleaseOutcome::RecoveryRequired { platform_window, .. } if platform_window == id));
    assert_eq!(work_calls.each_ref().map(|calls| calls.get()), [0; 7]);
    drop(lifecycle);
    assert_eq!(target_drops.get(), 0);
    drop(values);
    assert_eq!(root_drops.get(), 1);
}
