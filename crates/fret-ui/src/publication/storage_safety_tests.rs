//! Current-product custody at partial placement candidate failure boundaries.

use super::*;

use std::cell::Cell;
use std::rc::Rc;

use fret_core::{
    MouseButton, Point, PointerEvent, PointerId, PointerType, Px, Scene, Size, TextBlobId, TextWrap,
};
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
use slotmap::KeyData;

use crate::ViewCx;
use crate::action::ActivateReason;
use crate::authoring::{ActionFailure, ActivateOutcome, ElementNode, ParentElement, pressable};
use crate::declarative::frame::ElementInstance;
use crate::element::{ElementKind, Length, PressableProps, StackProps, TextProps};

#[path = "kernel_handoff_tests.rs"]
mod kernel_handoff_tests;

const ROOT_NAME: &str = "partial-storage-safety";
const POINTER: PointerId = PointerId(27);
const COUNTER: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x27_5700_0001),
    "tests.partial-storage-custody",
    ResourceScopes::APP,
);

#[derive(Debug)]
struct Counter {
    value: u32,
    drops: Rc<Cell<usize>>,
}

impl Drop for Counter {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct ButtonView {
    generation: u32,
    activations: u32,
    active_descendant: Option<NodeId>,
    renders: Cell<usize>,
}

impl View for ButtonView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        cx.read_resource(COUNTER, |counter| counter.value)
            .map(|value| {
                let mut props = PressableProps::default();
                props.layout.size.width = Length::Px(Px(160.0));
                props.layout.size.height = Length::Px(Px(40.0));
                props.layout.flex.shrink = 0.0;
                props.a11y.test_id = Some(Arc::from("storage-button"));
                props.a11y.active_descendant = self.active_descendant;
                pressable(props)
                    .on_activate(cx.listener(|view, _reason, cx| {
                        cx.update_resource(COUNTER, |counter| counter.value += 1)
                            .map_err(ActionFailure::from_resource_error)?;
                        view.activations += 1;
                        Ok(ActivateOutcome::none())
                    }))
                    .child(text(format!("generation {}: {value}", self.generation)))
            })
    }
}

struct RootView {
    child: Entity<ButtonView>,
    renders: Cell<usize>,
}

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        ElementNode::new(ElementKind::Stack(StackProps::default()))
            .child(self.child.clone())
            .child(text("preserved resource"))
    }
}

fn text(value: impl Into<Arc<str>>) -> TextProps {
    let mut props = TextProps::new(value);
    props.wrap = TextWrap::None;
    props
}

#[derive(Default)]
pub(super) struct TrackedServices {
    next_blob: u64,
    pub(super) live: HashSet<TextBlobId>,
    pub(super) released: HashSet<TextBlobId>,
    pub(super) panic_after_release: Option<TextBlobId>,
    pub(super) release_calls: usize,
}

impl fret_core::TextService for TrackedServices {
    fn prepare(
        &mut self,
        _input: &fret_core::TextInput,
        _constraints: fret_core::TextConstraints,
    ) -> (TextBlobId, fret_core::TextMetrics) {
        self.next_blob += 1;
        let blob = TextBlobId::from(KeyData::from_ffi(self.next_blob));
        assert!(self.live.insert(blob));
        (
            blob,
            fret_core::TextMetrics {
                size: Size::new(Px(80.0), Px(20.0)),
                baseline: Px(16.0),
            },
        )
    }

    fn release(&mut self, blob: TextBlobId) {
        self.release_calls += 1;
        assert!(self.live.remove(&blob), "a text blob has one cleanup owner");
        assert!(self.released.insert(blob), "a text blob is released once");
        if self.panic_after_release == Some(blob) {
            self.panic_after_release = None;
            panic!("injected resource release completed before panic");
        }
    }
}

impl fret_core::PathService for TrackedServices {
    fn prepare(
        &mut self,
        _commands: &[fret_core::PathCommand],
        _style: fret_core::PathStyle,
        _constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        (
            fret_core::PathId::default(),
            fret_core::PathMetrics::default(),
        )
    }

    fn release(&mut self, _path: fret_core::PathId) {}
}

impl fret_core::SvgService for TrackedServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
        fret_core::SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for TrackedServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        Err(fret_core::MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        false
    }
}

fn prepare_partial<'route, 'draft>(
    current: &WindowUiPublication,
    route: &'route mut CountedViewPlacementAuthoringRoute,
    app: &mut Application,
    draft: &'draft WindowPublicationDraft,
    frame: &mut WindowPublicationFrameScope,
) -> PreparedPartialPlacementWindowUiBuild<'route, 'draft> {
    prepare_partial_storage(current, route, app, draft, frame, false)
}

fn prepare_partial_storage<'route, 'draft>(
    current: &WindowUiPublication,
    route: &'route mut CountedViewPlacementAuthoringRoute,
    app: &mut Application,
    draft: &'draft WindowPublicationDraft,
    frame: &mut WindowPublicationFrameScope,
    physical: bool,
) -> PreparedPartialPlacementWindowUiBuild<'route, 'draft> {
    prepare_partial_storage_measured(current, route, app, draft, frame, physical, None)
}

fn prepare_partial_storage_measured<'route, 'draft>(
    current: &WindowUiPublication,
    route: &'route mut CountedViewPlacementAuthoringRoute,
    app: &mut Application,
    draft: &'draft WindowPublicationDraft,
    frame: &mut WindowPublicationFrameScope,
    physical: bool,
    mut construction: Option<&mut WindowUiConstructionWork>,
) -> PreparedPartialPlacementWindowUiBuild<'route, 'draft> {
    let placement = route.placement_id();
    let binding = current.placement_authoring_seeds[&placement].binding;
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    assert!(!snapshot.covers_complete_window(placement).unwrap());
    let shell = current
        .prepare_preserved_window_ui_shell(
            app,
            draft.id(),
            binding,
            snapshot.source_placement_ids(placement).unwrap(),
            construction.as_deref_mut(),
        )
        .unwrap()
        .expect("the real authored source admits a partial placement shell");
    let attempt = app.begin_view_render(draft, placement).unwrap();
    let patch = crate::authoring::prepare_window_placement_authoring_patch(
        route,
        attempt,
        app,
        current.platform_window,
        current.bounds,
        draft,
        &snapshot,
    )
    .unwrap();
    let candidate = shell
        .compose(app, frame, patch, physical.then_some(current), construction)
        .unwrap();
    assert!(!candidate.preserved.is_empty());
    assert_eq!(candidate.rebuilt, [placement]);
    let product = candidate.build.product.as_ref().unwrap();
    let inventory = if candidate.physical.is_some() {
        product.retained_field_inventory_with_physical_source(current)
    } else {
        product.retained_field_inventory(None)
    };
    assert_eq!(inventory, WindowUiProductInventory::Complete);
    assert_eq!(candidate.physical.is_some(), physical);

    candidate
}

#[derive(Clone, Copy)]
enum CandidateFailure {
    Abort,
    StaleEntity,
    StaleResource,
}

fn assert_partial_failure_preserves_current_custody(failure: CandidateFailure) {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x27_5700_0002), ROOT_NAME, None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    let resource_drops = Rc::new(Cell::new(0));
    let app_scope = app.app_scope();
    app.provide_resource(
        app_scope,
        COUNTER,
        Counter {
            value: 7,
            drops: Rc::clone(&resource_drops),
        },
    )
    .unwrap();
    let child = app
        .new_entity(ButtonView {
            generation: 0,
            activations: 0,
            active_descendant: None,
            renders: Cell::new(0),
        })
        .unwrap();
    let root = app
        .new_entity(RootView {
            child: child.clone(),
            renders: Cell::new(0),
        })
        .unwrap();
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let mut services = TrackedServices::default();
    let source = windows
        .publish_window(
            &mut app,
            &mut services,
            window,
            bounds,
            ROOT_NAME,
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let (
        button_node,
        button_element,
        old_binding,
        button_bounds,
        text_node,
        text_element,
        placement,
    ) = {
        let current = windows.current_product(&app, window).unwrap().unwrap();
        let (node, element) = current
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(record.instance, ElementInstance::Pressable(_))
                    .then_some((node, record.element))
            })
            .unwrap();
        let (text_node, text_element) = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
                .then_some((node, record.element))
        }).unwrap();
        let placement = current
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .unwrap()
            .placement;
        (
            node,
            element,
            current
                .candidate
                .tree
                .activation_handler_for_node(node)
                .unwrap(),
            current.candidate.tree.node_bounds(node).unwrap(),
            text_node,
            text_element,
            placement,
        )
    };
    assert!(button_bounds.size.width.0 > 0.0 && button_bounds.size.height.0 > 0.0);
    let position = Point::new(
        Px(button_bounds.origin.x.0 + button_bounds.size.width.0 / 2.0),
        Px(button_bounds.origin.y.0 + button_bounds.size.height.0 / 2.0),
    );
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        .candidate
        .tree
        .set_focus(Some(button_node));
    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::Pointer(PointerEvent::Down {
                pointer_id: POINTER,
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap();
    // Delay a real pointer-up across candidate failure without adding a host queue substitute.
    let delayed_up = Event::Pointer(PointerEvent::Up {
        pointer_id: POINTER,
        position,
        button: MouseButton::Left,
        modifiers: Default::default(),
        is_click: true,
        click_count: 1,
        pointer_type: PointerType::Mouse,
    });
    let mut before_scene = Scene::default();
    windows
        .paint_window(
            &mut app,
            window,
            &mut services,
            bounds,
            &mut before_scene,
            1.0,
        )
        .unwrap();
    assert!(!before_scene.text_blob_ids().is_empty());
    let before_live = services.live.clone();
    let before_released = services.released.clone();
    let before_prepares = services.next_blob;
    let before_snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
    let before_measure = windows
        .current_product(&app, window)
        .unwrap()
        .unwrap()
        .candidate
        .tree
        .node_text_wrap_none_measure_cache(text_node)
        .unwrap();
    let before_code = app
        .census()
        .count(app.origin(), CodeCarrierKind::CodeRegistry);
    assert_eq!(
        app.census()
            .count(app.origin(), CodeCarrierKind::FrameLocal),
        0
    );
    assert_eq!(
        windows.publications[&source]
            .candidate
            .tree
            .captured_for(POINTER),
        Some(button_node)
    );
    child
        .update(&mut app, |child, _cx| child.generation = 1)
        .unwrap();

    let mut frame = app.begin_window_publication_frame_scope();
    let authority = windows.authority.as_ref().unwrap();
    let draft = app.begin_window_publication(authority, scope).unwrap();
    app.bind_window_publication_frame_scope(authority, &draft, &mut frame)
        .unwrap();
    let target = draft.id();
    // Match production custody: the one reused route is held outside the route map until return.
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let mut candidate = prepare_partial(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
    );
    let candidate_blobs;
    let before_candidate_cleanup_releases;
    {
        let detached = candidate.build.product_mut();
        assert_eq!(detached.candidate.tree.captured_for(POINTER), None);
        // NodeIds are tree-local; resolve the preserved element in this candidate's own index.
        let candidate_text = detached
            .candidate
            .frame
            .instances
            .node_for_element(text_element)
            .unwrap();
        assert_eq!(
            detached
                .candidate
                .tree
                .node_text_wrap_none_measure_cache(candidate_text),
            None
        );
        detached
            .candidate
            .tree
            .set_node_text_wrap_none_measure_cache(
                candidate_text,
                27,
                Size::new(Px(333.0), Px(444.0)),
            );
        detached.candidate.tree.set_focus(None);
        let candidate_button = detached
            .candidate
            .frame
            .instances
            .node_for_element(button_element)
            .unwrap();
        assert!(
            detached
                .candidate
                .tree
                .pending_element_kernel_nodes()
                .any(|node| node == candidate_text)
        );
        // Exercise only the freshly authored subtree's detached resource ownership. Preserved
        // Pending kernels cannot execute before commit, and this does not admit candidate input.
        let mut dispatch_error = None;
        let mut phase = crate::window_phase::WindowUiPhase::published_with_virtual_windows(
            window,
            target,
            &detached.candidate.frame,
            &detached.candidate.virtual_windows,
            &detached.candidate.view_placement_elements,
            &mut detached.element_state,
            &mut dispatch_error,
            None,
        );
        detached.candidate.tree.layout_in_with_pass_kind(
            &mut app,
            &mut services,
            &mut phase,
            candidate_button,
            bounds,
            1.0,
            crate::layout_pass::LayoutPassKind::Final,
            crate::layout::overflow::LayoutOverflowContext::default(),
        );
        let mut candidate_scene = Scene::default();
        detached.candidate.tree.paint_in_phase(
            &mut app,
            &mut services,
            &mut phase,
            candidate_button,
            bounds,
            &mut candidate_scene,
            1.0,
        );
        assert!(dispatch_error.is_none());
        assert!(services.next_blob > before_prepares);
        candidate_blobs = services
            .live
            .difference(&before_live)
            .copied()
            .collect::<HashSet<_>>();
        assert!(!candidate_blobs.is_empty());
        assert!(!candidate_scene.text_blob_ids().is_empty());
        assert!(
            candidate_scene
                .text_blob_ids()
                .iter()
                .all(|blob| candidate_blobs.contains(blob)),
            "candidate paint uses its own prepared resources",
        );
        assert!(before_live.is_subset(&services.live));
        assert!(before_released.is_subset(&services.released));
        assert!(before_live.is_disjoint(&services.released));
        before_candidate_cleanup_releases = services.released.clone();
        detached
            .candidate
            .tree
            .cleanup_subtree(&mut services, detached.root);
    }
    assert_eq!(
        services.live, before_live,
        "candidate cleanup cannot release current text blobs"
    );
    assert_eq!(
        services
            .released
            .difference(&before_candidate_cleanup_releases)
            .copied()
            .collect::<HashSet<_>>(),
        candidate_blobs,
        "candidate cleanup releases exactly its still-live prepared blobs",
    );
    assert!(before_candidate_cleanup_releases.is_subset(&services.released));
    let after_candidate_prepares = services.next_blob;
    let mut recovery_reporters = Vec::new();
    let expected_resource = match failure {
        CandidateFailure::Abort => {
            drop(candidate);
            drop(draft);
            7
        }
        CandidateFailure::StaleEntity | CandidateFailure::StaleResource => {
            let parts = candidate.into_parts();
            let expected_resource = match failure {
                CandidateFailure::StaleEntity => {
                    child
                        .update(&mut app, |child, _cx| child.generation = 2)
                        .unwrap();
                    7
                }
                CandidateFailure::StaleResource => {
                    app.update_resource(app_scope, COUNTER, |counter, _cx| counter.value = 17)
                        .unwrap();
                    17
                }
                CandidateFailure::Abort => unreachable!(),
            };
            let error = publish_partial_placement_patch_into(
                &mut windows.publications,
                &mut recovery_reporters,
                &mut windows.placement_authoring_routes,
                &mut app,
                &mut services,
                authority,
                window,
                source,
                &[placement],
                draft,
                parts,
                None,
            )
            .unwrap_err();
            match failure {
                CandidateFailure::StaleEntity => assert!(matches!(
                    error,
                    AuthoringError::WindowPublication(WindowPublicationError::EntityRevisionChanged {
                        entity, placement: rejected,
                    }) if entity == child.id() && rejected == placement
                )),
                CandidateFailure::StaleResource => assert!(matches!(
                    error,
                    AuthoringError::WindowPublication(WindowPublicationError::ResourceDependencyChanged {
                        placement: rejected,
                    }) if rejected == placement
                )),
                CandidateFailure::Abort => unreachable!(),
            }
            expected_resource
        }
    };
    assert_eq!(route.anchor_publication(), source);
    assert!(
        windows
            .placement_authoring_routes
            .insert(placement, route)
            .is_none()
    );
    frame.finish().unwrap();

    assert!(recovery_reporters.is_empty());
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
    assert_eq!(windows.publications.len(), 1);
    assert!(!windows.publications.contains_key(&target));
    assert_eq!(
        windows.current_snapshot(&app, window).unwrap().unwrap(),
        before_snapshot
    );
    let current = &windows.publications[&source];
    assert_eq!(
        current.candidate.tree.captured_for(POINTER),
        Some(button_node)
    );
    assert_eq!(current.candidate.tree.focus(), Some(button_node));
    assert_eq!(
        current.candidate.tree.node_bounds(button_node),
        Some(button_bounds)
    );
    assert_eq!(
        current
            .candidate
            .tree
            .node_text_wrap_none_measure_cache(text_node),
        Some(before_measure)
    );
    assert!(
        windows
            .placement_authoring_routes
            .values()
            .all(|route| route.anchor_publication() == source)
    );
    assert_eq!(
        current.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    assert_eq!(
        app.census()
            .count(app.origin(), CodeCarrierKind::FrameLocal),
        0
    );
    assert_eq!(
        app.census()
            .count(app.origin(), CodeCarrierKind::CodeRegistry),
        before_code
    );
    assert_eq!(app.restart_reason(), None);
    assert_eq!(resource_drops.get(), 0);
    assert_eq!(
        app.read_resource(app_scope, COUNTER, |counter| counter.value)
            .unwrap(),
        expected_resource
    );

    let mut after_scene = Scene::default();
    windows
        .paint_window(
            &mut app,
            window,
            &mut services,
            bounds,
            &mut after_scene,
            1.0,
        )
        .unwrap();
    assert_eq!(after_scene.text_blob_ids(), before_scene.text_blob_ids());
    assert_eq!(
        services.next_blob, after_candidate_prepares,
        "current kernels retain their prepared text"
    );
    assert_eq!(services.live, before_live);
    windows
        .dispatch_window_event(&mut app, window, &mut services, &delayed_up)
        .unwrap();
    assert_eq!(child.read(&app, |child| child.activations).unwrap(), 1);
    assert_eq!(
        app.read_resource(app_scope, COUNTER, |counter| counter.value)
            .unwrap(),
        expected_resource + 1
    );
    assert_eq!(
        windows.publications[&source]
            .candidate
            .tree
            .captured_for(POINTER),
        None
    );

    // Only the current owner releases the warmed resources, exactly once, before replacement.
    let before_current_cleanup_releases = services.released.clone();
    let current = windows.publications.get_mut(&source).unwrap();
    current
        .candidate
        .tree
        .cleanup_subtree(&mut services, current.root);
    assert!(services.live.is_empty());
    assert_eq!(
        services
            .released
            .difference(&before_current_cleanup_releases)
            .copied()
            .collect::<HashSet<_>>(),
        before_live,
        "current cleanup releases exactly the current warmed blobs",
    );
    assert!(before_current_cleanup_releases.is_subset(&services.released));
    // The caller keeps the strong Entity owner alive through preparation and commit.
    let replacement = windows
        .publish_window(
            &mut app,
            &mut services,
            window,
            bounds,
            ROOT_NAME,
            root.clone(),
        )
        .unwrap();
    assert_ne!(replacement, source);
    let stale = old_binding
        .invoke_activate(&mut app, window, button_element, ActivateReason::Pointer)
        .unwrap_err();
    assert!(
        matches!(stale, WindowPublicationError::StalePublication { publication } if publication == source),
        "the fully retired source rejects before handler lookup: {stale:?}"
    );
    assert_eq!(
        app.window_publication_head(scope).unwrap(),
        Some(replacement)
    );
    assert_eq!(child.read(&app, |child| child.activations).unwrap(), 1);
    assert_eq!(
        app.read_resource(app_scope, COUNTER, |counter| counter.value)
            .unwrap(),
        expected_resource + 1
    );
    assert_eq!(resource_drops.get(), 0);
    assert_eq!(
        windows
            .shutdown(&mut app, &mut services)
            .unwrap()
            .closed_windows(),
        1
    );
    app.remove_resource(app_scope, COUNTER).unwrap();
    assert_eq!(resource_drops.get(), 1);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn discarded_partial_candidate_keeps_current_custody_and_delayed_input() {
    assert_partial_failure_preserves_current_custody(CandidateFailure::Abort);
}

#[test]
fn stale_partial_candidate_restores_current_custody_and_delayed_input() {
    for failure in [
        CandidateFailure::StaleEntity,
        CandidateFailure::StaleResource,
    ] {
        assert_partial_failure_preserves_current_custody(failure);
    }
}
