mod support;

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::extension::{
    ContributionMode, Extension, ExtensionId, ExtensionManifest, ExtensionPoint,
    ExtensionPointCardinality, ExtensionPointError, ExtensionPointId, ExtensionRegistrar,
    ExtensionReplacementPolicy, ExtensionScopeTarget, ExtensionVersion, LocalContributionKey,
};
use fret_runtime::resource::{ResourceScopes, ScopeKey};
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::window_publication::WindowPublicationError;
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{AuthoringError, ComponentCx, IntoElement, RenderOnce, View, ViewCx};
use serde::{Deserialize, Serialize};
use slotmap::KeyData;

const POINT_OWNER: LocalContributionKey = LocalContributionKey::from_u128(0x9a01);
const APP_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x9a02);
const WORKSPACE_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x9a03);
const WINDOW_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x9a04);
const POINT_PROVIDER: ExtensionId = ExtensionId::from_u128(0x9a10);
const SECOND_PROVIDER: ExtensionId = ExtensionId::from_u128(0x9a11);
const PANICKING_POINT_OWNER: LocalContributionKey = LocalContributionKey::from_u128(0x9a05);
const PANICKING_APP_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x9a06);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PanelDescriptor {
    label: String,
}

const PANELS: ExtensionPoint<PanelDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x9a20),
    "tests.panels",
    1,
    ResourceScopes::ALL,
    ExtensionPointCardinality::Multiple,
);

const UNKNOWN_PANELS: ExtensionPoint<PanelDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x9aff),
    "tests.unknown-panels",
    1,
    ResourceScopes::ALL,
    ExtensionPointCardinality::Multiple,
);

static PANIC_ON_DECODED_VALUE_DROP: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Serialize, Deserialize)]
struct PanickingPanelDescriptor {
    label: String,
}

impl Drop for PanickingPanelDescriptor {
    fn drop(&mut self) {
        if PANIC_ON_DECODED_VALUE_DROP.load(Ordering::SeqCst) {
            panic!("intentional decoded ExtensionPoint value drop panic");
        }
    }
}

const PANICKING_PANELS: ExtensionPoint<PanickingPanelDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x9a21),
    "tests.panicking-panels",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);

fn platform_window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    )
}

fn attach_window_ui(app: &mut Application) -> WindowUiRuntime {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }.unwrap()
}

fn install_scoped_point_extension(
    app: &mut Application,
    version: u16,
    workspace: ScopeKey,
    window: ScopeKey,
    app_label: &str,
) {
    let manifest = ExtensionManifest::new(
        POINT_PROVIDER,
        "point-provider",
        ExtensionVersion::new(version, 0, 0),
    )
    .replacement_policy(ExtensionReplacementPolicy::Reset);
    let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
    registrar.extension_point(POINT_OWNER, PANELS).unwrap();
    registrar
        .contribute(
            APP_ENTRY,
            ExtensionScopeTarget::App,
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                label: app_label.to_owned(),
            },
        )
        .unwrap();
    registrar
        .contribute(
            WORKSPACE_ENTRY,
            ExtensionScopeTarget::Workspace(workspace),
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                label: "workspace".to_owned(),
            },
        )
        .unwrap();
    registrar
        .contribute(
            WINDOW_ENTRY,
            ExtensionScopeTarget::Window(window),
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                label: "window".to_owned(),
            },
        )
        .unwrap();
    let extension = registrar.finish();
    if version == 0 {
        let _ = app.install_extension(extension).unwrap();
        return;
    }
    let mut transaction = app.begin_replace_extension(extension).unwrap();
    match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Ok(_)) => {}
        Poll::Ready(Err(error)) => panic!("replacement failed: {error:?}"),
        Poll::Pending => panic!("point-only replacement must not wait for async work"),
    }
}

fn uninstall_extension(app: &mut Application, extension: ExtensionId) {
    let mut transaction = app.begin_uninstall_extension(extension).unwrap();
    match app.poll_extension_transaction(&mut transaction) {
        Poll::Ready(Ok(_)) => {}
        Poll::Ready(Err(error)) => panic!("uninstall failed: {error:?}"),
        Poll::Pending => panic!("point-only uninstall must not wait for async work"),
    }
}

struct PointView {
    seen: Rc<RefCell<Vec<String>>>,
}

impl View for PointView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        cx.observe_extension_point(PANELS, |entries| {
            self.seen.replace(
                entries
                    .iter()
                    .map(|entry| entry.value().label.clone())
                    .collect(),
            );
            TextProps::new("panels")
        })
    }
}

struct PointBadge {
    seen: Rc<RefCell<Vec<String>>>,
}

impl RenderOnce for PointBadge {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        cx.observe_extension_point(PANELS, |entries| {
            self.seen.replace(
                entries
                    .iter()
                    .map(|entry| entry.value().label.clone())
                    .collect(),
            );
            TextProps::new("component panels")
        })
    }
}

struct ComponentPointView {
    seen: Rc<RefCell<Vec<String>>>,
}

impl View for ComponentPointView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        PointBadge {
            seen: self.seen.clone(),
        }
    }
}

struct UnknownPointView;

impl View for UnknownPointView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        cx.observe_extension_point(UNKNOWN_PANELS, |_| TextProps::new("unknown"))
    }
}

struct PanickingPointView;

impl View for PanickingPointView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        cx.observe_extension_point(PANICKING_PANELS, |entries| {
            TextProps::new(entries[0].value().label.clone())
        })
    }
}

#[test]
fn view_observation_resolves_nearest_scope_first_and_invalidates_exact_stamp_changes() {
    let mut app = Application::new();
    let workspace_key = ScopeKey::from_u128(0x9a30);
    let window_key = ScopeKey::from_u128(0x9a31);
    let workspace = app
        .create_workspace_scope(workspace_key, "point workspace")
        .unwrap();
    let window_scope = app
        .create_window_scope(window_key, "point window", Some(workspace))
        .unwrap();
    let window = platform_window(0x9a31);
    app.bind_platform_window(window, window_scope).unwrap();
    install_scoped_point_extension(&mut app, 0, workspace_key, window_key, "app-v0");

    let seen = Rc::new(RefCell::new(Vec::new()));
    let view = app.new_entity(PointView { seen: seen.clone() }).unwrap();
    let mut windows = attach_window_ui(&mut app);
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "point-root",
            view.clone(),
        )
        .unwrap();

    assert_eq!(seen.borrow().as_slice(), ["window", "workspace", "app-v0"]);
    app.take_invalidated_view_placements();

    app.reattach_window_scope(window_scope, None).unwrap();
    let attachment_invalidations = app.take_invalidated_view_placements();
    assert_eq!(attachment_invalidations.len(), 1);
    assert_eq!(attachment_invalidations[0].publication_id(), publication);

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "point-root",
            view.clone(),
        )
        .unwrap();
    assert_eq!(seen.borrow().as_slice(), ["window", "app-v0"]);
    app.take_invalidated_view_placements();

    install_scoped_point_extension(&mut app, 1, workspace_key, window_key, "app-v1");
    let graph_invalidations = app.take_invalidated_view_placements();
    assert_eq!(graph_invalidations.len(), 1);

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "point-root",
            view.clone(),
        )
        .unwrap();
    assert_eq!(seen.borrow().as_slice(), ["window", "app-v1"]);

    uninstall_extension(&mut app, POINT_PROVIDER);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
}

#[test]
fn component_observation_uses_the_enclosing_view_placement() {
    let mut app = Application::new();
    let window_key = ScopeKey::from_u128(0x9a40);
    let window_scope = app
        .create_window_scope(window_key, "component point window", None)
        .unwrap();
    let window = platform_window(0x9a40);
    app.bind_platform_window(window, window_scope).unwrap();

    let mut builder = Extension::builder(
        POINT_PROVIDER,
        "component-point-provider",
        ExtensionVersion::new(0, 0, 0),
    )
    .unwrap();
    builder.extension_point(POINT_OWNER, PANELS).unwrap();
    builder
        .contribute_app(
            APP_ENTRY,
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                label: "component-app".to_owned(),
            },
        )
        .unwrap();
    let _ = app.install_extension(builder.finish().unwrap()).unwrap();

    let seen = Rc::new(RefCell::new(Vec::new()));
    let view = app
        .new_entity(ComponentPointView { seen: seen.clone() })
        .unwrap();
    let mut windows = attach_window_ui(&mut app);
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "component-point-root",
            view.clone(),
        )
        .unwrap();
    assert_eq!(seen.borrow().as_slice(), ["component-app"]);

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
}

#[test]
fn observing_a_known_empty_point_invalidates_when_a_provider_appears() {
    let mut app = Application::new();
    let window_key = ScopeKey::from_u128(0x9a50);
    let window_scope = app
        .create_window_scope(window_key, "empty point window", None)
        .unwrap();
    let window = platform_window(0x9a50);
    app.bind_platform_window(window, window_scope).unwrap();

    let mut declaration = Extension::builder(
        POINT_PROVIDER,
        "point-declaration",
        ExtensionVersion::new(0, 0, 0),
    )
    .unwrap();
    declaration.extension_point(POINT_OWNER, PANELS).unwrap();
    let _ = app
        .install_extension(declaration.finish().unwrap())
        .unwrap();

    let seen = Rc::new(RefCell::new(Vec::new()));
    let view = app.new_entity(PointView { seen: seen.clone() }).unwrap();
    let mut windows = attach_window_ui(&mut app);
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "empty-point-root",
            view.clone(),
        )
        .unwrap();
    assert!(seen.borrow().is_empty());
    app.take_invalidated_view_placements();

    let manifest = ExtensionManifest::new(
        SECOND_PROVIDER,
        "second-point-provider",
        ExtensionVersion::new(0, 0, 0),
    )
    .required_dependency(POINT_PROVIDER);
    let mut provider = ExtensionRegistrar::new(manifest).unwrap();
    provider
        .contribute(
            APP_ENTRY,
            ExtensionScopeTarget::App,
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                label: "appeared".to_owned(),
            },
        )
        .unwrap();
    let _ = app.install_extension(provider.finish()).unwrap();
    assert_eq!(app.take_invalidated_view_placements().len(), 1);

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
}

#[test]
fn unknown_points_are_structured_authoring_errors_instead_of_empty_sets() {
    let mut app = Application::new();
    let window_key = ScopeKey::from_u128(0x9a60);
    let window_scope = app
        .create_window_scope(window_key, "unknown point window", None)
        .unwrap();
    let window = platform_window(0x9a60);
    app.bind_platform_window(window, window_scope).unwrap();
    let view = app.new_entity(UnknownPointView).unwrap();
    let mut windows = attach_window_ui(&mut app);

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "unknown-point-root",
            view.clone(),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::WindowPublication(WindowPublicationError::ExtensionPoint(
            ExtensionPointError::Missing { point }
        )) if point == UNKNOWN_PANELS.id()
    ));

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
}

#[test]
fn root_stateless_components_cannot_manufacture_extension_point_observation_identity() {
    let mut app = Application::new();
    let window_key = ScopeKey::from_u128(0x9a70);
    let window_scope = app
        .create_window_scope(window_key, "root component point window", None)
        .unwrap();
    let window = platform_window(0x9a70);
    app.bind_platform_window(window, window_scope).unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut windows = attach_window_ui(&mut app);

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "root-component-point",
            PointBadge { seen },
        )
        .unwrap_err();
    assert!(matches!(error, AuthoringError::ComponentOutsideView));

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn decoded_value_drop_panic_is_isolated_and_enters_provider_recovery() {
    let mut app = Application::new();
    let window_key = ScopeKey::from_u128(0x9a80);
    let window_scope = app
        .create_window_scope(window_key, "panicking point window", None)
        .unwrap();
    let window = platform_window(0x9a80);
    app.bind_platform_window(window, window_scope).unwrap();

    let mut builder = Extension::builder(
        POINT_PROVIDER,
        "panicking-point-provider",
        ExtensionVersion::new(0, 0, 0),
    )
    .unwrap();
    builder
        .extension_point(PANICKING_POINT_OWNER, PANICKING_PANELS)
        .unwrap();
    let contribution = PanickingPanelDescriptor {
        label: "panicking".to_owned(),
    };
    builder
        .contribute_app(
            PANICKING_APP_ENTRY,
            PANICKING_PANELS,
            0,
            ContributionMode::Multiple,
            &contribution,
        )
        .unwrap();
    drop(contribution);
    let _ = app.install_extension(builder.finish().unwrap()).unwrap();

    let view = app.new_entity(PanickingPointView).unwrap();
    let mut windows = attach_window_ui(&mut app);
    PANIC_ON_DECODED_VALUE_DROP.store(true, Ordering::SeqCst);
    let published = catch_unwind(AssertUnwindSafe(|| {
        windows.publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds(),
            "panicking-point-root",
            view.clone(),
        )
    }));
    PANIC_ON_DECODED_VALUE_DROP.store(false, Ordering::SeqCst);

    assert!(published.is_ok());
    assert!(matches!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiFrameCarrierDropPanicked { .. })
    ));

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    drop(view);
}
