use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::action::ActivateReason;
use fret_ui::authoring::pressable;
use fret_ui::element::PressableProps;
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{ComponentCx, IntoElement, RenderOnce, View, ViewCx};

struct StatelessButton {
    calls: Rc<Cell<u32>>,
    target: Rc<RefCell<Option<fret_ui::GlobalElementId>>>,
}

impl RenderOnce for StatelessButton {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let calls = self.calls;
        let target = self.target;
        pressable(PressableProps::default()).on_activate(cx.listener(move |reason, action_cx| {
            assert_eq!(reason, ActivateReason::Pointer);
            calls.set(calls.get() + 1);
            *target.borrow_mut() = Some(action_cx.target());
        }))
    }
}

struct ParentView {
    calls: Rc<Cell<u32>>,
    target: Rc<RefCell<Option<fret_ui::GlobalElementId>>>,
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
    let mut app = Application::new();
    let window = AppWindowId::default();
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x3444_6000 + index),
            "stateless listener window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    let windows = WindowUiRuntime::attach(&mut app).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    (app, window, windows, bounds)
}

#[test]
fn root_render_once_listener_invokes_through_the_current_window_publication() {
    let (mut app, window, mut windows, bounds) = setup(1);
    let calls = Rc::new(Cell::new(0));
    let target = Rc::new(RefCell::new(None));

    windows
        .publish_window(
            &mut app,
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

    windows
        .invoke_activate(&mut app, window, element, ActivateReason::Pointer)
        .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(*target.borrow(), Some(element));
}

#[test]
fn render_once_nested_in_a_view_keeps_a_stateless_window_handler() {
    let (mut app, window, mut windows, bounds) = setup(2);
    let calls = Rc::new(Cell::new(0));
    let target = Rc::new(RefCell::new(None));
    let view = app
        .new_entity(ParentView {
            calls: calls.clone(),
            target: target.clone(),
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            window,
            bounds,
            "nested-stateless-listener-root",
            view.clone(),
        )
        .unwrap();
    let snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    let element = snapshot.child_elements()[0].unwrap();

    windows
        .invoke_activate(&mut app, window, element, ActivateReason::Pointer)
        .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(*target.borrow(), Some(element));
}
