//! The real public specification crosses the native initial-target barrier with opaque targets.
//! This CPU composition proof does not create an OS Window or submit GPU work.

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::authoring::container;
    use crate::{IntoElement, ViewCx};
    use std::cell::{Cell, RefCell};
    use std::future::{Ready, ready};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Poll;

    use fret_core::{Point, Px, Size};
    use fret_host_winit::event_loop::{WindowAttributes, WindowEvent, WindowId};
    use fret_host_winit::{
        NativeEventLoopApplication, NativeEventLoopCore, NativeEventLoopDisposition,
        NativeInitialWindowPublication, NativeInitialWindowPublicationDisposition,
        NativeInitialWindowStartupOutcome, NativeInitialWindowTarget, NativeLifecycleApplication,
        NativeLifecycleInitialWindow, NativeLifecyclePort, NativeWindowEventState,
    };
    use fret_render::{
        BackendFailure, BorrowedSurfaceTarget, NullRenderServices, RenderBackend,
        RenderBackendBootstrap, RenderCapabilities, RenderFrame, RenderServicePort, SurfaceMetrics,
        SurfaceMetricsUpdate,
    };
    use fret_runtime::lifecycle::{
        ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecycleFinalExit,
        ApplicationLifecyclePort, LifecycleFinalExitOutcome,
        LifecycleInitialWindowStaticBatchOpenOutcome, LifecycleInitialWindowStaticOpenOutcome,
    };
    use fret_runtime::resource::{ResourceId, ResourceScopes};
    use slotmap::KeyData;

    const APP_VALUE: Resource<u32> = Resource::transient(
        ResourceId::from_u128(0x15b5_0001),
        "native-spec-app",
        ResourceScopes::APP,
    );
    const WINDOW_VALUE: Resource<u32> = Resource::transient(
        ResourceId::from_u128(0x15b5_0002),
        "native-spec-window",
        ResourceScopes::WINDOW,
    );

    struct ResourceProbe {
        value: u32,
        drops: Rc<RefCell<Vec<u32>>>,
    }

    impl Drop for ResourceProbe {
        fn drop(&mut self) {
            self.drops.borrow_mut().push(self.value);
        }
    }

    const CUSTODY_VALUE: Resource<ResourceProbe> = Resource::transient(
        ResourceId::from_u128(0x15b5_0003),
        "native-spec-custody",
        ResourceScopes::APP,
    );

    struct PanicProbe(Arc<AtomicUsize>);

    impl Drop for PanicProbe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Default)]
    struct Observations {
        renders: Cell<usize>,
        presents: Cell<usize>,
        releases: Cell<usize>,
        reads: RefCell<Vec<(u32, u32)>>,
    }

    struct Backend {
        observations: Rc<Observations>,
        services: NullRenderServices,
    }

    // SAFETY: this backend never reads a target handle and retains no surface or submitted work.
    unsafe impl RenderBackend for Backend {
        type Surface = ();
        type PreparedFrame = ();
        type Error = &'static str;

        fn capabilities(&self) -> RenderCapabilities {
            RenderCapabilities::default()
        }
        fn check_health(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn services(&mut self) -> &mut dyn RenderServicePort {
            &mut self.services
        }
        fn create_surface(
            &mut self,
            _: &BorrowedSurfaceTarget<'_>,
            _: SurfaceMetrics,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn update_metrics(
            &mut self,
            _: &mut (),
            _: SurfaceMetricsUpdate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn render(&mut self, _: &mut (), _: RenderFrame<'_>) -> Result<(), Self::Error> {
            self.observations
                .renders
                .set(self.observations.renders.get() + 1);
            Ok(())
        }
        fn present(&mut self, _: &mut (), _: ()) -> Result<(), Self::Error> {
            self.observations
                .presents
                .set(self.observations.presents.get() + 1);
            Ok(())
        }
        fn discard(&mut self, _: ()) {}
        fn classify_error(&self, _: &Self::Error) -> BackendFailure {
            BackendFailure::Transient
        }
        fn begin_release(&mut self, _: &mut ()) -> Result<(), Self::Error> {
            Ok(())
        }
        fn poll_release(&mut self, _: &mut ()) -> Poll<Result<(), Self::Error>> {
            self.observations
                .releases
                .set(self.observations.releases.get() + 1);
            Poll::Ready(Ok(()))
        }
    }

    struct Bootstrap(Rc<Observations>);

    impl RenderBackendBootstrap for Bootstrap {
        type Backend = Backend;
        type Error = &'static str;
        type Future = Ready<Result<Backend, &'static str>>;

        fn begin(
            &mut self,
            _: &BorrowedSurfaceTarget<'_>,
            _: SurfaceMetrics,
        ) -> Result<Self::Future, Self::Error> {
            Ok(ready(Ok(Backend {
                observations: Rc::clone(&self.0),
                services: NullRenderServices,
            })))
        }
    }

    struct Root {
        expected: u32,
        observations: Rc<Observations>,
        drops: Rc<Cell<usize>>,
    }

    impl View for Root {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let app = cx.read_resource(APP_VALUE, |value| *value)?;
            let window = cx.read_resource(WINDOW_VALUE, |value| *value)?;
            assert_eq!(app, 17);
            assert_eq!(window, self.expected);
            self.observations.reads.borrow_mut().push((app, window));
            Ok::<_, fret_ui::AuthoringError>(container().test_id(format!("root.{window}")))
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    struct OtherRoot(Root);

    impl View for OtherRoot {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let app = cx.read_resource(APP_VALUE, |value| *value)?;
            let window = cx.read_resource(WINDOW_VALUE, |value| *value)?;
            assert_eq!(app, 17);
            assert_eq!(window, self.0.expected);
            self.0.observations.reads.borrow_mut().push((app, window));
            Ok::<_, fret_ui::AuthoringError>(container().test_id(format!("other.{window}")))
        }
    }

    fn platform(index: usize) -> AppWindowId {
        AppWindowId::from(KeyData::from_ffi((1 << 32) | (index as u64 + 1)))
    }

    fn publish<W>(
        lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<Backend>>,
        windows: W,
        targets: &[NativeInitialWindowTarget],
    ) -> NativeInitialWindowPublication<
        LifecycleInitialWindowStaticBatchOpenOutcome<W::RuntimeBatch, LifecyclePortError>,
    >
    where
        W: InitialWindows
            + InitialWindowsAdapter<Windows = W, Recovery = <W as InitialWindows>::Recovery>,
    {
        assert_eq!(targets.len(), W::LEN);
        let (requests, metadata) = windows.into_runtime_batch(&mut |index, _, _| {
            assert_eq!(targets[index].platform_window(), platform(index));
            assert_eq!(
                targets[index].bounds,
                Rect::new(
                    Point::new(Px(0.0), Px(0.0)),
                    Size::new(Px((320 + index * 100) as f32), Px(200.0))
                )
            );
            InitialWindowBinding::new(
                platform(index),
                ScopeKey::from_u128(index as u128 + 1),
                None,
                targets[index].bounds,
            )
        });
        let value =
            lifecycle.open_initial_window_static_batch::<W::RuntimeBatch, _>(requests, move |cx| {
                let roots = cx
                    .take_static_roots::<W::RuntimeBatch>()
                    .expect("the exact typed roots");
                let members = W::into_ui_batch(metadata, roots);
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one atomic family authorization");
                W::publish_ui_batch(
                    port.ui_mut(),
                    authorization,
                    members,
                    LifecyclePortError::new(0x15_b5),
                    false,
                )
                .0
            });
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

    fn finish_exit<P: ApplicationLifecyclePort>(mut exit: ApplicationLifecycleFinalExit<P>) {
        for _ in 0..32 {
            match exit.poll() {
                LifecycleFinalExitOutcome::Pending { .. } => {}
                LifecycleFinalExitOutcome::Exited => return,
                _ => panic!("native-composed final exit must be clean"),
            }
        }
        panic!("native-composed exit did not finish");
    }

    #[test]
    fn same_spec_preparation_enters_native_heterogeneous_barrier_and_explicit_exit() {
        let observations = Rc::new(Observations::default());
        let root_drops = Rc::new(Cell::new(0));
        let calls = Rc::new(Cell::new(0));
        let spec = new({
            let observations = Rc::clone(&observations);
            let drops = Rc::clone(&root_drops);
            let calls = Rc::clone(&calls);
            move |cx| {
                calls.set(calls.get() + 1);
                (
                    cx.window(
                        WindowKey::new("first"),
                        Root {
                            expected: 11,
                            observations: Rc::clone(&observations),
                            drops: Rc::clone(&drops),
                        },
                    )
                    .title("First native Spec")
                    .resource(WINDOW_VALUE, 11),
                    cx.window(
                        WindowKey::new("second"),
                        OtherRoot(Root {
                            expected: 22,
                            observations,
                            drops,
                        }),
                    )
                    .title("Second native Spec")
                    .resource(WINDOW_VALUE, 22),
                )
            }
        })
        .resource(APP_VALUE, 17);
        let startup::Prepared {
            lifecycle,
            windows,
            keys,
        } = match startup::prepare(
            spec,
            ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<Backend>::new()),
        ) {
            Ok(prepared) => prepared,
            Err(_) => panic!("public Spec must prepare against the actual native port"),
        };
        assert_eq!(calls.get(), 1);
        assert_eq!(keys, [WindowKey::new("first"), WindowKey::new("second")]);
        assert!(observations.reads.borrow().is_empty());
        let descriptions = [windows.0.title_text(), windows.1.title_text()]
            .into_iter()
            .enumerate()
            .map(|(index, title)| {
                NativeLifecycleInitialWindow::new(
                    platform(index),
                    WindowAttributes::default().with_title(title),
                )
            })
            .collect();
        let (application, startup) = NativeLifecycleApplication::new(
            lifecycle,
            descriptions,
            Bootstrap(Rc::clone(&observations)),
            move |lifecycle, targets| publish(lifecycle, windows, targets),
        )
        .unwrap_or_else(|_| panic!("valid concrete native family"));
        let mut core = NativeEventLoopCore::new(application);
        let requests = core.application_mut().take_window_open_requests();
        assert_eq!(requests.len(), 2);
        let mut bindings = Vec::new();
        for index in 0..2 {
            let binding = core
                .begin_window_install(WindowId::from_raw(index + 1), platform(index))
                .unwrap();
            // SAFETY: this fixture owns opaque CPU-only targets and never supplies real Window handles.
            let lease = unsafe { core.opaque_target_lease_unchecked(binding) }.unwrap();
            let outcome = core.application_mut().begin_opaque_window_install(
                binding,
                lease,
                (),
                SurfaceMetrics::initial(320 + index as u32 * 100, 200),
            );
            core.finish_window_install(binding, outcome);
            bindings.push(binding);
        }
        assert_eq!(core.poll_host_turn().pending_installs(), 2);
        assert_eq!(calls.get(), 1);
        assert_eq!(*observations.reads.borrow(), [(17, 11), (17, 22)]);
        assert_eq!(core.poll_host_turn().pending_installs(), 0);
        for binding in &bindings {
            assert_eq!(core.state(*binding), Some(NativeWindowEventState::Open));
            assert!(
                !core
                    .handle_captured_window_event(*binding, &WindowEvent::RedrawRequested)
                    .directive()
                    .exits()
            );
        }
        assert_eq!(observations.renders.get(), 2);
        assert_eq!(observations.presents.get(), 2);
        for binding in &bindings {
            core.handle_captured_window_event(*binding, &WindowEvent::CloseRequested);
        }
        for _ in 0..16 {
            if core.poll_host_turn().pending_closes() == 0 {
                break;
            }
        }
        for binding in bindings {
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
        assert_eq!(root_drops.get(), 2);
        assert_eq!(observations.releases.get(), 2);
        core.application_mut().event_loop_exited();
        match startup.take() {
            Some(NativeInitialWindowStartupOutcome::Completed {
                value: LifecycleInitialWindowStaticOpenOutcome::Committed { windows },
                ..
            }) => assert_eq!(windows.len(), 2),
            _ => panic!("original concrete Spec family must commit together"),
        }
        let lifecycle = core
            .into_application()
            .into_lifecycle()
            .unwrap_or_else(|_| panic!("exact native target release before final exit"));
        finish_exit(lifecycle.begin_final_exit());
        assert_eq!(calls.get(), 1);
        assert_eq!(root_drops.get(), 2);
    }

    #[test]
    fn duplicate_spec_returns_both_concrete_roots_before_any_native_target() {
        let observations = Rc::new(Observations::default());
        let drops = Rc::new(Cell::new(0));
        let spec = new({
            let observations = Rc::clone(&observations);
            let drops = Rc::clone(&drops);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("same"),
                        Root {
                            expected: 11,
                            observations: Rc::clone(&observations),
                            drops: Rc::clone(&drops),
                        },
                    ),
                    cx.window(
                        WindowKey::new("same"),
                        OtherRoot(Root {
                            expected: 22,
                            observations,
                            drops,
                        }),
                    ),
                )
            }
        });
        let failure = match startup::prepare(
            spec,
            ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<Backend>::new()),
        ) {
            Err(failure) => failure,
            Ok(_) => panic!("duplicate keys must reject before native target creation"),
        };
        match *failure {
            startup::Failure::RejectedWindows {
                windows,
                error,
                exit,
            } => {
                assert_eq!(
                    error,
                    startup::StartError::DuplicateWindowKey {
                        key: WindowKey::new("same"),
                        first_member: 0,
                        duplicate_member: 1
                    }
                );
                assert_eq!(windows.0.root.expected, 11);
                assert_eq!(windows.1.root.0.expected, 22);
                assert_eq!(drops.get(), 0);
                assert!(observations.reads.borrow().is_empty());
                finish_exit(exit);
                assert_eq!(drops.get(), 0);
                drop(windows);
            }
            _ => panic!("only exact caller-owned values may be returned"),
        }
        assert_eq!(drops.get(), 2);
    }

    #[test]
    fn native_port_resource_rejection_preserves_uncalled_spec_and_original_exit() {
        let factory_calls = Rc::new(Cell::new(0));
        let resource_drops = Rc::new(RefCell::new(Vec::new()));
        let spec = new({
            let factory_calls = Rc::clone(&factory_calls);
            move |cx| {
                factory_calls.set(factory_calls.get() + 1);
                cx.window(
                    WindowKey::new("uncreated"),
                    Root {
                        expected: 11,
                        observations: Rc::new(Observations::default()),
                        drops: Rc::new(Cell::new(0)),
                    },
                )
            }
        })
        .resource(
            CUSTODY_VALUE,
            ResourceProbe {
                value: 17,
                drops: Rc::clone(&resource_drops),
            },
        )
        .resource(
            CUSTODY_VALUE,
            ResourceProbe {
                value: 23,
                drops: Rc::clone(&resource_drops),
            },
        );
        let failure = match startup::prepare(
            spec,
            ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<Backend>::new()),
        ) {
            Err(failure) => failure,
            Ok(_) => panic!("duplicate App resources must reject before the root factory"),
        };
        match *failure {
            startup::Failure::RejectedSpec { spec, error, exit } => {
                assert_eq!(error, startup::StartError::ApplicationResourceRejected);
                assert_eq!(factory_calls.get(), 0);
                assert!(resource_drops.borrow().is_empty());
                finish_exit(exit);
                assert!(resource_drops.borrow().is_empty());
                let (resources, extensions, factory) = spec.into_parts();
                assert!(extensions.is_empty());
                drop(resources);
                let mut actual_drops = resource_drops.borrow().clone();
                actual_drops.sort_unstable();
                assert_eq!(actual_drops, [17, 23]);
                let window = factory(&mut StartupCx::new());
                assert_eq!(window.key(), WindowKey::new("uncreated"));
                assert_eq!(window.root.expected, 11);
                assert_eq!(factory_calls.get(), 1);
            }
            _ => panic!("only the exact unchanged specification may be returned"),
        }
    }

    #[test]
    fn native_port_root_factory_panic_returns_only_the_same_final_exit_owner() {
        let factory_calls = Rc::new(Cell::new(0));
        let resource_drops = Rc::new(RefCell::new(Vec::new()));
        let payload_drops = Arc::new(AtomicUsize::new(0));
        let spec = new({
            let factory_calls = Rc::clone(&factory_calls);
            let payload_drops = Arc::clone(&payload_drops);
            move |_cx| -> Window<Root> {
                factory_calls.set(factory_calls.get() + 1);
                std::panic::panic_any(PanicProbe(payload_drops));
            }
        })
        .resource(
            CUSTODY_VALUE,
            ResourceProbe {
                value: 17,
                drops: Rc::clone(&resource_drops),
            },
        );
        let failure = match startup::prepare(
            spec,
            ApplicationLifecycleBootstrap::new(NativeLifecyclePort::<Backend>::new()),
        ) {
            Err(failure) => failure,
            Ok(_) => panic!("factory panic must not fabricate a prepared family"),
        };
        match *failure {
            startup::Failure::RecoveryRequired {
                spec,
                factory,
                extensions,
                windows,
                error,
                exit,
            } => {
                assert_eq!(error, startup::StartError::RootFactoryPanicked);
                assert!(spec.is_none());
                assert!(factory.is_none());
                assert!(extensions.is_empty());
                assert!(windows.is_none());
                assert_eq!(factory_calls.get(), 1);
                assert!(resource_drops.borrow().is_empty());
                assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
                finish_exit(exit);
                assert_eq!(*resource_drops.borrow(), [17]);
                assert_eq!(payload_drops.load(Ordering::SeqCst), 0);
            }
            _ => panic!("a consumed panicking factory cannot be returned as clean rejection"),
        }
        assert_eq!(factory_calls.get(), 1);
    }
}
