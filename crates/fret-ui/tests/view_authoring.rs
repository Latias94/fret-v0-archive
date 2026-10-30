mod support;

use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::resource::{ScopeId, ScopeKey};
use fret_runtime::{Application, Entity};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{Fragment, IntoElement, ParentElement, View, ViewCx};
use slotmap::KeyData;

fn platform_window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn bind_window(app: &mut Application, raw: u64) -> (AppWindowId, ScopeId) {
    let platform = platform_window(raw);
    let scope = app
        .create_window_scope(ScopeKey::from_u128(raw as u128), "test window", None)
        .unwrap();
    app.bind_platform_window(platform, scope).unwrap();
    (platform, scope)
}

fn bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    )
}

struct LabelView {
    label: &'static str,
    renders: Rc<Cell<u32>>,
}

impl View for LabelView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(self.label)
    }
}

#[test]
fn one_entity_has_independent_same_window_placements() {
    let mut app = Application::new();
    let (window, window_scope) = bind_window(&mut app, 0x8101);
    let renders = Rc::new(Cell::new(0));
    let view = app
        .new_entity(LabelView {
            label: "shared",
            renders: renders.clone(),
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    assert!(windows.current_snapshot(&app, window).unwrap().is_none());
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "same-window",
            Fragment::new().child(view.clone()).child(view.clone()),
        )
        .unwrap();

    let current = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(current.publication_id(), publication);
    assert_eq!(current.children().len(), 2);
    assert_eq!(renders.get(), 2);

    app.take_invalidated_view_placements();
    view.update(&mut app, |_, _| {}).unwrap();
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 2);
    assert!(
        invalidated
            .iter()
            .all(|entry| entry.window_scope() == window_scope)
    );
    assert_ne!(invalidated[0].placement_id(), invalidated[1].placement_id());
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn one_entity_can_publish_in_two_windows_without_sharing_placement_identity() {
    let mut app = Application::new();
    let (first_window, first_scope) = bind_window(&mut app, 0x8102);
    let (second_window, second_scope) = bind_window(&mut app, 0x8103);
    let view = app
        .new_entity(LabelView {
            label: "shared",
            renders: Rc::new(Cell::new(0)),
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds(),
            "first-window",
            view.clone(),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            second_window,
            bounds(),
            "second-window",
            view.clone(),
        )
        .unwrap();

    app.take_invalidated_view_placements();
    view.update(&mut app, |_, _| {}).unwrap();
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 2);
    assert!(
        invalidated
            .iter()
            .any(|entry| entry.window_scope() == first_scope)
    );
    assert!(
        invalidated
            .iter()
            .any(|entry| entry.window_scope() == second_scope)
    );
    assert_ne!(invalidated[0].placement_id(), invalidated[1].placement_id());
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

struct ParentView {
    child: Entity<LabelView>,
}

impl View for ParentView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.child.clone()
    }
}

#[test]
fn entity_is_direct_child_input_without_an_author_adapter() {
    let mut app = Application::new();
    let (window, _) = bind_window(&mut app, 0x8104);
    let child_renders = Rc::new(Cell::new(0));
    let child = app
        .new_entity(LabelView {
            label: "child",
            renders: child_renders.clone(),
        })
        .unwrap();
    let parent = app.new_entity(ParentView { child }).unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "parent",
            parent.clone(),
        )
        .unwrap();

    assert_eq!(child_renders.get(), 1);
    let current = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(current.children().len(), 1);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}
