use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::rc::Rc;

use fret_core::{
    AppWindowId, Event, KeyCode, MouseButton, Point, PointerEvent, PointerId, PointerType, Px,
    Rect, SemanticsAction, SemanticsActionOutcome, SemanticsActionRejectReason,
    SemanticsActionRequest, Size, TimerToken,
};
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId, ScopeKey};
use fret_runtime::restart::{RuntimeRestartReason, UiWindowExecutionPhase};
use fret_runtime::{Application, Effect, Entity};
use fret_ui::action::ActivateReason;
use fret_ui::authoring::{ElementNode, pressable};
use fret_ui::element::{ElementKind, LayoutStyle, Length, PressableProps, ScrollProps, SizeStyle};
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{
    ActionFailure, ActivateOutcome, AuthoringError, ComponentCx, ElementRuntime, IntoElement,
    ParentElement, RenderOnce, View, ViewCx,
};

mod support;
use support::{FakeUiServices, click_window};

fn pressable_props() -> PressableProps {
    PressableProps {
        layout: LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(120.0)),
                height: Length::Px(Px(48.0)),
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(Debug)]
struct ScopedListenerValue(&'static str);

const SCOPED_LISTENER_VALUE: Resource<ScopedListenerValue> = Resource::transient(
    ResourceId::from_u128(0x3444_60c0),
    "tests.stateless-listener-scope",
    ResourceScopes::ALL,
);

struct StatelessButton {
    calls: Rc<Cell<u32>>,
    target: Rc<RefCell<Option<fret_ui::GlobalElementId>>>,
}

impl RenderOnce for StatelessButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let calls = self.calls;
        let target = self.target;
        pressable(pressable_props()).on_activate(cx.listener(move |reason, action_cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            calls.set(calls.get() + 1);
            *target.borrow_mut() = Some(action_cx.target());
            Ok(ActivateOutcome::none())
        }))
    }
}

struct ParentView {
    calls: Rc<Cell<u32>>,
    target: Rc<RefCell<Option<fret_ui::GlobalElementId>>>,
}

struct HandlerCapture {
    calls: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
}

impl Drop for HandlerCapture {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct PointerButton {
    calls: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
}

struct ActionStateButton {
    calls: Rc<Cell<u32>>,
}

struct AuthorFailureButton {
    calls: Rc<Cell<u32>>,
}

struct ConflictingOutcomeButton {
    calls: Rc<Cell<u32>>,
}

struct ScopedListenerState {
    seen: Rc<RefCell<Option<&'static str>>>,
}

struct ScopedEntityButton {
    state: Entity<ScopedListenerState>,
}

struct AccessibleButton {
    calls: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
}

struct KeyboardButton {
    pointer_calls: Rc<Cell<u32>>,
    keyboard_calls: Rc<Cell<u32>>,
}

#[derive(Debug)]
struct DispatchPanicMarker;

struct PanickingPointerButton {
    calls: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
}

impl RenderOnce for PanickingPointerButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let capture = HandlerCapture {
            calls: self.calls,
            drops: self.drops,
        };
        pressable(pressable_props()).on_activate(cx.listener(move |reason, _| {
            assert_eq!(reason, ActivateReason::Pointer);
            capture.calls.set(capture.calls.get() + 1);
            panic_any(DispatchPanicMarker);
        }))
    }
}

impl RenderOnce for PointerButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let capture = HandlerCapture {
            calls: self.calls,
            drops: self.drops,
        };
        pressable(pressable_props()).on_activate(cx.listener(move |reason, _| {
            assert_eq!(reason, ActivateReason::Pointer);
            capture.calls.set(capture.calls.get() + 1);
            Ok(ActivateOutcome::none())
        }))
    }
}

impl RenderOnce for ActionStateButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let calls = self.calls;
        pressable(pressable_props()).on_activate(cx.listener(move |reason, action_cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            calls.set(calls.get() + 1);
            action_cx.dispatch("tests.stateless-outcome");
            action_cx.focus_self();
            Ok(ActivateOutcome::none())
        }))
    }
}

impl RenderOnce for AuthorFailureButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let calls = self.calls;
        pressable(pressable_props()).on_activate(cx.listener(move |reason, action_cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            calls.set(calls.get() + 1);
            action_cx.dispatch("tests.must-not-escape-author-failure");
            action_cx.focus_self();
            Err(ActionFailure::new(
                "tests.stateless-author-failure",
                "the simulated stateless action failed",
            ))
        }))
    }
}

impl RenderOnce for ConflictingOutcomeButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let calls = self.calls;
        pressable(pressable_props()).on_activate(cx.listener(move |reason, action_cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            calls.set(calls.get() + 1);
            action_cx.dispatch("tests.context-command");
            Ok(ActivateOutcome::dispatch("tests.returned-command"))
        }))
    }
}

impl RenderOnce for ScopedEntityButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let state = self.state;
        pressable(pressable_props()).on_activate(cx.listener(move |reason, action_cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            action_cx
                .update_entity(&state, |state, update_cx| {
                    let value = update_cx
                        .read_resource(SCOPED_LISTENER_VALUE, |value| value.0)
                        .expect("the admitted handler scope should resolve its scoped Resource");
                    *state.seen.borrow_mut() = Some(value);
                })
                .expect("the captured Entity should remain live");
            Ok(ActivateOutcome::none())
        }))
    }
}

impl RenderOnce for AccessibleButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let capture = HandlerCapture {
            calls: self.calls,
            drops: self.drops,
        };
        pressable(pressable_props()).on_activate(cx.listener(move |reason, _| {
            assert_eq!(reason, ActivateReason::Keyboard);
            capture.calls.set(capture.calls.get() + 1);
            Ok(ActivateOutcome::none())
        }))
    }
}

impl RenderOnce for KeyboardButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let pointer_calls = self.pointer_calls;
        let keyboard_calls = self.keyboard_calls;
        pressable(pressable_props()).on_activate(cx.listener(move |reason, _| {
            match reason {
                ActivateReason::Pointer => pointer_calls.set(pointer_calls.get() + 1),
                ActivateReason::Keyboard => keyboard_calls.set(keyboard_calls.get() + 1),
            }
            Ok(ActivateOutcome::none())
        }))
    }
}

impl View for ParentView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        StatelessButton {
            calls: self.calls.clone(),
            target: self.target.clone(),
        }
    }
}

fn setup(index: u128) -> (Application, AppWindowId, WindowUiRuntime, Rect) {
    let (app, window, _, _, windows, bounds) = setup_scoped(index, false);
    (app, window, windows, bounds)
}

fn setup_scoped(
    index: u128,
    in_workspace: bool,
) -> (
    Application,
    AppWindowId,
    Option<ScopeId>,
    ScopeId,
    WindowUiRuntime,
    Rect,
) {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let workspace_scope = in_workspace
        .then(|| {
            app.create_workspace_scope(
                ScopeKey::from_u128(0x3444_6100 + index),
                "stateless listener workspace",
            )
        })
        .transpose()
        .unwrap();
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x3444_6000 + index),
            "stateless listener window",
            workspace_scope,
        )
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    let windows = attach_window_ui(&mut app).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    (app, window, workspace_scope, window_scope, windows, bounds)
}

fn click_window_result(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    bounds: Rect,
    services: &mut FakeUiServices,
) -> Result<(), AuthoringError> {
    windows.layout_window(app, window, services, bounds, 1.0)?;
    let position = Point::new(Px(24.0), Px(24.0));
    windows.dispatch_window_event(
        app,
        window,
        services,
        &Event::Pointer(PointerEvent::Down {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_id: PointerId(1),
            pointer_type: PointerType::Mouse,
        }),
    )?;
    windows.dispatch_window_event(
        app,
        window,
        services,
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

fn current_invoke_request(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    bounds: Rect,
    services: &mut FakeUiServices,
) -> SemanticsActionRequest {
    assert!(
        windows
            .request_window_semantics_snapshot(app, window)
            .unwrap()
    );
    windows
        .layout_window(app, window, services, bounds, 1.0)
        .unwrap();
    let publication = windows
        .current_window_semantics_snapshot(app, window)
        .unwrap()
        .expect("current semantics publication");
    let target = publication
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.actions.invoke)
        .expect("published invoke action")
        .id;
    SemanticsActionRequest {
        window,
        tree: publication.tree(),
        revision: publication.revision(),
        target,
        action: SemanticsAction::Invoke,
    }
}

#[test]
fn root_render_once_listener_invokes_through_the_current_window_publication() {
    let (mut app, window, mut windows, bounds) = setup(1);
    let calls = Rc::new(Cell::new(0));
    let target = Rc::new(RefCell::new(None));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "stateless-listener-root",
            StatelessButton {
                calls: calls.clone(),
                target: target.clone(),
            },
        )
        .unwrap();
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    let element = snapshot.child_elements()[0].unwrap();

    click_window(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(calls.get(), 1);
    assert_eq!(*target.borrow(), Some(element));
}

#[test]
fn render_once_nested_in_a_view_keeps_a_stateless_window_handler() {
    let (mut app, window, mut windows, bounds) = setup(2);
    let calls = Rc::new(Cell::new(0));
    let target = Rc::new(RefCell::new(None));
    let mut services = FakeUiServices;
    let view = app
        .new_entity(ParentView {
            calls: calls.clone(),
            target: target.clone(),
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "nested-stateless-listener-root",
            view.clone(),
        )
        .unwrap();
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    let element = snapshot.child_elements()[0].unwrap();

    click_window(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(calls.get(), 1);
    assert_eq!(*target.borrow(), Some(element));
}

#[test]
fn stateless_listener_entity_update_uses_the_admitted_window_scope() {
    let (mut app, window, _, window_scope, mut windows, bounds) = setup_scoped(11, false);
    app.provide_resource(
        app.app_scope(),
        SCOPED_LISTENER_VALUE,
        ScopedListenerValue("app"),
    )
    .unwrap();
    app.provide_resource(
        window_scope,
        SCOPED_LISTENER_VALUE,
        ScopedListenerValue("window"),
    )
    .unwrap();
    let seen = Rc::new(RefCell::new(None));
    let state = app
        .new_entity(ScopedListenerState { seen: seen.clone() })
        .unwrap();
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "stateless-window-scope",
            ScopedEntityButton { state },
        )
        .unwrap();
    click_window(&mut windows, &mut app, window, bounds, &mut services);

    assert_eq!(*seen.borrow(), Some("window"));
    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn stateless_listener_entity_update_uses_the_admitted_workspace_fallback() {
    let (mut app, window, workspace_scope, _, mut windows, bounds) = setup_scoped(12, true);
    let workspace_scope = workspace_scope.expect("workspace-backed fixture");
    app.provide_resource(
        app.app_scope(),
        SCOPED_LISTENER_VALUE,
        ScopedListenerValue("app"),
    )
    .unwrap();
    app.provide_resource(
        workspace_scope,
        SCOPED_LISTENER_VALUE,
        ScopedListenerValue("workspace"),
    )
    .unwrap();
    let seen = Rc::new(RefCell::new(None));
    let state = app
        .new_entity(ScopedListenerState { seen: seen.clone() })
        .unwrap();
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "stateless-workspace-scope",
            ScopedEntityButton { state },
        )
        .unwrap();
    click_window(&mut windows, &mut app, window, bounds, &mut services);

    assert_eq!(*seen.borrow(), Some("workspace"));
    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn pointer_dispatch_uses_only_the_current_publication_handler() {
    let (mut app, window, mut windows, bounds) = setup(3);
    let origin = app.origin();
    let first_calls = Rc::new(Cell::new(0));
    let first_drops = Rc::new(Cell::new(0));
    let second_calls = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "pointer-listener-root",
            PointerButton {
                calls: first_calls.clone(),
                drops: first_drops.clone(),
            },
        )
        .unwrap();
    let first_element = windows
        .current_snapshot(&app, window)
        .unwrap()
        .unwrap()
        .child_elements()[0]
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);

    click_window(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(first_calls.get(), 1);

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "pointer-listener-root",
            PointerButton {
                calls: second_calls.clone(),
                drops: second_drops.clone(),
            },
        )
        .unwrap();
    let second_element = windows
        .current_snapshot(&app, window)
        .unwrap()
        .unwrap()
        .child_elements()[0]
        .unwrap();
    assert_eq!(second_element, first_element);
    assert_eq!(first_drops.get(), 1);
    assert_eq!(second_drops.get(), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);

    click_window(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(first_calls.get(), 1);
    assert_eq!(second_calls.get(), 1);

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
    assert_eq!(second_drops.get(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
}

#[test]
fn published_pointer_dispatch_is_independent_of_the_legacy_element_runtime_lease() {
    let (mut app, window, mut windows, bounds) = setup(4);
    let calls = Rc::new(Cell::new(0));
    let drops = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "published-phase-root",
            PointerButton {
                calls: calls.clone(),
                drops: drops.clone(),
            },
        )
        .unwrap();

    app.with_global_mut_untracked(fret_ui::ElementRuntime::new, |_legacy, app| {
        click_window(&mut windows, app, window, bounds, &mut services);
    });

    assert_eq!(calls.get(), 1);
    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
    assert_eq!(drops.get(), 1);
}

#[test]
fn published_typed_outcome_requests_are_independent_of_the_legacy_element_runtime_lease() {
    let (mut app, window, mut windows, bounds) = setup(10);
    let calls = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "published-action-state-root",
            ActionStateButton {
                calls: calls.clone(),
            },
        )
        .unwrap();

    app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
        click_window(&mut windows, app, window, bounds, &mut services);
    });

    assert_eq!(calls.get(), 1);
    assert!(app.flush_effects().into_iter().any(|effect| {
        matches!(
            effect,
            Effect::Command {
                window: Some(effect_window),
                command,
            } if effect_window == window && command.as_str() == "tests.stateless-outcome"
        )
    }));
    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn author_failure_discards_context_built_requests_without_runtime_recovery() {
    let (mut app, window, mut windows, bounds) = setup(11);
    let calls = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "stateless-author-failure-root",
            AuthorFailureButton {
                calls: Rc::clone(&calls),
            },
        )
        .unwrap();

    let error =
        click_window_result(&mut windows, &mut app, window, bounds, &mut services).unwrap_err();

    assert_eq!(calls.get(), 1);
    assert!(matches!(
        error,
        AuthoringError::ActionFailed { failure, .. }
            if failure.code() == "tests.stateless-author-failure"
    ));
    assert!(!app.flush_effects().into_iter().any(|effect| {
        matches!(
            effect,
            Effect::Command { command, .. }
                if command.as_str() == "tests.must-not-escape-author-failure"
        )
    }));
    assert_eq!(app.restart_reason(), None);

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn conflicting_context_and_returned_requests_fail_before_acceptance() {
    let (mut app, window, mut windows, bounds) = setup(12);
    let calls = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "stateless-conflicting-outcome-root",
            ConflictingOutcomeButton {
                calls: Rc::clone(&calls),
            },
        )
        .unwrap();

    let error =
        click_window_result(&mut windows, &mut app, window, bounds, &mut services).unwrap_err();

    assert_eq!(calls.get(), 1);
    assert!(matches!(
        error,
        AuthoringError::ActionFailed { failure, .. }
            if failure.code() == "activation.request-conflict"
    ));
    assert!(!app.flush_effects().into_iter().any(|effect| {
        matches!(
            effect,
            Effect::Command { command, .. }
                if matches!(
                    command.as_str(),
                    "tests.context-command" | "tests.returned-command"
                )
        )
    }));
    assert_eq!(app.restart_reason(), None);

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn published_keyboard_dispatch_is_independent_of_the_legacy_element_runtime_lease() {
    let (mut app, window, mut windows, bounds) = setup(7);
    let pointer_calls = Rc::new(Cell::new(0));
    let keyboard_calls = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "published-keyboard-root",
            KeyboardButton {
                pointer_calls: pointer_calls.clone(),
                keyboard_calls: keyboard_calls.clone(),
            },
        )
        .unwrap();

    app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
        click_window(&mut windows, app, window, bounds, &mut services);
        windows
            .dispatch_window_event(
                app,
                window,
                &mut services,
                &Event::KeyDown {
                    key: KeyCode::Enter,
                    modifiers: Default::default(),
                    repeat: false,
                },
            )
            .unwrap();
        windows
            .dispatch_window_event(
                app,
                window,
                &mut services,
                &Event::KeyUp {
                    key: KeyCode::Enter,
                    modifiers: Default::default(),
                },
            )
            .unwrap();
    });

    assert_eq!(pointer_calls.get(), 1);
    assert_eq!(keyboard_calls.get(), 1);
    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn published_timer_dispatch_is_independent_of_the_legacy_element_runtime_lease() {
    let (mut app, window, mut windows, bounds) = setup(8);
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "published-timer-root",
            pressable(pressable_props()),
        )
        .unwrap();
    app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
        windows
            .layout_window(app, window, &mut services, bounds, 1.0)
            .unwrap();
        windows
            .dispatch_window_event(
                app,
                window,
                &mut services,
                &Event::Timer {
                    token: TimerToken(0x3444_6008),
                },
            )
            .unwrap();
    });

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn published_scroll_measurement_is_independent_of_the_legacy_element_runtime_lease() {
    let (mut app, window, mut windows, bounds) = setup(9);
    let mut services = FakeUiServices;
    let mut scroll = ScrollProps::default();
    scroll.layout.size = SizeStyle {
        width: Length::Px(Px(160.0)),
        height: Length::Px(Px(80.0)),
        ..Default::default()
    };

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "published-scroll-root",
            ElementNode::new(ElementKind::Scroll(scroll)).child("measured scroll content"),
        )
        .unwrap();

    app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
        windows
            .layout_window(app, window, &mut services, bounds, 1.0)
            .unwrap();
        windows
            .layout_window(app, window, &mut services, bounds, 1.0)
            .unwrap();
    });

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
}

#[test]
fn accessibility_dispatch_uses_only_the_current_publication_handler() {
    let (mut app, window, mut windows, bounds) = setup(6);
    let first_calls = Rc::new(Cell::new(0));
    let first_drops = Rc::new(Cell::new(0));
    let second_calls = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "accessibility-listener-root",
            AccessibleButton {
                calls: first_calls.clone(),
                drops: first_drops.clone(),
            },
        )
        .unwrap();
    let first_request =
        current_invoke_request(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(
        windows
            .dispatch_window_accessibility_action(&mut app, window, first_request.clone())
            .unwrap(),
        Some(SemanticsActionOutcome::Handled)
    );
    assert_eq!(first_calls.get(), 1);

    let cached_request =
        current_invoke_request(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(cached_request.tree, first_request.tree);
    assert_eq!(cached_request.target, first_request.target);
    assert_ne!(cached_request.revision, first_request.revision);
    assert_eq!(
        windows
            .dispatch_window_accessibility_action(&mut app, window, cached_request)
            .unwrap(),
        Some(SemanticsActionOutcome::Handled)
    );
    assert_eq!(first_calls.get(), 2);

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "accessibility-listener-root",
            AccessibleButton {
                calls: second_calls.clone(),
                drops: second_drops.clone(),
            },
        )
        .unwrap();
    assert_eq!(first_drops.get(), 1);
    let second_request =
        current_invoke_request(&mut windows, &mut app, window, bounds, &mut services);

    assert!(matches!(
        windows
            .dispatch_window_accessibility_action(&mut app, window, first_request)
            .unwrap(),
        Some(SemanticsActionOutcome::Rejected(
            SemanticsActionRejectReason::StaleTree | SemanticsActionRejectReason::StaleSnapshot
        ))
    ));
    assert_eq!(
        windows
            .dispatch_window_accessibility_action(&mut app, window, second_request)
            .unwrap(),
        Some(SemanticsActionOutcome::Handled)
    );
    assert_eq!(first_calls.get(), 2);
    assert_eq!(second_calls.get(), 1);

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
    assert_eq!(second_drops.get(), 1);
}

#[test]
fn dispatch_panic_fences_runtime_and_resumes_the_primary_payload() {
    let (mut app, window, mut windows, bounds) = setup(5);
    let origin = app.origin();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let calls = Rc::new(Cell::new(0));
    let drops = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "dispatch-panic-root",
            PanickingPointerButton {
                calls: calls.clone(),
                drops: drops.clone(),
            },
        )
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        click_window(&mut windows, &mut app, window, bounds, &mut services);
    }))
    .expect_err("dispatch must resume the original handler panic");
    assert!(panic.downcast_ref::<DispatchPanicMarker>().is_some());
    assert_eq!(calls.get(), 1);
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiWindowExecutionPanicked {
            window: scope,
            publication,
            phase: UiWindowExecutionPhase::Dispatch,
        })
    );

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    assert_eq!(drops.get(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
}
