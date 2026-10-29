use std::cell::Cell;
use std::rc::Rc;

use fret_core::{Color, Px};
use fret_runtime::Entity;
use fret_ui::element::{FlexItemStyle, LayoutStyle, Length, SizeStyle};
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, View, ViewCx};
use fret_ui_primitives::{column, container, pressable, row, text};

pub(crate) fn fixed_height(height: f32) -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Fraction(1.0),
            height: Length::Px(Px(height)),
            ..Default::default()
        },
        flex: FlexItemStyle {
            shrink: 0.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) struct Workbench {
    pub rows: usize,
    pub signals: Rc<WorkloadSignals>,
    pub panel: Option<Entity<LocalPanel>>,
}

pub(crate) struct LocalPanel {
    updates: u64,
    observed: Rc<Cell<u64>>,
    renders: Rc<Cell<u64>>,
}

#[derive(Default)]
pub(crate) struct WorkloadSignals {
    pub panel_created: Cell<bool>,
    pub local_updates: Rc<Cell<u64>>,
    pub root_renders: Cell<u64>,
    pub local_renders: Rc<Cell<u64>>,
}

impl View for LocalPanel {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        pressable()
            .layout(fixed_height(40.0))
            .test_id("probe.local-update")
            .on_activate(cx.listener(|view, _, _cx| {
                view.updates += 1;
                view.observed.set(view.updates);
                Ok(ActivateOutcome::none())
            }))
            .child(text(format!("Local panel revision {}", self.updates)))
    }
}

impl View for Workbench {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.signals
            .root_renders
            .set(self.signals.root_renders.get() + 1);
        let setup = pressable()
            .layout(fixed_height(40.0))
            .test_id("probe.create-panel")
            .on_activate(cx.listener(|view, _, cx| {
                if view.panel.is_none() {
                    let panel = LocalPanel {
                        updates: 0,
                        observed: Rc::clone(&view.signals.local_updates),
                        renders: Rc::clone(&view.signals.local_renders),
                    };
                    view.panel = Some(cx.try_new_entity(panel).map_err(|failure| {
                        fret_ui::ActionFailure::from_entity_error(failure.into_parts().0)
                    })?);
                    view.signals.panel_created.set(true);
                }
                Ok(ActivateOutcome::none())
            }))
            .child(text("Fret vNext — actual GPU workbench probe"));
        let rows = column().keyed_children((0..self.rows).map(|index| {
            (
                index as u64,
                container()
                    .layout(fixed_height(22.0))
                    .background(if index % 2 == 0 {
                        Color::from_srgb_hex_rgb(0x222936)
                    } else {
                        Color::from_srgb_hex_rgb(0x293140)
                    })
                    .child(row().children((
                        text("●").color(Color::from_srgb_hex_rgb(0x3dbb99)),
                        text(format!(
                            "Retained row {index:05} — mixed text and background"
                        )),
                    ))),
            )
        }));
        container()
            .fill()
            .background(Color::from_srgb_hex_rgb(0x171b24))
            .child(
                column()
                    .fill()
                    .child(setup)
                    .optional_child(self.panel.clone())
                    .child(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::task::Poll;

    use fret_core::{
        AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Rect, Size,
    };
    use fret_host_winit::{NativeLifecycleFrameDriver, NativeLifecyclePort};
    use fret_render::{
        BackendFailure, BorrowedSurfaceTarget, NullRenderServices, RenderBackend,
        RenderCapabilities, RenderFrame, RenderServicePort, SurfaceMetrics, SurfaceMetricsUpdate,
    };
    use fret_runtime::lifecycle::{
        ApplicationLifecycleBootstrap, LifecycleInitialWindowBatchOpenOutcome,
        LifecycleInitialWindowRequest, LifecyclePortError, LifecycleWindowCloseOutcome,
        LifecycleWindowEventOutcome, LifecycleWindowFrameOutcome, LifecycleWindowRequest,
    };
    use fret_runtime::resource::ScopeKey;
    use fret_ui::publication::InitialWindowUiBatchMember;

    use super::*;

    // TestApp has no public paint boundary. Keep native publication, layout, and paint real;
    // only GPU submission is replaced, using the existing headless resource services.
    #[derive(Debug, Default)]
    struct HeadlessBackend {
        services: NullRenderServices,
    }

    // SAFETY: the backend retains no raw target handles and owns no external resources.
    unsafe impl RenderBackend for HeadlessBackend {
        type Surface = ();
        type PreparedFrame = ();
        type Error = Infallible;

        fn capabilities(&self) -> RenderCapabilities {
            RenderCapabilities::default()
        }

        fn services(&mut self) -> &mut dyn RenderServicePort {
            &mut self.services
        }

        fn create_surface(
            &mut self,
            _target: &BorrowedSurfaceTarget<'_>,
            _metrics: SurfaceMetrics,
        ) -> Result<Self::Surface, Self::Error> {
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
            _frame: RenderFrame<'_>,
        ) -> Result<Self::PreparedFrame, Self::Error> {
            Ok(())
        }

        fn present(
            &mut self,
            _surface: &mut Self::Surface,
            _prepared: Self::PreparedFrame,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn discard(&mut self, _prepared: Self::PreparedFrame) {}

        fn classify_error(&self, error: &Self::Error) -> BackendFailure {
            match *error {}
        }

        fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
            Ok(())
        }

        fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }
    }

    #[test]
    fn local_panel_click_republishes_after_layout_and_paint_with_keyed_sibling() {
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
            HeadlessBackend::default(),
        )
        .expect("register the headless native target");
        port.bind_registered_target(platform_window)
            .expect("bind the headless renderer");
        let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
            .attach_ui()
            .unwrap_or_else(|_| panic!("attach the lifecycle UI authority"));
        let request = LifecycleWindowRequest::new(
            platform_window,
            ScopeKey::from_u128(0x0070_726f_6265),
            "workload publication regression",
            None,
        );
        let opened = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(
                request,
                Workbench {
                    rows: 1,
                    signals: Rc::clone(&signals),
                    panel: None,
                },
            )],
            |cx| {
                let window = cx.window(0).expect("staged Window");
                let root = cx.take_root(0).expect("staged Workbench");
                let members = vec![InitialWindowUiBatchMember::new(
                    window.platform_window(),
                    bounds,
                    "workload-regression",
                    root,
                )];
                let (port, authorization) = cx
                    .take_port_and_ui_authorization()
                    .expect("one exact UI authorization");
                port.ui_mut()
                    .publish_initial_window_batch(authorization, members)
                    .into_lifecycle_outcome(|_| LifecyclePortError::new(0x7072_0001))
            },
        );
        let window = match opened {
            LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
                assert_eq!(windows.len(), 1);
                windows[0]
            }
            LifecycleInitialWindowBatchOpenOutcome::Rejected { error, .. } => {
                panic!(
                    "initial Workbench publication rejected: {:?}",
                    error.cause()
                );
            }
            LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => {
                panic!(
                    "initial Workbench publication needs recovery: {:?}",
                    error.cause()
                );
            }
        };

        let mut frames = NativeLifecycleFrameDriver::default();
        let initial = frames
            .drive_window(&mut lifecycle, window)
            .expect("initial Workbench must layout and paint before the setup click");
        assert!(initial.report().render_progress());
        assert!(initial.report().present_progress());

        // The second click dirties only LocalPanel, beside the already painted keyed row.
        // Do not clear handlers or bypass the retained-product audit before publishing.
        for (y, action, expected_updates) in [(20.0, "create-panel", 0), (60.0, "local-update", 1)]
        {
            let sequence = 10 + expected_updates;
            lifecycle
                .with_window_target(window, |port, _| {
                    port.ui_mut()
                        .begin_frame_measurements(platform_window, sequence, true);
                })
                .expect("cost observation uses the exact current Window");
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
                assert_eq!(
                    lifecycle.dispatch_window_event(window, &Event::Pointer(event)),
                    LifecycleWindowEventOutcome::Dispatched,
                    "{action} must traverse the current laid-out publication",
                );
            }

            assert_eq!(
                lifecycle.republish_invalidated_windows(),
                LifecycleWindowFrameOutcome::Published { windows: 1 },
                "{action} must publish successfully after the preceding layout/paint",
            );
            let costs = lifecycle
                .with_window_target(window, |port, _| {
                    let ui = port.ui_mut();
                    assert!(
                        ui.frame_measurements(platform_window, sequence + 1)
                            .is_none()
                    );
                    ui.frame_measurements(platform_window, sequence)
                })
                .expect("the admitted Window remains current")
                .expect("measured operations retain their exact frame sample");
            assert_eq!(costs.dispatch.calls, 2);
            assert_eq!(costs.publication.calls, 1);
            assert_eq!(costs.phase_retained_inventory.calls, 2);
            if action == "local-update" {
                assert_eq!(costs.full_rebuild_lower_mount.calls, 1);
                assert_eq!(costs.full_rebuild_runtime_prepare.calls, 1);
                assert_eq!(costs.full_rebuild_retirement.calls, 1);
                assert!(costs.full_rebuild_frame_elements > 0);
            }
            let frame = frames
                .drive_window(&mut lifecycle, window)
                .unwrap_or_else(|error| panic!("{action} must layout and paint: {error:?}"));
            assert!(frame.report().render_progress(), "{action} must render");
            assert!(frame.report().present_progress(), "{action} must present");
            assert!(
                signals.panel_created.get(),
                "the setup click must create LocalPanel"
            );
            assert_eq!(signals.local_updates.get(), expected_updates, "{action}");
        }

        let authored_before = (signals.root_renders.get(), signals.local_renders.get());
        for pointer in [false, true] {
            if pointer {
                frames.enqueue_window_event(
                    window,
                    Event::Pointer(PointerEvent::Move {
                        pointer_id: PointerId(1),
                        position: Point::new(Px(24.0), Px(100.0)),
                        buttons: Default::default(),
                        modifiers: Default::default(),
                        pointer_type: PointerType::Mouse,
                    }),
                );
            }
            let frame = frames
                .drive_window(&mut lifecycle, window)
                .expect("unchanged and pointer-only frames must present");
            assert!(frame.report().render_progress());
            assert!(frame.report().present_progress());
            assert_eq!(frame.report().input_progress(), pointer);
            assert_eq!(frames.pending_input_count(window), 0);
            assert_eq!(signals.local_updates.get(), 1);
            assert_eq!(
                (signals.root_renders.get(), signals.local_renders.get()),
                authored_before
            );
        }

        assert!(matches!(
            lifecycle.close_window(window),
            LifecycleWindowCloseOutcome::Closed { .. }
        ));
    }
}
