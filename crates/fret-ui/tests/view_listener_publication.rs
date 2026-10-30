use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use fret_core::{
    AppWindowId, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px, Rect, Size,
};
use fret_runtime::execution::{
    DispatchPriority, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
    FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
};
use fret_runtime::owner::OwnerError;
use fret_runtime::resource::{
    Resource, ResourceError, ResourceId, ResourceScopes, ScopeId, ScopeKey,
};
use fret_runtime::subscription::source::{
    Source, SourceActivation, SourceActivationError, SourceActivationReceipt, SourceCodec,
    SourceDecodeError, SourceDriverKind, SourceKindId,
};
use fret_runtime::subscription::{SubscriptionError, SubscriptionUnregisterError};
use fret_runtime::window_publication::WindowPublicationId;
use fret_runtime::{
    Application, Dispatcher, Effect, Entity, ExecCapabilities, ExtensionId, ExtensionManifest,
    ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion, LocalContributionKey,
    RuntimeRestartReason,
};
use fret_ui::action::ActivateReason;
use fret_ui::authoring::pressable;
use fret_ui::element::{LayoutStyle, Length, PressableProps, SizeStyle, TextProps};
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{
    ActionFailure, ActivateOutcome, AuthoringError, IntoElement, ParentElement, View, ViewCx,
};
use slotmap::KeyData;

mod support;
use support::{FakeUiServices, click_window};

const COUNTER: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_3001),
    "tests.view-listener-counter",
    ResourceScopes::WINDOW,
);

const FAILURE_PROBE: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_3005),
    "tests.view-listener-failure-probe",
    ResourceScopes::APP,
)
.provided_by_extension(FAILURE_PROBE_EXTENSION);

#[derive(Default)]
struct CounterView {
    total: u64,
}

#[derive(Default)]
struct DynamicEntityView {
    child: Option<Entity<u64>>,
}

#[derive(Default)]
struct FailingCounterView {
    total: u64,
}

#[derive(Clone, Copy)]
enum StatefulRuntimeFailureBehavior {
    Swallow,
    Rewrap,
    Panic,
    Replay,
}

struct RuntimeFailingCounterView {
    total: u64,
    behavior: StatefulRuntimeFailureBehavior,
    replayed_error: Option<ResourceError>,
    calls: Rc<Cell<u32>>,
}

#[derive(Debug)]
struct StatefulRuntimeFailurePanicMarker;

const FAILURE_PROBE_EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_3007);
const FAILURE_PROBE_CONTRIBUTION: LocalContributionKey =
    LocalContributionKey::from_u128(0x3444_3008);
const MALFORMED_SOURCE_KIND: SourceKindId = SourceKindId::from_u128(0x3444_300c);

#[derive(Clone, Default)]
struct RetainedDriverSpawner {
    drivers: Arc<Mutex<Vec<SendDriver>>>,
}

unsafe impl FutureSpawner for RetainedDriverSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        self.drivers.lock().unwrap().push(driver);
        Ok(())
    }

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
        let drivers = Arc::clone(&self.drivers);
        Ok(unsafe {
            SendDriverPermit::new(move |driver| drivers.lock().unwrap().push(driver), || {})
        })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
}

#[derive(Default)]
struct NoopDispatcher;

unsafe impl Dispatcher for NoopDispatcher {
    fn dispatch_on_main_thread(&self, task: Runnable) {
        task();
    }

    fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
        task();
    }

    fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
        task();
    }

    fn wake(&self, _window: Option<AppWindowId>) {}

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

fn application_with_execution_ports() -> Application {
    fret_runtime::execution::integration::new_application_with_execution_ports(
        Arc::new(NoopDispatcher),
        Arc::new(RetainedDriverSpawner::default()),
    )
}

#[derive(Clone, Copy)]
enum MalformedReceiptMode {
    Seed,
    Replay,
}

struct MalformedReceiptSource {
    mode: MalformedReceiptMode,
    retained: Rc<RefCell<Option<SourceActivationReceipt>>>,
}

impl SourceCodec for MalformedReceiptSource {
    type Event = ();
    const KIND: SourceKindId = MALFORMED_SOURCE_KIND;
    const SCHEMA: u32 = 1;

    fn decode(_payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
        Ok(())
    }
}

// SAFETY: this deliberately malformed test adapter violates exact-receipt return in `Replay`
// mode. The regression proves that runtime validation fails closed before the author callback can
// downgrade that failure. The seed mode submits its unregister driver before retaining a receipt.
unsafe impl Source for MalformedReceiptSource {
    fn driver_kind(&self) -> SourceDriverKind {
        SourceDriverKind::Send
    }

    fn canonical_config(&self) -> Arc<[u8]> {
        Arc::from([match self.mode {
            MalformedReceiptMode::Seed => 0,
            MalformedReceiptMode::Replay => 1,
        }])
    }

    fn activate(
        self,
        activation: SourceActivation,
    ) -> Result<SourceActivationReceipt, SourceActivationError> {
        match self.mode {
            MalformedReceiptMode::Seed => {
                let activated = activation
                    .into_send()?
                    .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
                self.retained.replace(Some(activated.finish()));
                Err(SourceActivationError::new(
                    "seeded one deliberately retained receipt",
                ))
            }
            MalformedReceiptMode::Replay => Ok(self
                .retained
                .borrow_mut()
                .take()
                .expect("the seed activation must retain one foreign receipt")),
        }
    }
}

struct SubscriptionRecoveryView {
    retained: Rc<RefCell<Option<SourceActivationReceipt>>>,
    calls: Rc<Cell<u32>>,
}

impl View for CounterView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let current = cx.read_resource(COUNTER, |value| *value)?;
        let props = PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        Ok(pressable(props)
            .on_activate(cx.listener(|view, reason, cx| {
                assert_eq!(reason, ActivateReason::Pointer);
                view.total += 1;
                cx.update_resource(COUNTER, |value| *value += 1)
                    .map_err(ActionFailure::from_resource_error)?;
                Ok(ActivateOutcome::dispatch("tests.stateful-save").focus_self())
            }))
            .child(TextProps::new(format!("{current}"))))
    }
}

impl View for FailingCounterView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let props = PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        pressable(props).on_activate(cx.listener(|view, _, _cx| {
            view.total += 1;
            Err(ActionFailure::new(
                "tests.save-failed",
                "the simulated save failed",
            ))
        }))
    }
}

impl View for RuntimeFailingCounterView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let props = PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        pressable(props).on_activate(cx.listener(|view, _, cx| {
            view.total += 1;
            view.calls.set(view.calls.get() + 1);
            match view.behavior {
                StatefulRuntimeFailureBehavior::Swallow => {
                    let _ = cx.read_resource(FAILURE_PROBE, |_| ());
                    Ok(ActivateOutcome::dispatch("tests.must-not-run-after-recovery").focus_self())
                }
                StatefulRuntimeFailureBehavior::Rewrap => {
                    let error = cx
                        .read_resource(FAILURE_PROBE, |_| ())
                        .expect_err("the Extension-owned Resource must remain poisoned");
                    Err(ActionFailure::new(
                        "tests.rewrapped-resource-error",
                        error.to_string(),
                    ))
                }
                StatefulRuntimeFailureBehavior::Panic => {
                    let _ = cx.read_resource(FAILURE_PROBE, |_| ());
                    panic_any(StatefulRuntimeFailurePanicMarker)
                }
                StatefulRuntimeFailureBehavior::Replay => Err(ActionFailure::from_resource_error(
                    view.replayed_error
                        .clone()
                        .expect("the replay case must carry one foreign diagnostic"),
                )),
            }
        }))
    }
}

impl View for SubscriptionRecoveryView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let props = PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        pressable(props).on_activate(cx.listener(|view, _, cx| {
            view.calls.set(view.calls.get() + 1);
            let seed_error = cx
                .subscribe(
                    "typed outcome malformed receipt seed",
                    MalformedReceiptSource {
                        mode: MalformedReceiptMode::Seed,
                        retained: Rc::clone(&view.retained),
                    },
                    |_, (), _| {},
                )
                .expect_err("the seed source deliberately returns an activation error");
            assert!(matches!(seed_error, SubscriptionError::Activation(_)));

            let _ = cx.subscribe(
                "typed outcome malformed receipt replay",
                MalformedReceiptSource {
                    mode: MalformedReceiptMode::Replay,
                    retained: Rc::clone(&view.retained),
                },
                |_, (), _| {},
            );
            Ok(
                ActivateOutcome::dispatch("tests.must-not-run-after-subscription-recovery")
                    .focus_self(),
            )
        }))
    }
}

fn install_failure_probe(app: &mut Application) {
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        FAILURE_PROBE_EXTENSION,
        "stateful-action-failure-probe",
        ExtensionVersion::new(1, 0, 0),
    ))
    .unwrap();
    registrar
        .provide_resource(
            FAILURE_PROBE_CONTRIBUTION,
            ExtensionScopeTarget::App,
            FAILURE_PROBE,
            7_u64,
        )
        .unwrap();
    let _commit = app.install_extension(registrar.finish()).unwrap();
}

fn poison_failure_probe(app: &mut Application) -> ResourceError {
    let panic = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: this owner-crate test deliberately synthesizes a provider-owned callback panic
        // in order to exercise the later recovery-reporting boundary.
        let _ = unsafe {
            app.update_resource_as_provider_unchecked(
                app.app_scope(),
                FAILURE_PROBE,
                |_, _| -> () { panic!("poison stateful action Resource probe") },
            )
        };
    }));
    assert!(panic.is_err());
    assert_eq!(app.restart_reason(), None);
    app.read_resource(app.app_scope(), FAILURE_PROBE, |_| ())
        .unwrap_err()
}

fn foreign_poisoned_resource_error() -> ResourceError {
    let mut app = Application::new();
    install_failure_probe(&mut app);
    poison_failure_probe(&mut app)
}

struct StatefulRuntimeFailureHarness {
    app: Application,
    window: AppWindowId,
    window_scope: ScopeId,
    windows: WindowUiRuntime,
    services: FakeUiServices,
    _view: Entity<RuntimeFailingCounterView>,
    calls: Rc<Cell<u32>>,
    publication: WindowPublicationId,
    expected_error: Option<ResourceError>,
}

impl StatefulRuntimeFailureHarness {
    fn new(
        key: u64,
        behavior: StatefulRuntimeFailureBehavior,
        replayed_error: Option<ResourceError>,
        install_probe: bool,
    ) -> Self {
        let mut app = Application::new();
        let window = AppWindowId::from(KeyData::from_ffi(key));
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(u128::from(key)),
                "stateful runtime failure window",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let expected_error = if install_probe {
            install_failure_probe(&mut app);
            Some(poison_failure_probe(&mut app))
        } else {
            None
        };
        let calls = Rc::new(Cell::new(0));
        let view = app
            .new_entity(RuntimeFailingCounterView {
                total: 0,
                behavior,
                replayed_error,
                calls: Rc::clone(&calls),
            })
            .unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = attach_window_ui(&mut app).unwrap();
        let mut services = FakeUiServices;
        let publication = windows
            .publish_window(
                &mut app,
                &mut support::FakeUiServices,
                window,
                bounds,
                "stateful-runtime-failure-root",
                view.clone(),
            )
            .unwrap();
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        Self {
            app,
            window,
            window_scope,
            windows,
            services,
            _view: view,
            calls,
            publication,
            expected_error,
        }
    }

    fn activate(&mut self) -> Result<(), AuthoringError> {
        let position = Point::new(Px(24.0), Px(24.0));
        self.windows.dispatch_window_event(
            &mut self.app,
            self.window,
            &mut self.services,
            &Event::Pointer(PointerEvent::Down {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )?;
        self.windows.dispatch_window_event(
            &mut self.app,
            self.window,
            &mut self.services,
            &Event::Pointer(PointerEvent::Up {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
    }

    fn assert_exact_restart(&self) {
        assert_eq!(
            self.app.restart_reason(),
            Some(RuntimeRestartReason::UiActionRuntimeFailed {
                window: self.window_scope,
                publication: self.publication,
            })
        );
    }

    fn assert_no_semantic_requests(&mut self) {
        assert!(!self.app.flush_effects().into_iter().any(|effect| {
            matches!(
                effect,
                Effect::Command { command, .. }
                    if command.as_str() == "tests.must-not-run-after-recovery"
            )
        }));
    }

    fn shutdown(mut self) {
        let status = self
            .windows
            .shutdown(&mut self.app, &mut self.services)
            .unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }
}

impl View for DynamicEntityView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let props = PressableProps {
            layout: LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        Ok(pressable(props)
            .on_activate(cx.listener(|view, _, cx| {
                if view.child.is_some() {
                    view.child.take();
                } else {
                    view.child = Some(cx.try_new_entity(41_u64).unwrap());
                }
                Ok(ActivateOutcome::none())
            }))
            .child(TextProps::new("toggle child")))
    }
}

#[test]
fn stateful_listener_merges_pointer_focus_with_returned_outcome_and_updates_scoped_state() {
    let mut app = Application::new();
    let window = AppWindowId::from(KeyData::from_ffi(0x3444_3002));
    let window_scope = app
        .create_window_scope(ScopeKey::from_u128(0x3444_3002), "listener window", None)
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    app.provide_resource(window_scope, COUNTER, 10).unwrap();
    let view = app.new_entity(CounterView::default()).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut windows = attach_window_ui(&mut app).unwrap();
    let mut services = FakeUiServices;

    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "listener-root",
            view.clone(),
        )
        .unwrap();
    click_window(&mut windows, &mut app, window, bounds, &mut services);

    assert_eq!(view.read(&app, |view| view.total).unwrap(), 1);
    assert_eq!(
        app.read_resource(window_scope, COUNTER, |value| *value)
            .unwrap(),
        11
    );
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), window_scope);
    assert_eq!(invalidated[0].publication_id(), publication);
    assert!(app.flush_effects().into_iter().any(|effect| {
        matches!(
            effect,
            Effect::Command {
                window: Some(effect_window),
                command,
            } if effect_window == window && command.as_str() == "tests.stateful-save"
        )
    }));
}

#[test]
fn author_failure_keeps_state_and_revision_but_discards_semantic_requests() {
    let mut app = Application::new();
    let window = AppWindowId::from(KeyData::from_ffi(0x3444_3004));
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x3444_3004),
            "failing listener window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    let view = app.new_entity(FailingCounterView::default()).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut windows = attach_window_ui(&mut app).unwrap();
    let mut services = FakeUiServices;
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "failing-listener-root",
            view.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let revision_before = view.revision(&app).unwrap();
    let position = Point::new(Px(24.0), Px(24.0));
    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::Pointer(PointerEvent::Down {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap();
    let error = windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::Pointer(PointerEvent::Up {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ActionFailed { failure, .. }
            if failure.code() == "tests.save-failed"
    ));
    assert_eq!(view.read(&app, |view| view.total).unwrap(), 1);
    assert_eq!(view.revision(&app).unwrap(), revision_before + 1);
    assert!(
        !app.flush_effects()
            .into_iter()
            .any(|effect| matches!(effect, Effect::Command { .. }))
    );

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn stateful_runtime_failure_survives_author_swallow_and_discards_requests() {
    let mut harness = StatefulRuntimeFailureHarness::new(
        0x3444_3006,
        StatefulRuntimeFailureBehavior::Swallow,
        None,
        true,
    );
    let expected_error = harness.expected_error.clone().unwrap();
    let error = harness.activate().unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ActionResourceRuntimeRestartRequired {
            publication,
            ref error,
            ..
        } if publication == harness.publication && error == &expected_error
    ));
    assert!(matches!(
        error,
        AuthoringError::ActionResourceRuntimeRestartRequired {
            error: ResourceError::Owner(OwnerError::Poisoned { .. })
                | ResourceError::PoisonedSlot { .. },
            ..
        }
    ));
    assert_eq!(harness.calls.get(), 1);
    harness.assert_exact_restart();
    harness.assert_no_semantic_requests();
    harness.shutdown();
}

#[test]
fn stateful_runtime_failure_survives_author_rewrap() {
    let mut harness = StatefulRuntimeFailureHarness::new(
        0x3444_3009,
        StatefulRuntimeFailureBehavior::Rewrap,
        None,
        true,
    );
    let expected_error = harness.expected_error.clone().unwrap();
    let error = harness.activate().unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ActionResourceRuntimeRestartRequired {
            publication,
            ref error,
            ..
        } if publication == harness.publication && error == &expected_error
    ));
    assert!(matches!(
        error,
        AuthoringError::ActionResourceRuntimeRestartRequired {
            error: ResourceError::Owner(OwnerError::Poisoned { .. })
                | ResourceError::PoisonedSlot { .. },
            ..
        }
    ));
    assert_eq!(harness.calls.get(), 1);
    harness.assert_exact_restart();
    harness.assert_no_semantic_requests();
    harness.shutdown();
}

#[test]
fn stateful_runtime_failure_wins_before_a_later_callback_panic() {
    let mut harness = StatefulRuntimeFailureHarness::new(
        0x3444_300a,
        StatefulRuntimeFailureBehavior::Panic,
        None,
        true,
    );
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = harness.activate();
    }))
    .unwrap_err();

    assert!(
        panic
            .downcast_ref::<StatefulRuntimeFailurePanicMarker>()
            .is_some()
    );
    assert_eq!(harness.calls.get(), 1);
    harness.assert_exact_restart();
    harness.assert_no_semantic_requests();
    harness.shutdown();
}

#[test]
fn replayed_foreign_resource_error_has_no_runtime_recovery_authority() {
    let foreign_error = foreign_poisoned_resource_error();
    let mut harness = StatefulRuntimeFailureHarness::new(
        0x3444_300b,
        StatefulRuntimeFailureBehavior::Replay,
        Some(foreign_error.clone()),
        false,
    );

    let error = harness.activate().unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::ActionFailed {
            publication,
            failure,
            ..
        } if publication == harness.publication
            && failure.code() == "activation.resource"
            && failure.message() == foreign_error.to_string()
    ));
    assert_eq!(harness.calls.get(), 1);
    assert_eq!(harness.app.restart_reason(), None);
    harness.assert_no_semantic_requests();
    harness.shutdown();
}

#[test]
fn stateful_subscription_recovery_survives_author_swallow_and_discards_requests() {
    let mut app = application_with_execution_ports();
    let window = AppWindowId::from(KeyData::from_ffi(0x3444_300c));
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x3444_300c),
            "stateful subscription recovery window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    let calls = Rc::new(Cell::new(0));
    let view = app
        .new_entity(SubscriptionRecoveryView {
            retained: Rc::new(RefCell::new(None)),
            calls: Rc::clone(&calls),
        })
        .unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut windows = attach_window_ui(&mut app).unwrap();
    let mut services = FakeUiServices;
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "stateful-subscription-recovery-root",
            view.clone(),
        )
        .unwrap();

    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let position = Point::new(Px(24.0), Px(24.0));
    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::Pointer(PointerEvent::Down {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap();
    let error = windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::Pointer(PointerEvent::Up {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ActionSubscriptionRuntimeRestartRequired {
            publication: failed_publication,
            error: SubscriptionError::Activation(_),
            ..
        } if failed_publication == publication
    ));
    assert_eq!(calls.get(), 1);
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::SubscriptionDriverFailed { .. })
    ));
    assert!(!app.flush_effects().into_iter().any(|effect| {
        matches!(
            effect,
            Effect::Command { command, .. }
                if command.as_str() == "tests.must-not-run-after-subscription-recovery"
        )
    }));

    let status = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    assert_eq!(status.closed_windows(), 1);
    assert_eq!(status.retired_publications(), 1);
}

#[test]
fn view_listener_creates_and_releases_an_entity_at_event_time() {
    let mut app = Application::new();
    let window = AppWindowId::from(KeyData::from_ffi(0x3444_3003));
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x3444_3003),
            "dynamic Entity window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    let view = app.new_entity(DynamicEntityView::default()).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut windows = attach_window_ui(&mut app).unwrap();
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "dynamic-entity-root",
            view.clone(),
        )
        .unwrap();
    click_window(&mut windows, &mut app, window, bounds, &mut services);

    let child = view
        .read(&app, |view| view.child.as_ref().unwrap().clone())
        .unwrap();
    let weak = child.downgrade();
    assert_eq!(child.read(&app, |value| *value).unwrap(), 41);
    drop(child);

    click_window(&mut windows, &mut app, window, bounds, &mut services);

    assert!(view.read(&app, |view| view.child.is_none()).unwrap());
    assert!(weak.upgrade().is_none());
}
