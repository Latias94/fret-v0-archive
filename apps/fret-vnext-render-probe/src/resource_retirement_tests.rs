//! Actual renderer reference balancing, without an OS surface or presentation claim.

use fret_core::{AppWindowId, FrameId, Point, Px, Rect, Scene, SceneOp, Size, TextWrap};
use fret_render_wgpu::{Renderer, WgpuContext};
use fret_runtime::resource::ScopeKey;
use fret_ui::authoring::ElementNode;
use fret_ui::element::{ElementKind, StackProps, TextProps};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{IntoElement, ParentElement, View, ViewCx};

struct ResourceTextView(u32);

impl View for ResourceTextView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let label = |value: String| {
            let mut props = TextProps::new(value);
            props.wrap = TextWrap::None;
            props
        };
        ElementNode::new(ElementKind::Stack(StackProps::default())).children((
            label("shared renderer key".into()),
            label("shared renderer key".into()),
            label(format!("distinct revision {}", self.0)),
        ))
    }
}

#[test]
#[ignore = "manual required-adapter renderer reference retirement; no surface or timing"]
fn actual_renderer_balances_duplicate_and_distinct_text_owners_through_replacement_and_close() {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let context =
        pollster::block_on(WgpuContext::new()).expect("this owner test requires a real adapter");
    let adapter = context.adapter.get_info();
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    let _fonts =
        crate::font_environment::configure(&mut renderer).expect("fixed bundled font environment");
    let mut app = fret_runtime::Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x27_5700_0005),
            "actual renderer retirement",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    // SAFETY: this owner test controls the complete single-Window lifecycle and passes the same
    // live renderer namespace to every publication, phase and close; it owns no OS target.
    let mut windows = unsafe { WindowUiRuntime::attach_unchecked(&mut app) }.unwrap();
    let root = app.new_entity(ResourceTextView(0)).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    for revision in 0..4 {
        root.update(&mut app, |view, _| view.0 = revision).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut renderer,
                window,
                bounds,
                "renderer-retirement",
                root.clone(),
            )
            .unwrap();
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(FrameId(revision as u64))
                .blobs_live,
            0,
            "the old product's references balance before the new product executes"
        );
        windows
            .layout_window(&mut app, window, &mut renderer, bounds, 1.0)
            .unwrap();
        let mut scene = Scene::default();
        windows
            .paint_window(&mut app, window, &mut renderer, bounds, &mut scene, 1.0)
            .unwrap();
        let blobs = scene
            .ops()
            .iter()
            .filter_map(|op| match op {
                SceneOp::Text { text, .. } => Some(*text),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(blobs.len(), 3);
        assert_eq!(
            blobs[0], blobs[1],
            "two owner slots acquire the same real renderer blob"
        );
        assert_ne!(blobs[1], blobs[2]);
        assert_eq!(
            renderer
                .text_diagnostics_snapshot(FrameId(revision as u64))
                .blobs_live,
            2
        );
    }
    let status = windows
        .close_window(&mut app, &mut renderer, window)
        .unwrap();
    assert!(!status.recovery_required());
    assert_eq!(
        renderer.text_diagnostics_snapshot(FrameId(5)).blobs_live,
        0,
        "explicit close balances every acquisition before renderer destruction"
    );
    assert_eq!(app.restart_reason(), None);
    println!(
        "renderer retirement: adapter={:?}, backend={:?}, duplicate owners=2, distinct revisions=4, final blobs=0; no GPU submission or presentation",
        adapter.name, adapter.backend
    );
}

mod native_lifecycle_resources {
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::convert::Infallible;
    use std::rc::Rc;
    use std::task::Poll;

    use fret_core::{
        AppWindowId, Event, FrameId, MouseButton, Point, PointerEvent, PointerId, PointerType, Px,
        Rect, SceneOp, Size,
    };
    use fret_host_winit::{NativeLifecycleFrameDriver, NativeLifecyclePort};
    use fret_render::{
        BackendFailure, BorrowedSurfaceTarget, RenderBackend, RenderCapabilities, RenderFrame,
        RenderFrameSource, RenderServicePort, SurfaceMetrics, SurfaceMetricsUpdate,
    };
    use fret_render_wgpu::{WgpuBackend, WgpuContext};
    use fret_runtime::lifecycle::{
        ApplicationLifecycleBootstrap, LifecycleFinalExitOutcome,
        LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest, LifecyclePortError,
        LifecycleWindowCloseOutcome, LifecycleWindowRequest,
    };
    use fret_runtime::resource::ScopeKey;
    use fret_ui::publication::InitialWindowUiBatchMember;

    use crate::workload::{Workbench, WorkloadSignals};

    const FRAME_COUNT: usize = 5;

    #[derive(Debug, Default)]
    struct ResourceObservations {
        surface_hooks: usize,
        present_hooks: usize,
        begin_release_calls: usize,
        poll_release_calls: usize,
        services_after_release_start: usize,
        // Each tuple is (scene Text ops, distinct scene TextBlobIds, renderer live blobs).
        frames: Vec<(usize, usize, u64)>,
        blobs_at_release_start: Option<u64>,
        blobs_before_release_ack: Option<u64>,
        observed_zero_before_release_ack: bool,
    }

    struct NativeResourceBackend {
        inner: WgpuBackend,
        observations: Rc<RefCell<ResourceObservations>>,
    }

    // SAFETY: this wrapper never reads or retains raw target handles. Its unit surface and
    // prepared frame own no external target use. Release acknowledgement ends all such use;
    // the real renderer's services remain available throughout UI product retirement.
    unsafe impl RenderBackend for NativeResourceBackend {
        type Surface = ();
        type PreparedFrame = ();
        type Error = Infallible;

        fn check_health(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }

        fn capabilities(&self) -> RenderCapabilities {
            RenderCapabilities::default()
        }

        fn services(&mut self) -> &mut dyn RenderServicePort {
            {
                let mut observed = self.observations.borrow_mut();
                if observed.begin_release_calls != 0 {
                    observed.services_after_release_start += 1;
                }
            }
            // Do not substitute NullRenderServices or create a second resource namespace.
            &mut self.inner
        }

        fn create_surface(
            &mut self,
            _target: &BorrowedSurfaceTarget<'_>,
            _metrics: SurfaceMetrics,
        ) -> Result<Self::Surface, Self::Error> {
            self.observations.borrow_mut().surface_hooks += 1;
            // Never delegate surface creation to the inner WgpuBackend.
            Ok(())
        }

        fn update_metrics(
            &mut self,
            _surface: &mut Self::Surface,
            _update: SurfaceMetricsUpdate,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn render(
            &mut self,
            _surface: &mut Self::Surface,
            frame: RenderFrame<'_>,
        ) -> Result<Self::PreparedFrame, Self::Error> {
            let RenderFrameSource::ChunkManifest {
                manifest,
                debug_scene,
            } = frame.source()
            else {
                panic!("this bounded native workload must supply the complete UI manifest");
            };
            assert!(debug_scene.is_none());
            let mut text_ops = 0;
            let mut distinct = HashSet::new();
            for op in manifest
                .entries()
                .iter()
                .flat_map(|entry| entry.chunk().ops())
            {
                if let SceneOp::Text { text, .. } = op {
                    text_ops += 1;
                    distinct.insert(*text);
                }
            }
            let live = self
                .inner
                .renderer()
                .text_diagnostics_snapshot(FrameId(frame.frame_id().get()))
                .blobs_live;
            let mut observed = self.observations.borrow_mut();
            assert!(
                observed.frames.len() < FRAME_COUNT,
                "unexpected extra render hook"
            );
            let expected_ops = if observed.frames.is_empty() { 7 } else { 8 };
            assert_eq!(text_ops, expected_ops, "all three rows must remain visible");
            assert!((1..=expected_ops).contains(&distinct.len()));
            assert!(
                live > 0,
                "native layout/paint must warm the actual inner renderer"
            );
            // There is no hidden Text or interactive resize in this fixed-size workload, so
            // every retained blob must belong to a visible Text, including shared blob IDs.
            // Disabled released-blob caching leaves positive-refcount orphans from distinct
            // earlier revisions in this live count. Close also checks for leaked shared refs.
            assert_eq!(
                live,
                distinct.len() as u64,
                "native republication must release old dirty owners in the same namespace"
            );
            observed.frames.push((text_ops, distinct.len(), live));
            // No inner render call, command encoder, queue submission, or prepared GPU frame.
            Ok(())
        }

        fn present(
            &mut self,
            _surface: &mut Self::Surface,
            _prepared: Self::PreparedFrame,
        ) -> Result<(), Self::Error> {
            self.observations.borrow_mut().present_hooks += 1;
            // This records a contract hook only, never an actual GPU presentation.
            Ok(())
        }

        fn discard(&mut self, _prepared: Self::PreparedFrame) {}

        fn classify_error(&self, error: &Self::Error) -> BackendFailure {
            match *error {}
        }

        fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
            let live = self
                .inner
                .renderer()
                .text_diagnostics_snapshot(FrameId(0))
                .blobs_live;
            let mut observed = self.observations.borrow_mut();
            observed.begin_release_calls += 1;
            assert_eq!(observed.begin_release_calls, 1);
            assert!(
                live > 0,
                "close begins while the current UI still owns warm text"
            );
            observed.blobs_at_release_start = Some(live);
            Ok(())
        }

        fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
            let live = self
                .inner
                .renderer()
                .text_diagnostics_snapshot(FrameId(0))
                .blobs_live;
            let mut observed = self.observations.borrow_mut();
            observed.poll_release_calls += 1;
            assert_eq!(observed.begin_release_calls, 1);
            assert!(
                observed.services_after_release_start > 0,
                "native UI retirement must borrow the releasing target's real services"
            );
            // This fixture has no async UI retirement work. NativeLifecyclePort polls its UI
            // owner before this hook. Observe zero while inner is alive, before any backend Drop.
            assert_eq!(
                live, 0,
                "UI products must be disposed before the release acknowledgement"
            );
            observed.blobs_before_release_ack = Some(live);
            observed.observed_zero_before_release_ack = true;
            Poll::Ready(Ok(()))
        }
    }

    #[test]
    #[ignore = "manual required-adapter native services wiring; no OS surface or GPU submission"]
    fn native_lifecycle_republication_and_close_balance_actual_renderer_text_owners() {
        assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
        assert_eq!(
            std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
            Ok("0")
        );
        let context = pollster::block_on(WgpuContext::new())
            .expect("this native services test requires a real adapter");
        let adapter = context.adapter.get_info();
        let mut inner = WgpuBackend::from_context(context);
        let _fonts = crate::font_environment::configure(inner.renderer_mut())
            .expect("fixed bundled font environment");
        assert_eq!(
            inner
                .renderer()
                .text_diagnostics_snapshot(FrameId(0))
                .blobs_live,
            0
        );
        let observations = Rc::new(RefCell::new(ResourceObservations::default()));
        let backend = NativeResourceBackend {
            inner,
            observations: Rc::clone(&observations),
        };
        let signals = Rc::new(WorkloadSignals::default());
        let platform_window = AppWindowId::default();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(640.0), Px(480.0)),
        );
        let mut port = NativeLifecyclePort::new();
        port.register_opaque(
            platform_window,
            (),
            SurfaceMetrics::initial(640, 480),
            backend,
        )
        .unwrap_or_else(|_| panic!("register the opaque native target"));
        port.bind_registered_target(platform_window)
            .unwrap_or_else(|_| panic!("bind the observation-only surface"));
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("attach the native lifecycle UI authority"));
        let request = LifecycleWindowRequest::new(
            platform_window,
            ScopeKey::from_u128(0x27_5700_0041),
            "native renderer resource retirement",
            None,
        );
        let opened = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(
                request,
                Workbench {
                    rows: 3,
                    signals: Rc::clone(&signals),
                    panel: None,
                    overlay_panel: None,
                    global_panel: None,
                    virtual_panel: None,
                    scene_revision: 0,
                    draft: String::new(),
                },
            )],
            |cx| {
                let window = cx.window(0).expect("staged Window");
                let root = cx.take_root(0).expect("staged Workbench");
                let members = vec![InitialWindowUiBatchMember::new(
                    window.platform_window(),
                    bounds,
                    "native-resource-retirement",
                    root,
                )];
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one exact UI authorization");
                port.ui_mut()
                    .publish_initial_window_batch(authorization, members)
                    .into_lifecycle_outcome(|_| LifecyclePortError::new(0x2757_0041))
            },
        );
        let window = match opened {
            LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
                assert_eq!(windows.len(), 1);
                windows[0]
            }
            LifecycleInitialWindowBatchOpenOutcome::Rejected { error, .. } => {
                panic!("initial native publication rejected: {:?}", error.cause());
            }
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => {
                panic!(
                    "initial native publication needs recovery: {:?}",
                    error.cause()
                );
            }
        };
        let mut frames = NativeLifecycleFrameDriver::default();
        frames.set_frame_timings_enabled(true);
        let startup = frames
            .drive_window(&mut lifecycle, window)
            .expect("startup must warm the real renderer through native layout and paint");
        assert!(startup.report().render_progress());
        assert!(
            startup.report().present_progress(),
            "recorded present hook only"
        );

        // Use the existing CPU workload's coordinates after each prior frame has published,
        // laid out and painted. Each action crosses the real native dispatch/publication seam.
        for (y, action, expected_updates, expected_scene) in [
            (20.0, "create-panel", 0, 0),
            (60.0, "local-update", 1, 0),
            (20.0, "all-dirty", 1, 1),
            (20.0, "all-dirty-again", 1, 2),
        ] {
            let authored_before = (signals.root_renders.get(), signals.local_renders.get());
            let position = Point::new(Px(20.0), Px(y));
            for event in [
                PointerEvent::Down {
                    pointer_id: PointerId(1),
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    click_count: 1,
                    pointer_type: PointerType::Mouse,
                },
                PointerEvent::Up {
                    pointer_id: PointerId(1),
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    is_click: true,
                    click_count: 1,
                    pointer_type: PointerType::Mouse,
                },
            ] {
                frames.enqueue_window_event(window, Event::Pointer(event));
            }
            let frame = frames
                .drive_window(&mut lifecycle, window)
                .unwrap_or_else(|error| {
                    panic!("{action} must complete its native frame: {error:?}")
                });
            assert!(frame.report().input_progress(), "{action}");
            assert!(frame.report().publication_progress(), "{action}");
            assert!(frame.report().render_progress(), "{action}");
            assert!(
                frame.report().present_progress(),
                "{action}: recorded hook only"
            );
            assert_eq!(frames.pending_input_count(window), 0, "{action}");
            assert!(signals.panel_created.get(), "{action}");
            assert_eq!(signals.local_updates.get(), expected_updates, "{action}");
            assert_eq!(signals.scene_updates.get(), expected_scene, "{action}");
            let costs = frames
                .last_ui_frame_costs()
                .expect("actual native UI frame costs");
            assert_eq!(costs.publication.calls, 1, "{action}");
            assert_eq!(costs.layout.calls, 1, "{action}");
            assert_eq!(costs.paint.calls, 1, "{action}");
            if action == "local-update" {
                assert_eq!(costs.construction.node_constructions, 3);
                assert_eq!(costs.construction.pending_kernel_constructions, 0);
                assert_eq!(costs.construction.physical_owner_handoffs, 1);
                assert_eq!(
                    costs.construction.physical_reused_nodes,
                    costs.mounted_frame_elements
                );
                assert_eq!(costs.construction.physical_dirty_kernel_replacements, 2);
                assert_eq!(signals.root_renders.get(), authored_before.0);
                assert_eq!(signals.local_renders.get(), authored_before.1 + 1);
                assert_eq!(costs.full_rebuild_lower_mount.calls, 0);
                assert_eq!(costs.full_rebuild_retirement.calls, 0);
            }
        }
        {
            let observed = observations.borrow();
            assert_eq!(observed.frames.len(), FRAME_COUNT);
            assert_eq!(observed.surface_hooks, 1);
            assert_eq!(observed.present_hooks, FRAME_COUNT);
            assert_eq!(observed.begin_release_calls, 0);
        }
        assert!(
            matches!(
                lifecycle.close_window(window),
                LifecycleWindowCloseOutcome::Closed { window: closed } if closed == window
            ),
            "native close must complete without swallowing a backend assertion or entering recovery"
        );
        assert!(!lifecycle.recovery_requested());
        assert!(lifecycle.window_for_platform(platform_window).is_none());
        {
            let observed = observations.borrow();
            assert_eq!(observed.begin_release_calls, 1);
            assert_eq!(observed.poll_release_calls, 1);
            assert!(observed.services_after_release_start > 0);
            assert!(observed.blobs_at_release_start.is_some_and(|live| live > 0));
            assert_eq!(observed.blobs_before_release_ack, Some(0));
            assert!(observed.observed_zero_before_release_ack);
        }
        let mut exit = lifecycle.begin_final_exit();
        let mut exited = false;
        for _ in 0..32 {
            match exit.poll() {
                LifecycleFinalExitOutcome::Pending { .. } => {}
                LifecycleFinalExitOutcome::Exited => {
                    exited = true;
                    break;
                }
                LifecycleFinalExitOutcome::ExitedWithFailure { .. }
                | LifecycleFinalExitOutcome::RetainedAtProcessBoundary { .. } => {
                    panic!("native resource retirement must finish without retention or failure");
                }
            }
        }
        assert!(exited, "final exit must settle within 32 polls");
        drop(exit);
        let observed = observations.borrow();
        assert_eq!(
            observed.poll_release_calls, 1,
            "final exit must not retry a completed release"
        );
        println!(
            "native renderer retirement wiring: adapter={:?}, backend={:?}, rows=3, samples (text ops, distinct IDs, live blobs)={:?}, services during release={}, blobs before release ack={:?}; present hooks only; no OS surface, no GPU submission, no GPU presentation; no U26 GPU gate claim",
            adapter.name,
            adapter.backend,
            observed.frames,
            observed.services_after_release_start,
            observed.blobs_before_release_ack,
        );
    }
}
