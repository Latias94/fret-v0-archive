use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
use fret_runtime::{Application, Entity};
use fret_ui::action::ActivateReason;
use fret_ui::authoring::pressable;
use fret_ui::element::{LayoutStyle, Length, PressableProps, SizeStyle, TextProps};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{IntoElement, ParentElement, View, ViewCx};
use slotmap::KeyData;

mod support;
use support::{FakeUiServices, click_window};

const COUNTER: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_3001),
    "tests.view-listener-counter",
    ResourceScopes::WINDOW,
);

#[derive(Default)]
struct CounterView {
    total: u64,
}

#[derive(Default)]
struct DynamicEntityView {
    child: Option<Entity<u64>>,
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
                cx.update_resource(COUNTER, |value| *value += 1).unwrap();
            }))
            .child(TextProps::new(format!("{current}"))))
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
            }))
            .child(TextProps::new("toggle child")))
    }
}

#[test]
fn view_listener_updates_view_and_window_resource_through_current_publication() {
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
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let mut services = FakeUiServices;

    let publication = windows
        .publish_window(&mut app, window, bounds, "listener-root", view.clone())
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
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let mut services = FakeUiServices;

    windows
        .publish_window(
            &mut app,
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
