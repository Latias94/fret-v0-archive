use std::cell::Cell;
use std::rc::Rc;

use fret_core::{
    AppWindowId, Event, MaterialDescriptor, MaterialId, MaterialRegistrationError, MouseButton,
    PathCommand, PathConstraints, PathId, PathMetrics, PathStyle, Point, PointerEvent, PointerId,
    PointerType, Px, Rect, Size, SvgId, TextBlobId, TextConstraints, TextInput, TextMetrics,
};
use fret_runtime::Application;
use fret_runtime::Effect;
use fret_runtime::resource::ScopeKey;
use fret_ui::element::{GridTrackSizing, LayoutStyle, Length, ScrollAxis, SizeStyle};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{
    ActivateOutcome, ComponentCx, EitherElement, IntoElement, ParentElement, RenderOnce,
};
use fret_ui_primitives::{column, container, grid, pressable, scroll, text};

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

struct WorkspaceShell {
    calls: Rc<Cell<u32>>,
    show_status: bool,
}

impl RenderOnce for WorkspaceShell {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let calls = self.calls;
        let create = cx.listener(move |_reason, action_cx| {
            calls.set(calls.get() + 1);
            action_cx.focus_self();
            Ok(ActivateOutcome::dispatch("workspace.file.new"))
        });
        let button_layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(140.0)),
                height: Length::Px(Px(40.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        let tabs = [1_u64, 2, 3].into_iter().map(|key| {
            (
                key,
                text(format!("tab-{key}")).test_id(format!("tab.{key}")),
            )
        });
        let status = if self.show_status {
            EitherElement::left(text("ready").test_id("workspace.status.ready"))
        } else {
            EitherElement::right(text("busy").test_id("workspace.status.busy"))
        };

        let sidebar = column()
            .fill()
            .gap(Px(8.0))
            .test_id("workspace.sidebar")
            .child(
                pressable()
                    .layout(button_layout)
                    .label("Create file")
                    .test_id("workspace.new-file")
                    .on_activate(create)
                    .child(text("New file")),
            )
            .keyed_children(tabs);
        let editor = scroll(ScrollAxis::Y)
            .fill()
            .test_id("workspace.editor-scroll")
            .child(
                container()
                    .fill()
                    .test_id("workspace.editor")
                    .child(text("Editor")),
            );
        let inspector = column()
            .fill()
            .test_id("workspace.inspector")
            .optional_child(self.show_status.then_some(status))
            .child(text("Inspector"));

        grid(3)
            .tracks([
                GridTrackSizing::Px(Px(180.0)),
                GridTrackSizing::Flex(1.0),
                GridTrackSizing::Px(Px(220.0)),
            ])
            .fill()
            .test_id("workspace.root")
            .children((sidebar, editor, inspector))
    }
}

fn setup() -> (Application, AppWindowId, WindowUiRuntime, Rect) {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x7501), "neutral workspace shell", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    // SAFETY: this focused mechanism test owns the complete Application/UI lifecycle.
    let windows = unsafe { WindowUiRuntime::attach_unchecked(&mut app) }.unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(900.0), Px(600.0)),
    );
    (app, window, windows, bounds)
}

#[test]
fn neutral_workspace_shell_composes_and_dispatches_through_the_vnext_path() {
    let (mut app, window, mut windows, bounds) = setup();
    let calls = Rc::new(Cell::new(0));
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "neutral-workspace",
            WorkspaceShell {
                calls: Rc::clone(&calls),
                show_status: true,
            },
        )
        .unwrap();

    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(snapshot.child_elements().len(), 1);
    for expected in [
        "workspace.root",
        "workspace.sidebar",
        "workspace.new-file",
        "workspace.editor-scroll",
        "workspace.editor",
        "workspace.inspector",
        "workspace.status.ready",
        "tab.1",
        "tab.2",
        "tab.3",
    ] {
        assert!(
            snapshot
                .published_test_ids()
                .iter()
                .any(|test_id| test_id.as_ref() == expected),
            "missing published test id {expected}"
        );
    }

    let inspection = windows
        .current_element_inspection(&app, window)
        .unwrap()
        .unwrap();
    let [workspace] = inspection.roots() else {
        panic!("expected one workspace root");
    };
    let workspace = inspection.node(*workspace).unwrap();
    assert_eq!(workspace.kind(), "Grid");
    let [sidebar, editor, inspector] = workspace.children() else {
        panic!("expected the three workspace columns");
    };
    assert_eq!(inspection.node(*sidebar).unwrap().kind(), "Flex");
    assert_eq!(inspection.node(*editor).unwrap().kind(), "Scroll");
    assert_eq!(inspection.node(*inspector).unwrap().kind(), "Flex");

    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let position = Point::new(Px(24.0), Px(24.0));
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
            .dispatch_window_event(&mut app, window, &mut services, &event)
            .unwrap();
    }
    assert_eq!(calls.get(), 1);
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(snapshot.focused_test_id(), Some("workspace.new-file"));
    let (effects, rejected_effects) = app.take_effects().into_parts();
    assert!(rejected_effects.is_empty());
    let commands: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect.payload() {
            Effect::Command { window, command } => Some((*window, command.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(commands, [(Some(window), "workspace.file.new")]);
    drop(effects);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}
