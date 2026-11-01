use std::cell::Cell;
use std::rc::Rc;

use fret_core::{
    AppWindowId, Color, Event, KeyCode, MaterialDescriptor, MaterialId, MaterialRegistrationError,
    MouseButton, PathCommand, PathConstraints, PathId, PathMetrics, PathStyle, Point, PointerEvent,
    PointerId, PointerType, Px, Rect, SemanticsAction, SemanticsActionOutcome,
    SemanticsActionRejectReason, SemanticsActionRequest, Size, SvgId, TextBlobId, TextConstraints,
    TextInput, TextMetrics,
};
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::resource::ScopeKey;
use fret_runtime::{
    Application, CommandId, Effect, WindowCommandEnabledService,
    WindowPendingCommandDispatchSourceService,
};
use fret_ui::element::{LayoutStyle, Length, SizeStyle};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{
    ActivateOutcome, AuthoringError, ComponentCx, IntoElement, ParentElement, RenderOnce,
};
use fret_ui_primitives::{DialogDismissReason, column, container, dialog, pressable, text};

struct FakeUiServices;

impl fret_core::TextService for FakeUiServices {
    fn prepare(
        &mut self,
        _input: &TextInput,
        _constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        (
            TextBlobId::default(),
            TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: TextBlobId) {}
}

impl fret_core::PathService for FakeUiServices {
    fn prepare(
        &mut self,
        _commands: &[PathCommand],
        _style: PathStyle,
        _constraints: PathConstraints,
    ) -> (PathId, PathMetrics) {
        (PathId::default(), PathMetrics::default())
    }

    fn release(&mut self, _path: PathId) {}
}

impl fret_core::SvgService for FakeUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
        SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for FakeUiServices {
    fn register_material(
        &mut self,
        _desc: MaterialDescriptor,
    ) -> Result<MaterialId, MaterialRegistrationError> {
        Err(MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: MaterialId) -> bool {
        false
    }
}

#[derive(Clone)]
struct NestedDialogHarness {
    parent_open: Rc<Cell<bool>>,
    child_open: Rc<Cell<bool>>,
    parent_dismissals: Rc<Cell<u32>>,
    child_dismissals: Rc<Cell<u32>>,
    underlay_activations: Rc<Cell<u32>>,
    parent_reason: Rc<Cell<Option<DialogDismissReason>>>,
    child_reason: Rc<Cell<Option<DialogDismissReason>>>,
    child_trigger_enabled: bool,
}

impl RenderOnce for NestedDialogHarness {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let parent_open = self.parent_open.get();
        let child_open = self.child_open.get();

        let underlay_activations = Rc::clone(&self.underlay_activations);
        let underlay = cx.listener(move |_reason, _cx| {
            underlay_activations.set(underlay_activations.get() + 1);
            Ok(ActivateOutcome::none())
        });

        let parent_state = Rc::clone(&self.parent_open);
        let parent_dismissals = Rc::clone(&self.parent_dismissals);
        let parent_reason = Rc::clone(&self.parent_reason);
        let dismiss_parent = cx.listener(move |reason: DialogDismissReason, _cx| {
            parent_dismissals.set(parent_dismissals.get() + 1);
            parent_reason.set(Some(reason));
            parent_state.set(false);
            Ok(ActivateOutcome::none())
        });

        let child_state = Rc::clone(&self.child_open);
        let child_dismissals = Rc::clone(&self.child_dismissals);
        let child_reason = Rc::clone(&self.child_reason);
        let dismiss_child = cx.listener(move |reason: DialogDismissReason, _cx| {
            child_dismissals.set(child_dismissals.get() + 1);
            child_reason.set(Some(reason));
            child_state.set(false);
            Ok(ActivateOutcome::none())
        });

        let fill = LayoutStyle {
            size: SizeStyle {
                width: Length::Fill,
                height: Length::Fill,
                ..Default::default()
            },
            ..Default::default()
        };
        let parent_trigger = pressable()
            .layout(fill)
            .test_id("dialog.parent.trigger")
            .on_activate(underlay)
            .child(text("Open parent"));
        let child_trigger = pressable()
            .enabled(self.child_trigger_enabled)
            .test_id("dialog.child.trigger")
            .child(text("Open child"));
        let child_content = column()
            .layout(LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(80.0)),
                    ..Default::default()
                },
                ..Default::default()
            })
            .test_id("dialog.child.content")
            .child(
                pressable()
                    .test_id("dialog.child.action")
                    .child(text("Child action")),
            );
        let child = dialog(
            child_open,
            child_trigger,
            container()
                .fill()
                .background(Color::TRANSPARENT)
                .test_id("dialog.child.backdrop"),
            child_content,
        )
        .on_dismiss(dismiss_child);
        let parent_content = column()
            .layout(LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(240.0)),
                    height: Length::Px(Px(160.0)),
                    ..Default::default()
                },
                ..Default::default()
            })
            .test_id("dialog.parent.content")
            .children((
                pressable()
                    .test_id("dialog.parent.action")
                    .child(text("Parent action")),
                child,
            ));

        dialog(
            parent_open,
            parent_trigger,
            container()
                .fill()
                .background(Color::TRANSPARENT)
                .test_id("dialog.parent.backdrop"),
            parent_content,
        )
        .on_dismiss(dismiss_parent)
    }
}

#[derive(Clone)]
struct DismissRequestHarness {
    command: &'static str,
    focus_self: bool,
}

impl RenderOnce for DismissRequestHarness {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let command = self.command;
        let focus_self = self.focus_self;
        let on_dismiss = cx.listener(move |_reason: DialogDismissReason, _cx| {
            let outcome = ActivateOutcome::dispatch(command);
            Ok(if focus_self {
                outcome.focus_self()
            } else {
                outcome
            })
        });

        dialog(
            true,
            pressable()
                .test_id("dialog.request.trigger")
                .child(text("Open dialog")),
            container()
                .fill()
                .background(Color::TRANSPARENT)
                .test_id("dialog.request.backdrop"),
            column()
                .layout(LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(160.0)),
                        height: Length::Px(Px(96.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .test_id("dialog.request.content")
                .child(text("Dialog content")),
        )
        .on_dismiss(on_dismiss)
    }
}

fn setup() -> (Application, AppWindowId, WindowUiRuntime, Rect) {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x7d14_0001), "dialog publication", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    // SAFETY: this focused mechanism test owns the complete Application/UI lifecycle.
    let windows = unsafe { WindowUiRuntime::attach_unchecked(&mut app) }.unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(400.0), Px(240.0)),
    );
    (app, window, windows, bounds)
}

fn harness(child_trigger_enabled: bool) -> NestedDialogHarness {
    NestedDialogHarness {
        parent_open: Rc::new(Cell::new(true)),
        child_open: Rc::new(Cell::new(true)),
        parent_dismissals: Rc::new(Cell::new(0)),
        child_dismissals: Rc::new(Cell::new(0)),
        underlay_activations: Rc::new(Cell::new(0)),
        parent_reason: Rc::new(Cell::new(None)),
        child_reason: Rc::new(Cell::new(None)),
        child_trigger_enabled,
    }
}

fn publish(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    bounds: Rect,
    harness: &NestedDialogHarness,
) {
    windows
        .publish_window(
            app,
            &mut FakeUiServices,
            window,
            bounds,
            "dialog-root",
            harness.clone(),
        )
        .unwrap();
}

fn dispatch_escape(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    services: &mut FakeUiServices,
) {
    windows
        .dispatch_window_event(
            app,
            window,
            services,
            &Event::KeyDown {
                key: KeyCode::Escape,
                modifiers: Default::default(),
                repeat: false,
            },
        )
        .unwrap();
}

fn click_outside(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    bounds: Rect,
    services: &mut FakeUiServices,
) {
    windows
        .layout_window(app, window, services, bounds, 1.0)
        .unwrap();
    let position = Point::new(Px(390.0), Px(230.0));
    for event in [
        Event::Pointer(PointerEvent::Down {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_id: PointerId(1),
            pointer_type: PointerType::Mouse,
        }),
        Event::Pointer(PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_id: PointerId(1),
            pointer_type: PointerType::Mouse,
        }),
    ] {
        windows
            .dispatch_window_event(app, window, services, &event)
            .unwrap();
    }
}

fn index_of(ids: &[std::sync::Arc<str>], expected: &str) -> usize {
    ids.iter()
        .position(|id| id.as_ref() == expected)
        .unwrap_or_else(|| panic!("missing published test id {expected}"))
}

#[test]
fn dismiss_command_and_unsupported_focus_preflight_before_any_request_is_applied() {
    let (mut app, window, mut windows, bounds) = setup();
    let mut services = FakeUiServices;
    let command = CommandId::from("tests.dialog.dismiss-preflight");

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "dialog-request-root",
            DismissRequestHarness {
                command: "tests.dialog.dismiss-preflight",
                focus_self: true,
            },
        )
        .unwrap();
    app.flush_effects();

    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let error = windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::Pointer(PointerEvent::Down {
                position: Point::new(Px(390.0), Px(230.0)),
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ActionFailed { failure, .. }
            if failure.code() == "activation.focus-unavailable"
    ));
    assert!(
        !app.flush_effects().into_iter().any(|effect| matches!(
            effect,
            Effect::Command {
                window: Some(effect_window),
                command: effect_command,
            } if effect_window == window && effect_command == command
        )),
        "a rejected request batch must not expose a command prefix",
    );
    let source = app.with_global_mut(
        WindowPendingCommandDispatchSourceService::default,
        |service, app| service.consume(window, app.tick_id(), &command),
    );
    assert_eq!(source, None);
    assert_eq!(app.restart_reason(), None);
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn dismiss_disabled_command_is_an_ordinary_action_failure() {
    let (mut app, window, mut windows, bounds) = setup();
    let mut services = FakeUiServices;
    let command = CommandId::from("tests.dialog.disabled-dismiss-command");

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "dialog-request-root",
            DismissRequestHarness {
                command: "tests.dialog.disabled-dismiss-command",
                focus_self: false,
            },
        )
        .unwrap();
    app.with_global_mut(WindowCommandEnabledService::default, |service, _app| {
        service.set_enabled(window, command.clone(), false);
    });
    app.flush_effects();

    let error = windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::Escape,
                modifiers: Default::default(),
                repeat: false,
            },
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ActionFailed { failure, .. }
            if failure.code() == "activation.command-disabled"
    ));
    assert!(
        !app.flush_effects().into_iter().any(|effect| matches!(
            effect,
            Effect::Command {
                window: Some(effect_window),
                command: effect_command,
            } if effect_window == window && effect_command == command
        )),
        "a disabled command must not be emitted",
    );
    let source = app.with_global_mut(
        WindowPendingCommandDispatchSourceService::default,
        |service, app| service.consume(window, app.tick_id(), &command),
    );
    assert_eq!(source, None);
    assert_eq!(app.restart_reason(), None);
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn nested_escape_dismisses_only_the_topmost_dialog_and_restores_each_trigger() {
    let (mut app, window, mut windows, bounds) = setup();
    let origin = app.origin();
    let harness = harness(true);
    let mut services = FakeUiServices;

    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 3);
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(snapshot.children().len(), 1);
    assert_eq!(snapshot.focused_test_id(), Some("dialog.child.action"));
    let ids = snapshot.published_test_ids();
    assert!(index_of(ids, "dialog.parent.backdrop") < index_of(ids, "dialog.parent.content"));
    assert!(index_of(ids, "dialog.parent.content") < index_of(ids, "dialog.child.backdrop"));
    assert!(index_of(ids, "dialog.child.backdrop") < index_of(ids, "dialog.child.content"));

    dispatch_escape(&mut windows, &mut app, window, &mut services);
    assert_eq!(harness.child_dismissals.get(), 1);
    assert_eq!(harness.parent_dismissals.get(), 0);
    assert_eq!(
        harness.child_reason.get(),
        Some(DialogDismissReason::Escape)
    );

    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 2);
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert!(
        !snapshot
            .published_test_ids()
            .iter()
            .any(|id| id.as_ref() == "dialog.child.content")
    );
    assert_eq!(snapshot.focused_test_id(), Some("dialog.child.trigger"));

    dispatch_escape(&mut windows, &mut app, window, &mut services);
    assert_eq!(harness.child_dismissals.get(), 1);
    assert_eq!(harness.parent_dismissals.get(), 1);
    assert_eq!(
        harness.parent_reason.get(),
        Some(DialogDismissReason::Escape)
    );

    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert!(
        !snapshot
            .published_test_ids()
            .iter()
            .any(|id| id.as_ref() == "dialog.parent.content")
    );
    assert_eq!(snapshot.focused_test_id(), Some("dialog.parent.trigger"));
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
}

#[test]
fn outside_press_is_topmost_only_and_the_modal_barrier_blocks_underlay_activation() {
    let (mut app, window, mut windows, bounds) = setup();
    let harness = harness(true);
    let mut services = FakeUiServices;

    publish(&mut windows, &mut app, window, bounds, &harness);
    click_outside(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(harness.child_dismissals.get(), 1);
    assert_eq!(harness.parent_dismissals.get(), 0);
    assert_eq!(
        harness.child_reason.get(),
        Some(DialogDismissReason::OutsidePress)
    );
    assert_eq!(harness.underlay_activations.get(), 0);

    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .focused_test_id(),
        Some("dialog.child.trigger"),
        "outside dismissal must retain the source focus until trigger restoration",
    );
    click_outside(&mut windows, &mut app, window, bounds, &mut services);
    assert_eq!(harness.parent_dismissals.get(), 1);
    assert_eq!(
        harness.parent_reason.get(),
        Some(DialogDismissReason::OutsidePress)
    );
    assert_eq!(harness.underlay_activations.get(), 0);
    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .focused_test_id(),
        Some("dialog.parent.trigger"),
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn closing_a_dialog_with_a_disabled_trigger_falls_back_to_the_active_parent_layer() {
    let (mut app, window, mut windows, bounds) = setup();
    let harness = harness(false);
    let mut services = FakeUiServices;

    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .focused_test_id(),
        Some("dialog.child.action")
    );

    dispatch_escape(&mut windows, &mut app, window, &mut services);
    publish(&mut windows, &mut app, window, bounds, &harness);
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .focused_test_id(),
        Some("dialog.parent.action")
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn nested_dialog_semantics_publish_the_topmost_modal_and_focus_barriers() {
    let (mut app, window, mut windows, bounds) = setup();
    let harness = harness(true);
    let mut services = FakeUiServices;

    publish(&mut windows, &mut app, window, bounds, &harness);
    assert!(
        windows
            .request_window_semantics_snapshot(&app, window)
            .unwrap()
    );
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let publication = windows
        .current_window_semantics_snapshot(&app, window)
        .unwrap()
        .expect("current semantics publication");
    let snapshot = publication.snapshot();
    assert_eq!(snapshot.roots.len(), 5);
    assert!(snapshot.barrier_root.is_some());
    assert_eq!(snapshot.focus_barrier_root, snapshot.barrier_root);
    let barrier = snapshot.barrier_root.unwrap();
    let barrier_root = snapshot
        .roots
        .iter()
        .find(|root| root.root == barrier)
        .expect("the modal barrier is one published semantics root");
    assert!(barrier_root.blocks_underlay_input);
    assert_eq!(barrier_root.z_index, 3);

    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::Tab,
                modifiers: Default::default(),
                repeat: false,
            },
        )
        .unwrap();
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .focused_test_id(),
        Some("dialog.child.action")
    );

    let underlay = snapshot
        .nodes
        .iter()
        .find(|node| node.test_id.as_deref() == Some("dialog.parent.trigger"))
        .expect("the base-layer trigger remains present in the semantics publication");
    let outcome = windows
        .dispatch_window_accessibility_action(
            &mut app,
            window,
            SemanticsActionRequest {
                window,
                tree: publication.tree(),
                revision: publication.revision(),
                target: underlay.id,
                action: SemanticsAction::Invoke,
            },
        )
        .unwrap();
    assert!(matches!(
        outcome,
        Some(SemanticsActionOutcome::Rejected(
            SemanticsActionRejectReason::BarrierRejected
        ))
    ));
    assert_eq!(harness.underlay_activations.get(), 0);
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}
