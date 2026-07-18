use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId, ScopeKey};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{ComponentCx, IntoElement, RenderOnce, View, ViewCx};
use slotmap::KeyData;

#[derive(Debug)]
struct Counter(u32);

const VIEW_REQUIRED: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x8301),
    "tests.view-required",
    ResourceScopes::ALL,
);
const NESTED_REQUIRED: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x8302),
    "tests.nested-required",
    ResourceScopes::ALL,
);
const OPTIONAL: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x8303),
    "tests.optional",
    ResourceScopes::ALL,
);

fn platform_window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn bind_window(app: &mut Application, raw: u64) -> (AppWindowId, ScopeId) {
    let platform = platform_window(raw);
    let scope = app
        .create_window_scope(ScopeKey::from_u128(raw as u128), "resource window", None)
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

struct InnerBadge {
    required_seen: Rc<Cell<u32>>,
}

impl RenderOnce for InnerBadge {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let required = cx
            .read_resource(NESTED_REQUIRED, |counter| counter.0)
            .unwrap();
        self.required_seen.set(required);
        TextProps::new("inner")
    }
}

struct OuterBadge {
    required_seen: Rc<Cell<u32>>,
    optional_seen: Rc<Cell<Option<u32>>>,
}

impl RenderOnce for OuterBadge {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let optional = cx
            .read_optional_resource(OPTIONAL, |counter| counter.0)
            .unwrap();
        self.optional_seen.set(optional);
        InnerBadge {
            required_seen: self.required_seen,
        }
    }
}

struct ResourceView {
    view_required_seen: Rc<Cell<u32>>,
    nested_required_seen: Rc<Cell<u32>>,
    optional_seen: Rc<Cell<Option<u32>>>,
}

impl View for ResourceView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let required = cx
            .read_resource(VIEW_REQUIRED, |counter| counter.0)
            .unwrap();
        self.view_required_seen.set(required);
        OuterBadge {
            required_seen: self.nested_required_seen.clone(),
            optional_seen: self.optional_seen.clone(),
        }
    }
}

#[test]
fn nested_components_aggregate_required_and_optional_reads_into_the_view_attempt() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 0x8303);
    app.provide_resource(scope, VIEW_REQUIRED, Counter(5))
        .unwrap();
    app.provide_resource(scope, NESTED_REQUIRED, Counter(7))
        .unwrap();
    let view_required_seen = Rc::new(Cell::new(0));
    let nested_required_seen = Rc::new(Cell::new(0));
    let optional_seen = Rc::new(Cell::new(None));
    let view = app
        .new_entity(ResourceView {
            view_required_seen: view_required_seen.clone(),
            nested_required_seen: nested_required_seen.clone(),
            optional_seen: optional_seen.clone(),
        })
        .unwrap();
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();

    windows
        .publish_window(&mut app, window, bounds(), "resource-root", view.clone())
        .unwrap();
    assert_eq!(view_required_seen.get(), 5);
    assert_eq!(nested_required_seen.get(), 7);
    assert_eq!(optional_seen.get(), None);

    app.take_invalidated_view_placements();
    app.update_resource(scope, NESTED_REQUIRED, |counter, _| counter.0 = 8)
        .unwrap();
    let nested_invalidations = app.take_invalidated_view_placements();
    assert_eq!(nested_invalidations.len(), 1);
    assert_eq!(nested_invalidations[0].window_scope(), scope);

    app.update_resource(scope, VIEW_REQUIRED, |counter, _| counter.0 = 6)
        .unwrap();
    let view_invalidations = app.take_invalidated_view_placements();
    assert_eq!(view_invalidations.len(), 1);
    assert_eq!(view_invalidations[0].window_scope(), scope);

    app.provide_resource(scope, OPTIONAL, Counter(9)).unwrap();
    let optional_invalidations = app.take_invalidated_view_placements();
    assert_eq!(optional_invalidations.len(), 1);
    assert_eq!(optional_invalidations[0].window_scope(), scope);
    windows.shutdown(&mut app).unwrap();
}

#[test]
fn optional_absence_is_isolated_by_window_scope() {
    let mut app = Application::new();
    let (first_window, first_scope) = bind_window(&mut app, 0x8304);
    let (second_window, second_scope) = bind_window(&mut app, 0x8305);
    app.provide_resource(app.app_scope(), VIEW_REQUIRED, Counter(1))
        .unwrap();
    app.provide_resource(app.app_scope(), NESTED_REQUIRED, Counter(2))
        .unwrap();
    let view = app
        .new_entity(ResourceView {
            view_required_seen: Rc::new(Cell::new(0)),
            nested_required_seen: Rc::new(Cell::new(0)),
            optional_seen: Rc::new(Cell::new(None)),
        })
        .unwrap();
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();

    windows
        .publish_window(
            &mut app,
            first_window,
            bounds(),
            "first-resource-root",
            view.clone(),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            second_window,
            bounds(),
            "second-resource-root",
            view.clone(),
        )
        .unwrap();

    app.take_invalidated_view_placements();
    app.provide_resource(first_scope, OPTIONAL, Counter(3))
        .unwrap();
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), first_scope);
    assert_ne!(invalidated[0].window_scope(), second_scope);
    windows.shutdown(&mut app).unwrap();
}
