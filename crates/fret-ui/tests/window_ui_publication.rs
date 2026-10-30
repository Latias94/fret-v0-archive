mod support;

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::handler::HandlerCategory;
use fret_runtime::resource::{
    Resource, ResourceError, ResourceId, ResourceScopes, ScopeError, ScopeKey, WorkspaceClosePolicy,
};
use fret_runtime::restart::{RuntimeEntryError, RuntimeRestartReason};
use fret_runtime::window_publication::WindowPublicationError;
use fret_runtime::{
    Application, ExtensionActivationError, ExtensionError, ExtensionId, ExtensionManifest,
    ExtensionRegistrar, ExtensionReplacementPolicy, ExtensionRestartReason, ExtensionScopeTarget,
    ExtensionVersion, LocalContributionKey,
};
use fret_runtime::{census::CodeCarrierKind, owner::OwnerState};
use fret_ui::authoring::{Element, ElementLoweringCx, ElementNode, ElementOutput};
use fret_ui::element::{
    AnyElement, ElementKind, StackProps, SvgIconProps, TextInputProps, TextProps,
};
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{
    AuthoringError, ComponentCx, Fragment, GlobalElementId, IntoElement, ParentElement, RenderOnce,
    SvgSource, View, ViewCx,
};
use slotmap::KeyData;

const CLOSE_BLOCKER: Resource<u32> = Resource::transient(
    ResourceId::from_u128(0x8203),
    "tests.window-ui-close-blocker",
    ResourceScopes::WINDOW,
)
.provided_by_extension(CLOSE_BLOCKER_EXTENSION);
const CLOSE_BLOCKER_EXTENSION: ExtensionId = ExtensionId::from_u128(0x8204);
const CLOSE_BLOCKER_CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x8205);
const RESTART_TRIGGER_EXTENSION: ExtensionId = ExtensionId::from_u128(0x820a);
const RESTART_TRIGGER_CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x820b);
const PUBLICATION_RETENTION_EXTENSION: ExtensionId = ExtensionId::from_u128(0x820c);

fn publication_retention_extension(version: u16) -> fret_runtime::Extension {
    ExtensionRegistrar::new(
        ExtensionManifest::new(
            PUBLICATION_RETENTION_EXTENSION,
            "window-ui-publication-retention",
            ExtensionVersion::new(1, version, 0),
        )
        .replacement_policy(ExtensionReplacementPolicy::Reset),
    )
    .unwrap()
    .finish()
}

fn install_close_blocker(app: &mut Application, window: ScopeKey) {
    let manifest = ExtensionManifest::new(
        CLOSE_BLOCKER_EXTENSION,
        "window-ui-close-blocker",
        ExtensionVersion::new(1, 0, 0),
    );
    let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
    registrar
        .provide_resource(
            CLOSE_BLOCKER_CONTRIBUTION,
            ExtensionScopeTarget::Window(window),
            CLOSE_BLOCKER,
            1,
        )
        .unwrap();
    let _ = app.install_extension(registrar.finish()).unwrap();
}

fn trigger_restart(app: &mut Application) -> RuntimeRestartReason {
    let manifest = ExtensionManifest::new(
        RESTART_TRIGGER_EXTENSION,
        "window-ui-restart-trigger",
        ExtensionVersion::new(1, 0, 0),
    );
    let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
    registrar
        .declare_owned_handler(RESTART_TRIGGER_CONTRIBUTION, HandlerCategory::Event)
        .unwrap();
    let mut commit = app.install_extension(registrar.finish()).unwrap();
    let activation = commit.take_activation(RESTART_TRIGGER_EXTENSION).unwrap();
    let result: Result<(), ExtensionActivationError> = app.activate_extension(activation, |_| {
        Err(ExtensionActivationError::Extension(
            ExtensionError::MissingExtension {
                extension: ExtensionId::from_u128(0x820b),
            },
        ))
    });
    assert!(result.is_err());
    app.restart_reason().unwrap()
}

fn setup() -> (Application, AppWindowId, WindowUiRuntime, Rect) {
    let mut app = Application::new();
    let window = AppWindowId::from(KeyData::from_ffi(0x8201));
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x8201), "publication window", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let windows = attach_window_ui(&mut app).unwrap();
    (app, window, windows, bounds)
}

struct Label(&'static str);

impl View for Label {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new(self.0)
    }
}

struct ObservedLabel {
    text: &'static str,
    renders: Rc<Cell<u32>>,
}

impl View for ObservedLabel {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(self.text)
    }
}

struct PanickingView {
    entered: Rc<Cell<bool>>,
}

struct CountingRenderOnceLabel {
    label: &'static str,
    renders: Rc<Cell<u32>>,
}

struct MissingAdvancedRoot;

struct MultipleAdvancedRoots;

struct NestedDuplicateIds;

impl IntoElement for MissingAdvancedRoot {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MissingAdvancedRoot {
    fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, _output: &mut ElementOutput<'_>) {}
}

impl IntoElement for MultipleAdvancedRoots {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MultipleAdvancedRoots {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        output.emit(cx.element(ElementKind::Text(TextProps::new("first")), Vec::new()));
        output.emit(cx.element(ElementKind::Text(TextProps::new("second")), Vec::new()));
    }
}

impl IntoElement for NestedDuplicateIds {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for NestedDuplicateIds {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let duplicate = GlobalElementId(cx.current_id().0.wrapping_add(1));
        let children = vec![
            AnyElement::new(
                duplicate,
                ElementKind::Text(TextProps::new("first")),
                Vec::new(),
            ),
            AnyElement::new(
                duplicate,
                ElementKind::Text(TextProps::new("second")),
                Vec::new(),
            ),
        ];
        output.emit(cx.element(ElementKind::Stack(StackProps::default()), children));
    }
}

impl RenderOnce for CountingRenderOnceLabel {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(self.label)
    }
}

impl View for PanickingView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.entered.set(true);
        panic!("candidate render panic");
        #[allow(unreachable_code)]
        TextProps::new("unreachable")
    }
}

struct DroppingView {
    drops: Rc<Cell<u32>>,
}

impl View for DroppingView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("owned")
    }
}

impl Drop for DroppingView {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct PanickingWindowResource {
    drops: Rc<Cell<u32>>,
}

struct WindowResourceDropProbe {
    drops: Rc<Cell<u32>>,
}

impl Drop for WindowResourceDropProbe {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

impl Drop for PanickingWindowResource {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
        panic!("Window Resource destructor panic");
    }
}

const PANICKING_WINDOW_RESOURCE: Resource<PanickingWindowResource> = Resource::transient(
    ResourceId::from_u128(0x8208),
    "tests.window-ui-panicking-resource",
    ResourceScopes::WINDOW,
);
const WINDOW_RESOURCE_DROP_PROBE: Resource<WindowResourceDropProbe> = Resource::transient(
    ResourceId::from_u128(0x8209),
    "tests.window-ui-resource-drop-probe",
    ResourceScopes::WINDOW,
);

#[test]
fn first_render_panic_retains_window_enrollment_for_recovery_shutdown() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let entered = Rc::new(Cell::new(false));
    let candidate = app
        .new_entity(PanickingView {
            entered: entered.clone(),
        })
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = windows.publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            candidate,
        );
    }));

    assert!(panic.is_err());
    assert!(entered.get());
    assert_eq!(app.window_publication_head(scope).unwrap(), None);
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );

    let status = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    assert_eq!(status.closed_windows(), 1);
    assert_eq!(status.retired_publications(), 0);
    assert!(status.recovery_required());
    assert!(matches!(
        app.scope_kind(scope),
        Err(ScopeError::Stale { .. })
    ));
}

#[test]
fn render_panic_keeps_the_published_snapshot_and_head_unchanged() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let first = app.new_entity(Label("first")).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            first.clone(),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();
    let entered = Rc::new(Cell::new(false));
    let candidate = app
        .new_entity(PanickingView {
            entered: entered.clone(),
        })
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = windows.publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            candidate,
        );
    }));

    assert!(panic.is_err());
    assert!(entered.get());
    assert_eq!(
        app.window_publication_head(scope).unwrap(),
        Some(before.publication_id())
    );
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(matches!(
        windows.current_snapshot(&app, window),
        Err(AuthoringError::WindowPublication(
            WindowPublicationError::Runtime(RuntimeEntryError::RestartPending {
                reason: RuntimeRestartReason::UiPlacementWorkFailed,
            })
        ))
    ));
    let status = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();

    assert_eq!(status.closed_windows(), 1);
    assert_eq!(status.retired_publications(), 1);
    assert!(status.recovery_required());
    assert!(matches!(
        app.scope_kind(scope),
        Err(ScopeError::Stale { .. })
    ));
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn code_free_production_window_product_does_not_block_a_disjoint_extension_replacement() {
    let (mut app, window, mut windows, bounds) = setup();
    let _ = app
        .install_extension(publication_retention_extension(0))
        .unwrap();
    let publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let mut transaction = app
        .begin_replace_extension(publication_retention_extension(1))
        .unwrap();
    assert!(
        app.take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .is_none(),
        "a complete product with no Extension origin is disjoint from the replacement"
    );
    let commit = match app.poll_extension_transaction(&mut transaction) {
        std::task::Poll::Ready(Ok(commit)) => commit,
        std::task::Poll::Ready(Err(rejected)) => {
            panic!("disjoint replacement was rejected: {:?}", rejected.reason())
        }
        std::task::Poll::Pending => panic!("disjoint replacement unexpectedly remained pending"),
    };

    assert_eq!(commit.revision(), revision + 1);
    assert_ne!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_restart_reason(), None);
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
}

#[test]
fn legacy_model_bound_window_product_remains_restart_only_until_model_provenance_closes() {
    let (mut app, window, mut windows, bounds) = setup();
    let _ = app
        .install_extension(publication_retention_extension(0))
        .unwrap();
    let model = app.models_mut().insert(String::from("legacy model"));
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            ElementNode::new(ElementKind::TextInput(TextInputProps::new(model.id()))),
        )
        .unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
        departing: vec![PUBLICATION_RETENTION_EXTENSION],
        product_count: 1,
    };

    let rejected = app
        .begin_replace_extension(publication_retention_extension(1))
        .unwrap_err();

    assert_eq!(
        rejected.reason(),
        &ExtensionError::RestartRequired {
            reason: reason.clone(),
        }
    );
    assert_eq!(app.extension_restart_reason(), Some(reason.clone()));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn static_svg_window_product_remains_restart_only_until_pointer_provenance_closes() {
    let (mut app, window, mut windows, bounds) = setup();
    let _ = app
        .install_extension(publication_retention_extension(0))
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            ElementNode::new(ElementKind::SvgIcon(SvgIconProps::new(SvgSource::Static(
                b"<svg/>",
            )))),
        )
        .unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
        departing: vec![PUBLICATION_RETENTION_EXTENSION],
        product_count: 1,
    };

    let rejected = app
        .begin_replace_extension(publication_retention_extension(1))
        .unwrap_err();

    assert_eq!(
        rejected.reason(),
        &ExtensionError::RestartRequired {
            reason: reason.clone(),
        }
    );
    assert_eq!(app.extension_restart_reason(), Some(reason));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

fn assert_candidate_failure_preserves_current_publication(
    root: impl IntoElement,
    assert_error: impl FnOnce(AuthoringError),
) {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            root,
        )
        .unwrap_err();

    assert_error(error);
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn duplicate_keyed_leaf_is_rejected_before_detached_mount_mutates_state() {
    assert_candidate_failure_preserves_current_publication(
        Fragment::new().keyed_children([
            ("duplicate", TextProps::new("first")),
            ("duplicate", TextProps::new("second")),
        ]),
        |error| {
            assert!(matches!(
                error,
                AuthoringError::DuplicateElementKey {
                    first_index: 0,
                    duplicate_index: 1,
                    ..
                }
            ));
        },
    );
}

#[test]
fn duplicate_keyed_render_once_output_is_rejected_before_detached_mount_mutates_state() {
    let renders = Rc::new(Cell::new(0));
    assert_candidate_failure_preserves_current_publication(
        Fragment::new().keyed_children([
            (
                "duplicate",
                CountingRenderOnceLabel {
                    label: "first",
                    renders: renders.clone(),
                },
            ),
            (
                "duplicate",
                CountingRenderOnceLabel {
                    label: "second",
                    renders: renders.clone(),
                },
            ),
        ]),
        |error| assert!(matches!(error, AuthoringError::DuplicateElementKey { .. })),
    );
    assert_eq!(renders.get(), 0);
}

#[test]
fn nested_duplicate_ids_are_rejected_before_detached_mount_mutates_state() {
    assert_candidate_failure_preserves_current_publication(NestedDuplicateIds, |error| {
        assert!(matches!(error, AuthoringError::DuplicateElementId { .. }));
    });
}

#[test]
fn missing_advanced_output_is_rejected_without_replacing_the_current_publication() {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            MissingAdvancedRoot,
        )
        .unwrap_err();

    assert!(matches!(error, AuthoringError::MissingElementOutput { .. }));
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn multiple_advanced_outputs_are_rejected_without_replacing_the_current_publication() {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            MultipleAdvancedRoots,
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::MultipleElementOutput { .. }
    ));
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn static_batch_stops_lowering_after_the_first_error() {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();
    let first_renders = Rc::new(Cell::new(0_u32));
    let third_renders = Rc::new(Cell::new(0_u32));
    let values = [
        Ok(CountingRenderOnceLabel {
            label: "first",
            renders: first_renders.clone(),
        }),
        Err(AuthoringError::ComponentOutsideView),
        Ok(CountingRenderOnceLabel {
            label: "third",
            renders: third_renders.clone(),
        }),
    ];

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            Fragment::new().children(values),
        )
        .unwrap_err();

    assert!(matches!(error, AuthoringError::ComponentOutsideView));
    assert_eq!(first_renders.get(), 1);
    assert_eq!(third_renders.get(), 0);
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn fallible_child_stops_consuming_later_child_entries() {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();
    let later_renders = Rc::new(Cell::new(0_u32));
    let values = [
        CountingRenderOnceLabel {
            label: "first",
            renders: later_renders.clone(),
        },
        CountingRenderOnceLabel {
            label: "second",
            renders: later_renders.clone(),
        },
        CountingRenderOnceLabel {
            label: "third",
            renders: later_renders.clone(),
        },
    ];

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            Fragment::new()
                .child(Err::<TextProps, _>(AuthoringError::ComponentOutsideView))
                .children(values),
        )
        .unwrap_err();

    assert!(matches!(error, AuthoringError::ComponentOutsideView));
    assert_eq!(later_renders.get(), 0);
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn fallible_keyed_batch_stops_consuming_after_the_first_error() {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();
    let consumed = Rc::new(Cell::new(0_u32));
    let values = {
        let consumed = consumed.clone();
        (0..3).map(move |index| {
            consumed.set(consumed.get() + 1);
            let value = if index == 1 {
                Err(AuthoringError::ComponentOutsideView)
            } else {
                Ok(TextProps::new(format!("item:{index}")))
            };
            (index, value)
        })
    };

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            Fragment::new().keyed_children(values),
        )
        .unwrap_err();

    assert!(matches!(error, AuthoringError::ComponentOutsideView));
    assert_eq!(consumed.get(), 3);
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn a_fallible_sibling_reclaims_an_earlier_candidate_view_placement() {
    let (mut app, window, mut windows, bounds) = setup();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();
    let before = windows.current_snapshot(&app, window).unwrap().unwrap();
    let renders = Rc::new(Cell::new(0_u32));
    let candidate = app
        .new_entity(ObservedLabel {
            text: "candidate",
            renders: renders.clone(),
        })
        .unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            Fragment::new()
                .child(candidate.clone())
                .child(Err::<TextProps, _>(AuthoringError::ComponentOutsideView)),
        )
        .unwrap_err();

    assert!(matches!(error, AuthoringError::ComponentOutsideView));
    assert_eq!(renders.get(), 1);
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap(),
        Some(before)
    );
    candidate
        .update(&mut app, |label, _| label.text = "updated")
        .unwrap();
    assert!(app.take_invalidated_view_placements().is_empty());
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn publish_replaces_the_head_and_retires_the_old_product_before_return() {
    let (mut app, window, mut windows, bounds) = setup();
    let first = app.new_entity(Label("first")).unwrap();
    let first_id = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            first.clone(),
        )
        .unwrap();
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .publication_id(),
        first_id
    );

    let second = app.new_entity(Label("second")).unwrap();
    let second_id = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            second.clone(),
        )
        .unwrap();

    assert_ne!(second_id, first_id);
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .publication_id(),
        second_id
    );
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn a_current_placement_does_not_keep_an_entity_alive() {
    let (mut app, window, mut windows, bounds) = setup();
    let drops = Rc::new(Cell::new(0));
    let entity = app
        .new_entity(DroppingView {
            drops: drops.clone(),
        })
        .unwrap();
    let weak = entity.downgrade();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            entity.clone(),
        )
        .unwrap();
    assert!(weak.upgrade().is_some());

    app.take_invalidated_view_placements();
    drop(entity);

    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 1);
    assert_eq!(app.take_invalidated_view_placements().len(), 1);

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("replacement"),
        )
        .unwrap();
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 1);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn owned_snapshot_survives_subsequent_publish_and_retirement() {
    let (mut app, window, mut windows, bounds) = setup();
    let first = app.new_entity(Label("first")).unwrap();
    let first_id = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            first.clone(),
        )
        .unwrap();
    let first_snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(first_snapshot.publication_id(), first_id);

    let second = app.new_entity(Label("second")).unwrap();
    let second_id = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            second.clone(),
        )
        .unwrap();

    let current = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(current.publication_id(), second_id);
    assert_ne!(first_snapshot.publication_id(), current.publication_id());
    assert_eq!(first_snapshot.children().len(), 1);
    assert_eq!(first_snapshot.child_elements().len(), 1);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn one_application_accepts_only_one_window_ui_authority() {
    let mut app = Application::new();
    let first = attach_window_ui(&mut app).unwrap();

    assert!(matches!(
        attach_window_ui(&mut app),
        Err(AuthoringError::WindowPublication(
            WindowPublicationError::UiAuthorityAlreadyAttached
        ))
    ));

    drop(first);
    assert!(app.user_dispatch_open());
    let mut replacement = attach_window_ui(&mut app).unwrap();
    let status = replacement
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    assert_eq!(status.closed_windows(), 0);
    assert_eq!(status.retired_publications(), 0);
    assert!(!status.recovery_required());
}

#[test]
fn ui_managed_window_must_close_through_window_ui_runtime() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("managed"),
        )
        .unwrap();

    assert!(matches!(
        app.close_window_scope(scope),
        Err(ResourceError::UiManagedWindow { window: managed }) if managed == scope
    ));
    assert!(windows.current_snapshot(&app, window).unwrap().is_some());

    let status = windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
    assert_eq!(status.retired_publications(), 1);
    assert!(!status.recovery_required());
    assert!(matches!(
        app.scope_kind(scope),
        Err(ScopeError::Stale { scope: stale }) if stale == scope
    ));
    assert!(app.user_dispatch_open());
}

#[test]
fn workspace_close_windows_cannot_bypass_the_window_ui_runtime() {
    let mut app = Application::new();
    let workspace = app
        .create_workspace_scope(ScopeKey::from_u128(0x8206), "workspace")
        .unwrap();
    let window_key = ScopeKey::from_u128(0x8207);
    let scope = app
        .create_window_scope(window_key, "managed window", Some(workspace))
        .unwrap();
    let window = AppWindowId::from(KeyData::from_ffi(0x8207));
    app.bind_platform_window(window, scope).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut windows = attach_window_ui(&mut app).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("managed"),
        )
        .unwrap();

    assert!(matches!(
        app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows),
        Err(ResourceError::UiManagedWindow { window: managed }) if managed == scope
    ));
    assert_eq!(app.window_workspace(scope).unwrap(), Some(workspace));
    assert!(windows.current_snapshot(&app, window).unwrap().is_some());

    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        .unwrap();
}

#[test]
fn failed_shutdown_preserves_state_without_partial_close() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let window_key = ScopeKey::from_u128(0x8201);
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("managed"),
        )
        .unwrap();
    install_close_blocker(&mut app, window_key);

    assert!(matches!(
        windows.shutdown(&mut app, &mut support::FakeUiServices),
        Err(AuthoringError::WindowPublication(
            WindowPublicationError::Resource(ResourceError::ExtensionContributions {
                scope: blocked,
            })
        )) if blocked == scope
    ));
    assert!(windows.current_snapshot(&app, window).unwrap().is_some());
    assert!(matches!(
        attach_window_ui(&mut app),
        Err(AuthoringError::WindowPublication(
            WindowPublicationError::UiAuthorityAlreadyAttached
        ))
    ));
}

#[test]
fn shutdown_preflights_every_window_before_closing_any_window() {
    let (mut app, first_window, mut windows, bounds) = setup();
    let first_scope = app.window_scope_for_platform_window(first_window).unwrap();
    let second_window = AppWindowId::from(KeyData::from_ffi(0x8202));
    let second_key = ScopeKey::from_u128(0x8202);
    let second_scope = app
        .create_window_scope(second_key, "second window", None)
        .unwrap();
    app.bind_platform_window(second_window, second_scope)
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds,
            "first",
            TextProps::new("first"),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            second_window,
            bounds,
            "second",
            TextProps::new("second"),
        )
        .unwrap();
    install_close_blocker(&mut app, second_key);

    let error = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::WindowPublication(WindowPublicationError::Resource(
            ResourceError::ExtensionContributions { scope }
        )) if scope == second_scope
    ));
    assert!(
        windows
            .current_snapshot(&app, first_window)
            .unwrap()
            .is_some()
    );
    assert!(
        windows
            .current_snapshot(&app, second_window)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        app.scope_kind(first_scope).unwrap(),
        fret_runtime::resource::ScopeKind::Window
    );
    assert_eq!(
        app.scope_kind(second_scope).unwrap(),
        fret_runtime::resource::ScopeKind::Window
    );
}

#[test]
fn close_window_finishes_ui_and_runtime_cleanup_after_a_resource_destructor_panics() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let drops = Rc::new(Cell::new(0));
    app.provide_resource(
        scope,
        PANICKING_WINDOW_RESOURCE,
        PanickingWindowResource {
            drops: drops.clone(),
        },
    )
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("current"),
        )
        .unwrap();

    let cleanup = catch_unwind(AssertUnwindSafe(|| {
        windows.close_window(&mut app, &mut support::FakeUiServices, window)
    }));

    assert!(cleanup.is_ok(), "close must isolate runtime carrier panics");
    let status = cleanup.unwrap().unwrap();
    assert_eq!(status.retired_publications(), 1);
    assert!(status.recovery_required());
    assert_eq!(drops.get(), 1);
    assert!(matches!(
        app.scope_kind(scope),
        Err(ScopeError::Stale { scope: stale }) if stale == scope
    ));
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiWindowShutdownPanicked { window: scope })
    );
    assert!(!app.user_dispatch_open());

    let shutdown = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
    assert_eq!(shutdown.closed_windows(), 0);
    assert_eq!(shutdown.retired_publications(), 0);
    assert!(shutdown.recovery_required());
}

#[test]
fn shutdown_continues_after_a_window_resource_destructor_panics() {
    let (mut app, first_window, mut windows, bounds) = setup();
    let first_scope = app.window_scope_for_platform_window(first_window).unwrap();
    let second_window = AppWindowId::from(KeyData::from_ffi(0x8202));
    let second_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8202), "second window", None)
        .unwrap();
    app.bind_platform_window(second_window, second_scope)
        .unwrap();
    let panicking_resource_drops = Rc::new(Cell::new(0));
    let second_resource_drops = Rc::new(Cell::new(0));
    app.provide_resource(
        first_scope,
        PANICKING_WINDOW_RESOURCE,
        PanickingWindowResource {
            drops: panicking_resource_drops.clone(),
        },
    )
    .unwrap();
    app.provide_resource(
        second_scope,
        WINDOW_RESOURCE_DROP_PROBE,
        WindowResourceDropProbe {
            drops: second_resource_drops.clone(),
        },
    )
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds,
            "first",
            TextProps::new("first"),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            second_window,
            bounds,
            "second",
            TextProps::new("second"),
        )
        .unwrap();

    let cleanup = catch_unwind(AssertUnwindSafe(|| {
        windows.shutdown(&mut app, &mut support::FakeUiServices)
    }));

    assert!(
        cleanup.is_ok(),
        "shutdown must isolate runtime carrier panics"
    );
    let status = cleanup.unwrap().unwrap();
    assert_eq!(status.closed_windows(), 2);
    assert_eq!(status.retired_publications(), 2);
    assert!(status.recovery_required());
    assert_eq!(panicking_resource_drops.get(), 1);
    assert_eq!(second_resource_drops.get(), 1);
    assert!(matches!(
        app.scope_kind(first_scope),
        Err(ScopeError::Stale { .. })
    ));
    assert!(matches!(
        app.scope_kind(second_scope),
        Err(ScopeError::Stale { .. })
    ));
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiWindowShutdownPanicked {
            window: first_scope,
        })
    );
    assert_eq!(app.census().owner_total(app.owner()), 1);
    assert!(!app.user_dispatch_open());
}

#[test]
fn restart_pending_rejects_normal_window_apis_but_allows_authority_shutdown() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "first",
            TextProps::new("first"),
        )
        .unwrap();
    let first_reason = trigger_restart(&mut app);
    assert_eq!(app.restart_reason(), Some(first_reason.clone()));

    assert!(matches!(
        windows.current_snapshot(&app, window),
        Err(AuthoringError::WindowPublication(WindowPublicationError::Runtime(
            RuntimeEntryError::RestartPending { reason }
        ))) if reason == first_reason
    ));
    assert!(matches!(
        windows.publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "rejected",
            TextProps::new("rejected"),
        ),
        Err(AuthoringError::WindowPublication(WindowPublicationError::Runtime(
            RuntimeEntryError::RestartPending { reason }
        ))) if reason == first_reason
    ));
    assert!(matches!(
        windows.close_window(&mut app, &mut support::FakeUiServices, window),
        Err(AuthoringError::WindowPublication(WindowPublicationError::Runtime(
            RuntimeEntryError::RestartPending { reason }
        ))) if reason == first_reason
    ));
    assert!(matches!(
        app.close_window_scope(scope),
        Err(ResourceError::Runtime(RuntimeEntryError::RestartPending { reason }))
            if reason == first_reason
    ));

    let status = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();

    assert_eq!(status.closed_windows(), 1);
    assert_eq!(status.retired_publications(), 1);
    assert!(matches!(
        app.scope_kind(scope),
        Err(ScopeError::Stale { .. })
    ));
    assert_eq!(app.restart_reason(), Some(first_reason));
}

#[test]
fn shutdown_closes_every_managed_window_and_releases_authority() {
    let (mut app, first_window, mut windows, bounds) = setup();
    let second_window = AppWindowId::from(KeyData::from_ffi(0x8202));
    let second_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8202), "second window", None)
        .unwrap();
    app.bind_platform_window(second_window, second_scope)
        .unwrap();
    let first_scope = app.window_scope_for_platform_window(first_window).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            first_window,
            bounds,
            "first",
            TextProps::new("first"),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            second_window,
            bounds,
            "second",
            TextProps::new("second"),
        )
        .unwrap();

    let status = windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();

    assert_eq!(status.closed_windows(), 2);
    assert_eq!(status.retired_publications(), 2);
    assert!(matches!(
        app.scope_kind(first_scope),
        Err(ScopeError::Stale { .. })
    ));
    assert!(matches!(
        app.scope_kind(second_scope),
        Err(ScopeError::Stale { .. })
    ));
    assert!(app.user_dispatch_open());

    let mut replacement = attach_window_ui(&mut app).unwrap();
    replacement
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn publication_is_a_named_epoch_blocker_until_replaced_and_closed() {
    let (mut app, window, mut windows, bounds) = setup();
    let epoch = app.code_epoch();
    let owner = app.owner();
    let window_scope = app.window_scope_for_platform_window(window).unwrap();
    assert!(app.check_epoch_empty(epoch).is_ok());

    let first = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "first-blocker",
            TextProps::new("first"),
        )
        .unwrap();
    let first_error = app.check_epoch_empty(epoch).unwrap_err();
    let first_blockers = first_error.blockers();
    assert_eq!(first_blockers.len(), 1);
    let first_blocker = &first_blockers[0];
    assert_eq!(first_blocker.owner(), owner);
    assert_eq!(first_blocker.epoch(), epoch);
    assert_eq!(first_blocker.kind(), CodeCarrierKind::ExternalRegistration);
    assert!(first_blocker.label().contains(&format!("{window_scope:?}")));
    assert!(first_blocker.label().contains(&format!("{first:?}")));

    let second = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "second-blocker",
            TextProps::new("second"),
        )
        .unwrap();
    let second_error = app.check_epoch_empty(epoch).unwrap_err();
    let second_blockers = second_error.blockers();
    assert_eq!(second_blockers.len(), 1);
    let second_blocker = &second_blockers[0];
    assert_eq!(second_blocker.owner(), owner);
    assert_eq!(second_blocker.epoch(), epoch);
    assert_eq!(second_blocker.kind(), CodeCarrierKind::ExternalRegistration);
    assert!(
        second_blocker
            .label()
            .contains(&format!("{window_scope:?}"))
    );
    assert!(second_blocker.label().contains(&format!("{second:?}")));
    assert!(!second_blocker.label().contains(&format!("{first:?}")));

    windows
        .close_window(&mut app, &mut support::FakeUiServices, window)
        .unwrap();
    assert!(app.check_epoch_empty(epoch).is_ok());
}

#[test]
fn dropping_a_nonempty_window_ui_runtime_retires_products_and_fails_closed() {
    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let epoch = app.code_epoch();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "root",
            TextProps::new("abandoned"),
        )
        .unwrap();

    drop(windows);

    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiRuntimeAbandoned)
    );
    assert!(!app.user_dispatch_open());
    assert_eq!(app.window_publication_head(scope).unwrap(), None);
    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert!(app.check_epoch_empty(epoch).is_ok());
}
