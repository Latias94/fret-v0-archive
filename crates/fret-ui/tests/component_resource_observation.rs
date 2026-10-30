mod support;

use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId, ScopeKey};
use fret_runtime::window_publication::WindowPublicationError;
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{AuthoringError, ComponentCx, IntoElement, RenderOnce, View, ViewCx};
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
const APP_COMPONENT: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x8310),
    "tests.component-app",
    ResourceScopes::APP,
);
const WORKSPACE_COMPONENT: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x8311),
    "tests.component-workspace",
    ResourceScopes::WORKSPACE,
);
const WINDOW_COMPONENT: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x8312),
    "tests.component-window",
    ResourceScopes::WINDOW,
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
        let required = cx.read_resource(NESTED_REQUIRED, |counter| counter.0)?;
        self.required_seen.set(required);
        Ok(TextProps::new("inner"))
    }
}

struct OuterBadge {
    required_seen: Rc<Cell<u32>>,
    optional_seen: Rc<Cell<Option<u32>>>,
}

fn read_component_scope_matrix(
    cx: &mut ComponentCx<'_>,
) -> Result<(u32, u32, u32), AuthoringError> {
    Ok((
        cx.read_resource(APP_COMPONENT, |counter| counter.0)?,
        cx.read_resource(WORKSPACE_COMPONENT, |counter| counter.0)?,
        cx.read_resource(WINDOW_COMPONENT, |counter| counter.0)?,
    ))
}

struct NestedScopeBadge {
    seen: Rc<Cell<(u32, u32, u32)>>,
}

impl RenderOnce for NestedScopeBadge {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.seen.set(read_component_scope_matrix(cx)?);
        Ok(TextProps::new("nested scopes"))
    }
}

struct DirectScopeBadge {
    direct_seen: Rc<Cell<(u32, u32, u32)>>,
    nested_seen: Rc<Cell<(u32, u32, u32)>>,
}

impl RenderOnce for DirectScopeBadge {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.direct_seen.set(read_component_scope_matrix(cx)?);
        Ok(NestedScopeBadge {
            seen: self.nested_seen,
        })
    }
}

impl RenderOnce for OuterBadge {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let optional = cx.read_optional_resource(OPTIONAL, |counter| counter.0)?;
        self.optional_seen.set(optional);
        Ok(InnerBadge {
            required_seen: self.required_seen,
        })
    }
}

struct ResourceView {
    view_required_seen: Rc<Cell<u32>>,
    nested_required_seen: Rc<Cell<u32>>,
    optional_seen: Rc<Cell<Option<u32>>>,
}

struct ScopedComponentView {
    direct_seen: Rc<Cell<(u32, u32, u32)>>,
    nested_seen: Rc<Cell<(u32, u32, u32)>>,
}

struct FallibleResourceView {
    seen: Rc<Cell<u32>>,
}

impl View for FallibleResourceView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let value = cx.read_resource(VIEW_REQUIRED, |counter| counter.0)?;
        self.seen.set(value);
        Ok(TextProps::new(format!("value:{value}")))
    }
}

impl View for ResourceView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let required = cx.read_resource(VIEW_REQUIRED, |counter| counter.0)?;
        self.view_required_seen.set(required);
        Ok(OuterBadge {
            required_seen: self.nested_required_seen.clone(),
            optional_seen: self.optional_seen.clone(),
        })
    }
}

impl View for ScopedComponentView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        DirectScopeBadge {
            direct_seen: self.direct_seen.clone(),
            nested_seen: self.nested_seen.clone(),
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
    let mut windows = attach_window_ui(&mut app).unwrap();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "resource-root",
            view.clone(),
        )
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
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn direct_and_nested_components_observe_app_workspace_and_window_resources() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace = app
        .create_workspace_scope(ScopeKey::from_u128(0x8310), "component workspace")
        .unwrap();
    let window = platform_window(0x8310);
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x8311),
            "component window",
            Some(workspace),
        )
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    app.provide_resource(app_scope, APP_COMPONENT, Counter(3))
        .unwrap();
    app.provide_resource(workspace, WORKSPACE_COMPONENT, Counter(5))
        .unwrap();
    app.provide_resource(window_scope, WINDOW_COMPONENT, Counter(7))
        .unwrap();

    let direct_seen = Rc::new(Cell::new((0, 0, 0)));
    let nested_seen = Rc::new(Cell::new((0, 0, 0)));
    let view = app
        .new_entity(ScopedComponentView {
            direct_seen: direct_seen.clone(),
            nested_seen: nested_seen.clone(),
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "component-scope-root",
            view.clone(),
        )
        .unwrap();

    assert_eq!(direct_seen.get(), (3, 5, 7));
    assert_eq!(nested_seen.get(), (3, 5, 7));
    app.take_invalidated_view_placements();

    let updates = [
        (app_scope, APP_COMPONENT, 13),
        (workspace, WORKSPACE_COMPONENT, 15),
        (window_scope, WINDOW_COMPONENT, 17),
    ];
    let mut placement = None;
    for (scope, resource, value) in updates {
        app.update_resource(scope, resource, |counter, _| counter.0 = value)
            .unwrap();
        let invalidated = app.take_invalidated_view_placements();
        assert_eq!(invalidated.len(), 1);
        assert_eq!(invalidated[0].window_scope(), window_scope);
        assert_eq!(invalidated[0].publication_id(), publication);
        if let Some(expected) = placement {
            assert_eq!(invalidated[0].placement_id(), expected);
        } else {
            placement = Some(invalidated[0].placement_id());
        }
    }

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
}

#[test]
fn released_placement_and_entity_cannot_revive_resource_dependencies() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 0x8309);
    app.provide_resource(scope, VIEW_REQUIRED, Counter(1))
        .unwrap();
    app.provide_resource(scope, NESTED_REQUIRED, Counter(2))
        .unwrap();
    let view = app
        .new_entity(ResourceView {
            view_required_seen: Rc::new(Cell::new(0)),
            nested_required_seen: Rc::new(Cell::new(0)),
            optional_seen: Rc::new(Cell::new(None)),
        })
        .unwrap();
    let weak = view.downgrade();
    let mut windows = attach_window_ui(&mut app).unwrap();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "released-resource-root",
            view.clone(),
        )
        .unwrap();
    app.take_invalidated_view_placements();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "released-resource-root",
            TextProps::new("replacement"),
        )
        .unwrap();
    app.take_invalidated_view_placements();
    app.update_resource(scope, VIEW_REQUIRED, |counter, _| counter.0 = 3)
        .unwrap();
    assert!(app.take_invalidated_view_placements().is_empty());
    app.provide_resource(scope, OPTIONAL, Counter(5)).unwrap();
    assert!(app.take_invalidated_view_placements().is_empty());

    drop(view);
    assert!(weak.upgrade().is_none());
    app.update_resource(scope, NESTED_REQUIRED, |counter, _| counter.0 = 4)
        .unwrap();
    assert!(app.take_invalidated_view_placements().is_empty());
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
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
    let mut windows = attach_window_ui(&mut app).unwrap();

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds(),
            "first-resource-root",
            view.clone(),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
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
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn fallible_resource_render_uses_question_mark_and_preserves_previous_publication() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 0x8306);
    app.provide_resource(scope, VIEW_REQUIRED, Counter(5))
        .unwrap();
    let seen = Rc::new(Cell::new(0));
    let view = app
        .new_entity(FallibleResourceView { seen: seen.clone() })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    let published = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "fallible-root",
            view.clone(),
        )
        .unwrap();
    assert_eq!(seen.get(), 5);

    app.remove_resource(scope, VIEW_REQUIRED).unwrap();
    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "fallible-root",
            view,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::WindowPublication(WindowPublicationError::Resource(
            fret_runtime::resource::ResourceError::Missing { resource, scope: missing_scope }
        )) if resource == VIEW_REQUIRED.id() && missing_scope == scope
    ));
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .publication_id(),
        published
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn nested_component_resource_failure_preserves_previous_publication() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 0x8307);
    app.provide_resource(scope, VIEW_REQUIRED, Counter(5))
        .unwrap();
    app.provide_resource(scope, NESTED_REQUIRED, Counter(7))
        .unwrap();
    let view = app
        .new_entity(ResourceView {
            view_required_seen: Rc::new(Cell::new(0)),
            nested_required_seen: Rc::new(Cell::new(0)),
            optional_seen: Rc::new(Cell::new(None)),
        })
        .unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();

    let published = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "nested-fallible-root",
            view.clone(),
        )
        .unwrap();
    app.remove_resource(scope, NESTED_REQUIRED).unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "nested-fallible-root",
            view,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::WindowPublication(WindowPublicationError::Resource(
            fret_runtime::resource::ResourceError::Missing { resource, scope: missing_scope }
        )) if resource == NESTED_REQUIRED.id() && missing_scope == scope
    ));
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .publication_id(),
        published
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn failed_first_resource_publication_can_be_retried_explicitly() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 0x8308);
    let seen = Rc::new(Cell::new(0));
    let view = app
        .new_entity(FallibleResourceView { seen: seen.clone() })
        .unwrap();
    let weak = view.downgrade();
    let mut windows = attach_window_ui(&mut app).unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "initial-fallible-root",
            view.clone(),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::WindowPublication(WindowPublicationError::Resource(
            fret_runtime::resource::ResourceError::Missing { resource, scope: missing_scope }
        )) if resource == VIEW_REQUIRED.id() && missing_scope == scope
    ));
    assert!(windows.current_snapshot(&app, window).unwrap().is_none());

    app.provide_resource(scope, VIEW_REQUIRED, Counter(11))
        .unwrap();
    assert!(app.take_invalidated_view_placements().is_empty());
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "initial-fallible-root",
            view.clone(),
        )
        .unwrap();

    assert_eq!(seen.get(), 11);
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .publication_id(),
        publication
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
    assert!(weak.upgrade().is_none());
}
