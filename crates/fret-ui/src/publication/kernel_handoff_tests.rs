//! Unique kernel and resource custody across the real partial publication boundary.

use super::*;

use crate::declarative::frame::FrameRecordHandle;
use fret_runtime::resource::ScopeId;

#[path = "physical_geometry_tests.rs"]
mod physical_geometry_tests;
#[path = "physical_publication_tests.rs"]
mod physical_publication_tests;

// This only wires the existing concrete fixtures to the real publication/reporter path.
// The root Entity stays strongly owned until its test has finished publication and shutdown.
struct KernelPublicationSource {
    app: Application,
    windows: WindowUiRuntime,
    services: TrackedServices,
    reporters: Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    child: Entity<ButtonView>,
    _root: Entity<RootView>,
    scope: ScopeId,
    source: WindowPublicationId,
}

fn warm_kernel_publication_source(bounds: Rect) -> KernelPublicationSource {
    let mut app = Application::new();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x27_5700_0003), ROOT_NAME, None)
        .unwrap();
    let window = AppWindowId::default();
    app.bind_platform_window(window, scope).unwrap();
    let app_scope = app.app_scope();
    app.provide_resource(
        app_scope,
        COUNTER,
        Counter {
            value: 7,
            drops: Rc::new(Cell::new(0)),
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
    let mut reporters = Vec::new();
    let mut services = TrackedServices::default();
    // A real partial success needs the old cleanup reporter. publish_window() alone passes
    // None here, which is sufficient for precommit failures but forces postcommit recovery.
    let source = publish_window_into(
        &mut windows.publications,
        Some(&mut reporters),
        &mut windows.placement_authoring_routes,
        &mut app,
        &mut services,
        windows.authority.as_ref(),
        window,
        bounds,
        ROOT_NAME,
        None,
        root.clone(),
    )
    .unwrap();
    assert_eq!(reporters.len(), 1);
    assert_eq!(reporters[0].0, source);
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let mut scene = Scene::default();
    windows
        .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
        .unwrap();
    assert!(!scene.text_blob_ids().is_empty());
    KernelPublicationSource {
        app,
        windows,
        services,
        reporters,
        child,
        _root: root,
        scope,
        source,
    }
}

fn paint_preserved_text_blob(
    app: &mut Application,
    windows: &mut WindowUiRuntime,
    services: &mut TrackedServices,
    node: NodeId,
) -> TextBlobId {
    let mut scene = Scene::default();
    with_current_product_phase(
        &mut windows.publications,
        app,
        windows.authority.as_ref().unwrap(),
        AppWindowId::default(),
        UiWindowExecutionPhase::Paint,
        None,
        |tree, app, phase| {
            let bounds = tree.node_bounds(node).unwrap();
            tree.paint_in_phase(app, services, phase, node, bounds, &mut scene, 1.0);
        },
    )
    .unwrap()
    .expect("the preserved Text is painted through its exact current publication");
    let blobs = scene.text_blob_ids();
    assert_eq!(
        blobs.len(),
        1,
        "the isolated Text paint identifies one actual blob"
    );
    blobs[0]
}

fn copy_source_coordinates(sources: &[SharedKernelSource]) -> Vec<SharedKernelSource> {
    sources
        .iter()
        .map(|source| SharedKernelSource {
            node: source.node,
            record: source.record.clone(),
        })
        .collect()
}

fn unrelated_shared_text_handle(current: &WindowUiPublication, node: NodeId) -> FrameRecordHandle {
    // Deliberately copy closed description DTOs in this adversarial test, then use the normal
    // sealer to obtain another real Shared block. No Node, kernel, or production payload is cloned.
    let mut unrelated = WindowFrame::default();
    let mut admitted = HashSet::new();
    for (other, record) in current.candidate.frame.instances.iter() {
        unrelated
            .staging_mut()
            .instances
            .insert(other, (*record).clone());
        if record.supports_shared_description()
            && current
                .candidate
                .view_placement_elements
                .placement_for_element(record.element)
                .is_some()
        {
            admitted.insert(other);
        }
    }
    unrelated
        .staging_mut()
        .instances
        .seal_placement_descriptions(&current.candidate.view_placement_elements, &admitted)
        .unwrap();
    let expected = current.candidate.frame.instances.pin(node).unwrap();
    let foreign = unrelated.instances.pin(node).unwrap();
    assert!(expected.is_shared() && foreign.is_shared());
    assert_eq!(expected.element, foreign.element);
    assert_eq!(
        expected.instance.kernel_kind(),
        foreign.instance.kernel_kind()
    );
    assert!(!expected.same_shared_description(&foreign));
    foreign
}

#[test]
fn partial_commit_moves_the_warm_preserved_kernel_without_reusing_geometry_or_old_input() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        mut reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let (text_node, text_element, button_node, button_element, old_binding, placement, position) = {
        let current = &windows.publications[&source];
        let (text_node, text_element) = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
                .then_some((node, record.element))
        }).unwrap();
        let (button_node, button_element) = current
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(record.instance, ElementInstance::Pressable(_))
                    .then_some((node, record.element))
            })
            .unwrap();
        let button_bounds = current.candidate.tree.node_bounds(button_node).unwrap();
        let placement = current
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .unwrap()
            .placement;
        (
            text_node,
            text_element,
            button_node,
            button_element,
            current
                .candidate
                .tree
                .activation_handler_for_node(button_node)
                .unwrap(),
            placement,
            Point::new(
                Px(button_bounds.origin.x.0 + button_bounds.size.width.0 / 2.0),
                Px(button_bounds.origin.y.0 + button_bounds.size.height.0 / 2.0),
            ),
        )
    };
    let address = windows.publications[&source]
        .candidate
        .tree
        .installed_element_kernel_address(text_node)
        .unwrap();
    let description = windows.publications[&source]
        .candidate
        .frame
        .instances
        .pin(text_node)
        .unwrap();
    assert_ne!(
        windows.publications[&source]
            .candidate
            .tree
            .node_bounds(text_node),
        Some(Rect::default())
    );
    assert!(
        windows.publications[&source]
            .candidate
            .tree
            .node_text_wrap_none_measure_cache(text_node)
            .is_some()
    );
    let blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, text_node);
    assert!(services.live.contains(&blob));
    let retired_blobs = services
        .live
        .iter()
        .copied()
        .filter(|old| *old != blob)
        .collect::<HashSet<_>>();
    assert!(
        !retired_blobs.is_empty(),
        "the dirty source owns text before retirement"
    );
    let down = Event::Pointer(PointerEvent::Down {
        pointer_id: POINTER,
        position,
        button: MouseButton::Left,
        modifiers: Default::default(),
        click_count: 1,
        pointer_type: PointerType::Mouse,
    });
    let delayed_up = Event::Pointer(PointerEvent::Up {
        pointer_id: POINTER,
        position,
        button: MouseButton::Left,
        modifiers: Default::default(),
        is_click: true,
        click_count: 1,
        pointer_type: PointerType::Mouse,
    });
    windows
        .dispatch_window_event(&mut app, window, &mut services, &down)
        .unwrap();
    assert_eq!(
        windows.publications[&source]
            .candidate
            .tree
            .captured_for(POINTER),
        Some(button_node)
    );
    child
        .update(&mut app, |view, _| view.generation = 1)
        .unwrap();

    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let target = draft.id();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let candidate = prepare_partial(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
    );
    let target_text = {
        let detached = candidate.build.product.as_ref().unwrap();
        let node = detached
            .candidate
            .frame
            .instances
            .node_for_element(text_element)
            .unwrap();
        assert!(
            detached
                .candidate
                .tree
                .pending_element_kernel_nodes()
                .any(|pending| pending == node)
        );
        assert_eq!(
            detached
                .candidate
                .tree
                .installed_element_kernel_address(node),
            None
        );
        assert_eq!(
            detached.candidate.tree.node_bounds(node),
            Some(Rect::default())
        );
        assert_eq!(
            detached
                .candidate
                .tree
                .node_text_wrap_none_measure_cache(node),
            None
        );
        assert!(detached.candidate.tree.node_layout_invalidated(node));
        node
    };
    assert_eq!(
        windows.publications[&source]
            .candidate
            .tree
            .installed_element_kernel_address(text_node),
        Some(address)
    );
    assert!(services.live.contains(&blob) && !services.released.contains(&blob));
    let parts = candidate.into_parts();
    let committed = publish_partial_placement_patch_into(
        &mut windows.publications,
        &mut reporters,
        &mut windows.placement_authoring_routes,
        &mut app,
        &mut services,
        windows.authority.as_ref().unwrap(),
        window,
        source,
        &[placement],
        draft,
        parts,
        None,
    )
    .unwrap();
    assert_eq!(committed, target);
    assert_eq!(route.anchor_publication(), target);
    assert!(
        windows
            .placement_authoring_routes
            .insert(placement, route)
            .is_none()
    );
    frame.finish().unwrap();
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert!(!windows.publications.contains_key(&source));
    assert_eq!(reporters.len(), 1);
    assert_eq!(
        reporters[0].0, target,
        "the successful path consumes the exact old reporter"
    );
    assert!(
        retired_blobs.is_disjoint(&services.live),
        "successful retirement releases old dirty text"
    );
    assert!(retired_blobs.is_subset(&services.released));
    {
        let current = &windows.publications[&target];
        assert_eq!(
            current
                .candidate
                .frame
                .instances
                .node_for_element(text_element),
            Some(target_text)
        );
        assert!(
            current
                .candidate
                .frame
                .instances
                .pin(target_text)
                .unwrap()
                .same_shared_description(&description)
        );
        assert_eq!(
            current
                .candidate
                .tree
                .installed_element_kernel_address(target_text),
            Some(address)
        );
        assert_eq!(
            current.candidate.tree.pending_element_kernel_nodes().next(),
            None
        );
        assert_eq!(
            current.candidate.tree.node_bounds(target_text),
            Some(Rect::default())
        );
        assert_eq!(
            current
                .candidate
                .tree
                .node_text_wrap_none_measure_cache(target_text),
            None
        );
        assert!(current.candidate.tree.node_layout_invalidated(target_text));
        assert_eq!(current.candidate.tree.captured_for(POINTER), None);
    }
    assert!(services.live.contains(&blob) && !services.released.contains(&blob));
    let stale = old_binding
        .invoke_activate(&mut app, window, button_element, ActivateReason::Pointer)
        .unwrap_err();
    assert!(
        matches!(stale, WindowPublicationError::StalePublication { publication } if publication == source)
    );

    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let mut scene = Scene::default();
    windows
        .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
        .unwrap();
    let current = &windows.publications[&target];
    assert_ne!(
        current.candidate.tree.node_bounds(target_text),
        Some(Rect::default())
    );
    assert!(!current.candidate.tree.node_layout_invalidated(target_text));
    assert_eq!(
        current
            .candidate
            .tree
            .installed_element_kernel_address(target_text),
        Some(address)
    );
    assert!(scene.text_blob_ids().contains(&blob));
    assert!(services.live.contains(&blob) && !services.released.contains(&blob));
    // Raw events have no publication token: current dispatch may accept this event, but it must
    // not revive the retired pointer-down or activate the replacement handler.
    windows
        .dispatch_window_event(&mut app, window, &mut services, &delayed_up)
        .unwrap();
    assert_eq!(child.read(&app, |view| view.activations).unwrap(), 0);
    assert_eq!(
        app.read_resource(app.app_scope(), COUNTER, |counter| counter.value)
            .unwrap(),
        7
    );
    windows
        .dispatch_window_event(&mut app, window, &mut services, &down)
        .unwrap();
    windows
        .dispatch_window_event(&mut app, window, &mut services, &delayed_up)
        .unwrap();
    assert_eq!(child.read(&app, |view| view.activations).unwrap(), 1);
    assert_eq!(
        app.read_resource(app.app_scope(), COUNTER, |counter| counter.value)
            .unwrap(),
        8
    );
    let current = windows.publications.get_mut(&target).unwrap();
    current
        .candidate
        .tree
        .cleanup_subtree(&mut services, current.root);
    assert!(services.released.contains(&blob) && !services.live.contains(&blob));
    let released = services.released.clone();
    current
        .candidate
        .tree
        .cleanup_subtree(&mut services, current.root);
    assert_eq!(
        services.released, released,
        "the transferred resource has one final cleanup owner"
    );
    assert_eq!(
        windows
            .shutdown(&mut app, &mut services)
            .unwrap()
            .closed_windows(),
        1
    );
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn partial_handoff_rejects_forged_identity_occurrence_duplicates_and_missing_pending() {
    #[derive(Clone, Copy, Debug)]
    enum RejectedPlan {
        SharedIdentity,
        Occurrence,
        Duplicate,
        MissingPending,
    }

    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        reporters: _reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let (text_node, text_element, placement, owner_placement) = {
        let current = &windows.publications[&source];
        let (node, element) = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
                .then_some((node, record.element))
        }).unwrap();
        (
            node,
            element,
            current
                .placements
                .values()
                .find(|binding| binding.entity == child.id())
                .unwrap()
                .placement,
            current
                .candidate
                .view_placement_elements
                .placement_for_element(element)
                .unwrap(),
        )
    };
    let address = windows.publications[&source]
        .candidate
        .tree
        .installed_element_kernel_address(text_node)
        .unwrap();
    let blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, text_node);
    let before_live = services.live.clone();
    let before_released = services.released.clone();
    let foreign = unrelated_shared_text_handle(&windows.publications[&source], text_node);
    child
        .update(&mut app, |view, _| view.generation = 1)
        .unwrap();
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let target = draft.id();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let candidate = prepare_partial(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
    );
    let detached = candidate.build.product.as_ref().unwrap();
    let target_text = detached
        .candidate
        .frame
        .instances
        .node_for_element(text_element)
        .unwrap();
    assert_eq!(
        detached
            .candidate
            .tree
            .installed_element_kernel_address(target_text),
        None
    );
    let preserved = candidate.preserved.iter().copied().collect::<HashSet<_>>();
    assert!(preserved.contains(&owner_placement));
    assert!(
        candidate
            .kernel_sources
            .iter()
            .any(|source| source.node == text_node)
    );
    // Prove this exact real candidate is eligible before changing only its authority input.
    drop(
        PreparedSharedKernelHandoff::prepare(
            &windows.publications[&source],
            detached,
            copy_source_coordinates(&candidate.kernel_sources),
            &preserved,
        )
        .unwrap(),
    );
    for case in [
        RejectedPlan::SharedIdentity,
        RejectedPlan::Occurrence,
        RejectedPlan::Duplicate,
        RejectedPlan::MissingPending,
    ] {
        let mut sources = copy_source_coordinates(&candidate.kernel_sources);
        let mut admitted = preserved.clone();
        match case {
            RejectedPlan::SharedIdentity => {
                sources
                    .iter_mut()
                    .find(|source| source.node == text_node)
                    .unwrap()
                    .record = foreign.clone();
            }
            RejectedPlan::Occurrence => {
                assert!(admitted.remove(&owner_placement));
            }
            RejectedPlan::Duplicate => {
                sources.push(SharedKernelSource {
                    node: text_node,
                    record: windows.publications[&source]
                        .candidate
                        .frame
                        .instances
                        .pin(text_node)
                        .unwrap(),
                });
            }
            RejectedPlan::MissingPending => {
                sources.retain(|source| source.node != text_node);
            }
        }
        let error = PreparedSharedKernelHandoff::prepare(
            &windows.publications[&source],
            detached,
            sources,
            &admitted,
        )
        .err()
        .expect("a forged or incomplete handoff plan must be rejected");
        assert!(
            matches!(error,
                AuthoringError::WindowPublication(WindowPublicationError::PlacementPlanMismatch { publication })
                    if publication == target
            ),
            "{case:?}: {error:?}"
        );
        assert_eq!(
            windows.publications[&source]
                .candidate
                .tree
                .installed_element_kernel_address(text_node),
            Some(address),
            "{case:?}"
        );
        assert_eq!(
            detached
                .candidate
                .tree
                .installed_element_kernel_address(target_text),
            None,
            "{case:?}"
        );
        assert_eq!(services.live, before_live, "{case:?}");
        assert_eq!(services.released, before_released, "{case:?}");
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(source),
            "{case:?}"
        );
    }
    drop(candidate);
    drop(draft);
    assert_eq!(route.anchor_publication(), source);
    assert!(
        windows
            .placement_authoring_routes
            .insert(placement, route)
            .is_none()
    );
    frame.finish().unwrap();
    assert!(services.live.contains(&blob) && !services.released.contains(&blob));
    assert_eq!(
        windows.publications[&source]
            .candidate
            .tree
            .installed_element_kernel_address(text_node),
        Some(address)
    );
    let current = windows.publications.get_mut(&source).unwrap();
    current
        .candidate
        .tree
        .cleanup_subtree(&mut services, current.root);
    assert!(services.live.is_empty());
    assert_eq!(
        windows
            .shutdown(&mut app, &mut services)
            .unwrap()
            .closed_windows(),
        1
    );
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn postcommit_rejected_kernel_handoff_fences_the_pending_current_before_execution() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        mut reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    child
        .update(&mut app, |child, _| child.generation = 1)
        .unwrap();
    let placement = windows.publications[&source]
        .placements
        .values()
        .find(|binding| binding.entity == child.id())
        .unwrap()
        .placement;
    let before_live = services.live.clone();
    let before_released = services.released.clone();
    let before_prepares = services.next_blob;
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let target = draft.id();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let candidate = prepare_partial(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
    );
    assert!(!candidate.kernel_sources.is_empty());
    let injection = crate::publication::kernel_handoff::reject_kernel_handoff_for_test();
    let parts = candidate.into_parts();
    let error = publish_partial_placement_patch_into(
        &mut windows.publications,
        &mut reporters,
        &mut windows.placement_authoring_routes,
        &mut app,
        &mut services,
        windows.authority.as_ref().unwrap(),
        window,
        source,
        &[placement],
        draft,
        parts,
        None,
    )
    .unwrap_err();
    drop(injection);
    assert!(matches!(error,
        AuthoringError::WindowPublicationRetirementRestartRequired { publication, retired }
            if publication == target && retired == source
    ));
    assert_eq!(route.anchor_publication(), target);
    assert!(
        windows
            .placement_authoring_routes
            .insert(placement, route)
            .is_none()
    );
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert!(!windows.publications.contains_key(&source));
    assert!(
        windows.publications[&target]
            .candidate
            .tree
            .pending_element_kernel_nodes()
            .next()
            .is_some()
    );
    let reason = app
        .restart_reason()
        .expect("a failed postcommit handoff fences execution");
    assert_eq!(
        reason,
        fret_runtime::RuntimeRestartReason::UiPublicationRetirementFailed {
            window: scope,
            publication: source,
        }
    );
    let _settlement = frame.finish();
    assert_eq!(app.restart_reason(), Some(reason.clone()));
    let assert_fenced = |error: AuthoringError| {
        assert!(matches!(error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                fret_runtime::RuntimeEntryError::RestartPending { reason: actual }
            )) if actual == reason
        ));
    };
    let entered = Cell::new(false);
    for phase in [
        UiWindowExecutionPhase::Layout,
        UiWindowExecutionPhase::Paint,
        UiWindowExecutionPhase::Dispatch,
        UiWindowExecutionPhase::PlatformTextInput,
    ] {
        let result = with_current_product_phase(
            &mut windows.publications,
            &mut app,
            windows.authority.as_ref().unwrap(),
            window,
            phase,
            None,
            |_, _, _| entered.set(true),
        );
        assert_fenced(result.unwrap_err());
    }
    assert!(
        !entered.get(),
        "the admission fence precedes the kernel closure"
    );
    assert_fenced(
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap_err(),
    );
    let mut scene = Scene::default();
    assert_fenced(
        windows
            .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
            .unwrap_err(),
    );
    let event = Event::Pointer(PointerEvent::Down {
        pointer_id: POINTER,
        position: bounds.origin,
        button: MouseButton::Left,
        modifiers: Default::default(),
        click_count: 1,
        pointer_type: PointerType::Mouse,
    });
    assert_fenced(
        windows
            .dispatch_window_event(&mut app, window, &mut services, &event)
            .unwrap_err(),
    );
    assert_fenced(
        windows
            .query_window_platform_text_input(
                &mut app,
                window,
                &mut services,
                1.0,
                &fret_runtime::PlatformTextInputQuery::CharacterIndexForPoint {
                    point: bounds.origin,
                },
            )
            .unwrap_err(),
    );
    assert_eq!(services.next_blob, before_prepares);
    assert_eq!(services.live, before_live);
    assert_eq!(services.released, before_released);
    assert!(scene.text_blob_ids().is_empty());
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert_eq!(app.restart_reason(), Some(reason));
    // The production fault path deliberately retains the retired source. This test establishes
    // forward recovery and execution fencing, not complete resource release at final process exit.
}

#[test]
fn completed_resource_release_panic_fences_the_new_head_without_releasing_transferred_text() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        mut reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let (text_node, text_element, placement) = {
        let current = &windows.publications[&source];
        let (node, element) = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
                .then_some((node, record.element))
        }).unwrap();
        (
            node,
            element,
            current
                .placements
                .values()
                .find(|binding| binding.entity == child.id())
                .unwrap()
                .placement,
        )
    };
    let address = windows.publications[&source]
        .candidate
        .tree
        .installed_element_kernel_address(text_node)
        .unwrap();
    let blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, text_node);
    let dirty_blob = *services.live.iter().find(|old| **old != blob).unwrap();
    child
        .update(&mut app, |child, _| child.generation = 1)
        .unwrap();
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let target = draft.id();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let candidate = prepare_partial(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
    );
    let parts = candidate.into_parts();
    services.panic_after_release = Some(dirty_blob);
    let error = publish_partial_placement_patch_into(
        &mut windows.publications,
        &mut reporters,
        &mut windows.placement_authoring_routes,
        &mut app,
        &mut services,
        windows.authority.as_ref().unwrap(),
        window,
        source,
        &[placement],
        draft,
        parts,
        None,
    )
    .unwrap_err();
    assert!(matches!(error,
        AuthoringError::WindowPublicationRetirementRestartRequired { publication, retired }
            if publication == target && retired == source
    ));
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert_eq!(route.anchor_publication(), target);
    assert!(
        windows
            .placement_authoring_routes
            .insert(placement, route)
            .is_none()
    );
    let current = &windows.publications[&target];
    let current_text = current
        .candidate
        .frame
        .instances
        .node_for_element(text_element)
        .unwrap();
    assert_eq!(
        current
            .candidate
            .tree
            .installed_element_kernel_address(current_text),
        Some(address)
    );
    assert!(
        current
            .candidate
            .tree
            .pending_element_kernel_nodes()
            .next()
            .is_none()
    );
    assert!(services.live.contains(&blob) && !services.released.contains(&blob));
    assert!(services.released.contains(&dirty_blob) && !services.live.contains(&dirty_blob));
    let reason = fret_runtime::RuntimeRestartReason::UiPublicationRetirementFailed {
        window: scope,
        publication: source,
    };
    assert_eq!(app.restart_reason(), Some(reason.clone()));
    let calls = services.release_calls;
    let _settlement = frame.finish();
    let error = windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap_err();
    assert!(matches!(error,
        AuthoringError::WindowPublication(WindowPublicationError::Runtime(
            fret_runtime::RuntimeEntryError::RestartPending { reason: actual }
        )) if actual == reason
    ));
    assert_eq!(
        services.release_calls, calls,
        "an ambiguous release is not retried through execution"
    );
    assert!(services.live.contains(&blob));
}

#[test]
fn full_replacement_and_explicit_close_release_their_warm_resources_without_manual_cleanup() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        reporters: _reporters,
        child: _child,
        _root: root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let old_live = services.live.clone();
    assert!(!old_live.is_empty());
    let target = windows
        .publish_window(
            &mut app,
            &mut services,
            window,
            bounds,
            ROOT_NAME,
            root.clone(),
        )
        .unwrap();
    assert_ne!(target, source);
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert!(
        services.live.is_empty(),
        "full replacement releases the complete old product"
    );
    assert!(old_live.is_subset(&services.released));
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    windows
        .paint_window(
            &mut app,
            window,
            &mut services,
            bounds,
            &mut Scene::default(),
            1.0,
        )
        .unwrap();
    assert!(!services.live.is_empty());
    let live_before_close = services.live.clone();
    let status = windows
        .close_window(&mut app, &mut services, window)
        .unwrap();
    assert!(!status.recovery_required());
    assert!(services.live.is_empty());
    assert!(live_before_close.is_subset(&services.released));
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn failed_two_window_shutdown_stays_failed_without_retrying_ambiguous_resource_release() {
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        reporters: _reporters,
        child: _child,
        _root: root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let first_blob = *services.live.iter().next().unwrap();
    let second_window = AppWindowId::from(KeyData::from_ffi(0x27_5700_0004));
    let second_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x27_5700_0004),
            "second cleanup owner",
            None,
        )
        .unwrap();
    app.bind_platform_window(second_window, second_scope)
        .unwrap();
    let second = windows
        .publish_window(
            &mut app,
            &mut services,
            second_window,
            bounds,
            ROOT_NAME,
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, second_window, &mut services, bounds, 1.0)
        .unwrap();
    windows
        .paint_window(
            &mut app,
            second_window,
            &mut services,
            bounds,
            &mut Scene::default(),
            1.0,
        )
        .unwrap();
    assert_eq!(windows.publications.len(), 2);
    services.panic_after_release = Some(first_blob);
    let first = windows.shutdown(&mut app, &mut services).unwrap_err();
    assert!(matches!(first, AuthoringError::WindowPublication(
        WindowPublicationError::UiWindowRetirementFailed { window }
    ) if window == scope));
    assert!(services.released.contains(&first_blob));
    assert_eq!(windows.resource_cleanup_failure, Some((scope, source)));
    assert!(
        windows.publications.contains_key(&second),
        "the unprocessed second owner remains in recovery custody"
    );
    let remaining = windows.publications.keys().copied().collect::<HashSet<_>>();
    let calls = services.release_calls;
    let reason = fret_runtime::RuntimeRestartReason::UiPublicationRetirementFailed {
        window: scope,
        publication: source,
    };
    assert_eq!(app.restart_reason(), Some(reason.clone()));
    let retry = windows.shutdown(&mut app, &mut services).unwrap_err();
    assert!(matches!(retry, AuthoringError::WindowPublication(
        WindowPublicationError::UiWindowRetirementFailed { window }
    ) if window == scope));
    assert_eq!(services.release_calls, calls);
    assert_eq!(
        windows.publications.keys().copied().collect::<HashSet<_>>(),
        remaining
    );
    assert!(
        windows.authority.is_some(),
        "failed shutdown cannot report authority disposal complete"
    );
    assert_eq!(app.restart_reason(), Some(reason));
}

#[test]
fn fixed_physical_publication_keeps_clean_nodes_and_retires_only_displaced_resources() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        mut reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let original = &windows.publications[&source];
    let physical_identities = original
        .candidate
        .frame
        .instances
        .iter()
        .map(|(node, _)| {
            (
                node,
                original
                    .candidate
                    .tree
                    .fixed_physical_storage_identity_for_test(node)
                    .expect("a warmed source owns real Node, child storage and Taffy mappings"),
            )
        })
        .collect::<Vec<_>>();
    let nodes = original
        .candidate
        .frame
        .instances
        .iter()
        .map(|(node, record)| {
            (
                record.element,
                node,
                original
                    .candidate
                    .tree
                    .installed_element_kernel_address(node)
                    .unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let clean_text = original.candidate.frame.instances.iter().find_map(|(node, record)| {
        matches!(&record.instance,ElementInstance::Text(props) if props.text.as_ref()=="preserved resource").then_some(node)
    }).unwrap();
    let clean_blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, clean_text);
    let old_dirty = services
        .live
        .iter()
        .copied()
        .filter(|blob| *blob != clean_blob)
        .collect::<HashSet<_>>();
    let placement = windows.publications[&source]
        .placements
        .values()
        .find(|binding| binding.entity == child.id())
        .unwrap()
        .placement;
    child
        .update(&mut app, |view, _| view.generation += 1)
        .unwrap();
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let mut costs = WindowUiFrameCosts::default();
    let candidate = prepare_partial_storage_measured(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
        true,
        Some(&mut costs.construction),
    );
    let target = draft.id();
    let dirty_nodes = candidate.physical.as_ref().unwrap().source_nodes_for_test();
    assert!(
        candidate
            .build
            .product
            .as_ref()
            .unwrap()
            .candidate
            .physical_pending
    );
    for (_, node, address) in &nodes {
        assert_eq!(
            windows.publications[&source]
                .candidate
                .tree
                .installed_element_kernel_address(*node),
            Some(*address)
        );
    }
    let parts = candidate.into_parts();
    assert_eq!(costs.construction.node_constructions, 3);
    assert_eq!(costs.construction.pending_kernel_constructions, 0);
    assert_eq!(costs.construction.preserved_record_clones, 1);
    let published = publish_partial_placement_patch_into(
        &mut windows.publications,
        &mut reporters,
        &mut windows.placement_authoring_routes,
        &mut app,
        &mut services,
        windows.authority.as_ref().unwrap(),
        window,
        source,
        &[placement],
        draft,
        parts,
        Some(&mut costs),
    )
    .unwrap();
    assert_eq!(published, target);
    assert_eq!(costs.construction.physical_owner_handoffs, 1);
    assert_eq!(costs.construction.physical_reused_nodes, nodes.len() as u64);
    assert_eq!(
        costs.construction.physical_dirty_kernel_replacements,
        dirty_nodes.len() as u64
    );
    windows.placement_authoring_routes.insert(placement, route);
    frame.finish().unwrap();
    let current = &windows.publications[&target];
    assert!(!current.candidate.physical_pending && current.candidate.physical_geometry_pending);
    for &(node, identity) in &physical_identities {
        assert_eq!(
            current
                .candidate
                .tree
                .fixed_physical_storage_identity_for_test(node),
            Some(identity)
        );
    }
    for (element, node, address) in &nodes {
        assert_eq!(
            current.candidate.frame.instances.node_for_element(*element),
            Some(*node)
        );
        if !dirty_nodes.contains(node) {
            assert_eq!(
                current
                    .candidate
                    .tree
                    .installed_element_kernel_address(*node),
                Some(*address)
            );
        }
    }
    assert!(old_dirty.is_subset(&services.released));
    assert!(services.live.contains(&clean_blob));
    assert!(matches!(
        windows.paint_window(
            &mut app,
            window,
            &mut services,
            bounds,
            &mut Scene::default(),
            1.0
        ),
        Err(AuthoringError::PhysicalWindowLayoutPending { .. })
    ));
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    for &(node, identity) in &physical_identities {
        assert_eq!(
            windows.publications[&target]
                .candidate
                .tree
                .fixed_physical_storage_identity_for_test(node),
            Some(identity)
        );
    }
    windows
        .paint_window(
            &mut app,
            window,
            &mut services,
            bounds,
            &mut Scene::default(),
            1.0,
        )
        .unwrap();
    windows.shutdown(&mut app, &mut services).unwrap();
    assert!(services.live.is_empty());
}

#[test]
fn fixed_physical_candidate_abort_keeps_source_physical_custody() {
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let addresses = windows.publications[&source]
        .candidate
        .frame
        .instances
        .iter()
        .map(|(node, _)| {
            (
                node,
                windows.publications[&source]
                    .candidate
                    .tree
                    .installed_element_kernel_address(node),
            )
        })
        .collect::<Vec<_>>();
    let live = services.live.clone();
    let released = services.released.clone();
    let release_calls = services.release_calls;
    let placement = windows.publications[&source]
        .placements
        .values()
        .find(|binding| binding.entity == child.id())
        .unwrap()
        .placement;
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let candidate = prepare_partial_storage(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
        true,
    );
    drop(candidate);
    drop(draft);
    frame.finish().unwrap();
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
    for (node, address) in addresses {
        assert_eq!(
            windows.publications[&source]
                .candidate
                .tree
                .installed_element_kernel_address(node),
            address
        );
    }
    assert_eq!(services.live, live);
    assert_eq!(services.released, released);
    assert_eq!(services.release_calls, release_calls);
    windows.placement_authoring_routes.insert(placement, route);
    windows.shutdown(&mut app, &mut services).unwrap();
    drop(reporters);
}

#[test]
fn physical_publication_uses_the_same_authored_result_when_a_pressable_becomes_owned() {
    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        mut reporters,
        child,
        _root: root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let current = &windows.publications[&source];
    let (source_button, button_element) = current
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(node, record)| {
            matches!(record.instance, ElementInstance::Pressable(_))
                .then_some((node, record.element))
        })
        .unwrap();
    let placement = current
        .placements
        .values()
        .find(|binding| binding.entity == child.id())
        .unwrap()
        .placement;
    let source_address = current
        .candidate
        .tree
        .installed_element_kernel_address(source_button);
    let root_renders = root.read(&app, |view| view.renders.get()).unwrap();
    let child_renders = child.read(&app, |view| view.renders.get()).unwrap();
    let live = services.live.clone();
    let calls = services.release_calls;
    child
        .update(&mut app, |view, _| {
            view.active_descendant = Some(source_button)
        })
        .unwrap();
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let target = draft.id();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let current = &windows.publications[&source];
    let binding = current.placement_authoring_seeds[&placement].binding;
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let mut costs = WindowUiFrameCosts::default();
    let shell = current
        .prepare_preserved_window_ui_shell(
            &app,
            target,
            binding,
            snapshot.source_placement_ids(placement).unwrap(),
            Some(&mut costs.construction),
        )
        .unwrap()
        .unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let patch = crate::authoring::prepare_window_placement_authoring_patch(
        &mut route, attempt, &mut app, window, bounds, &draft, &snapshot,
    )
    .unwrap();
    let candidate = shell
        .compose(
            &app,
            &mut frame,
            patch,
            Some(current),
            Some(&mut costs.construction),
        )
        .expect("a newly Owned Pressable must use the existing detached fallback");
    assert!(candidate.physical.is_none());
    let product = candidate.build.product.as_ref().unwrap();
    let button = product
        .candidate
        .frame
        .instances
        .node_for_element(button_element)
        .unwrap();
    assert!(!product.candidate.frame.instances.is_shared(button));
    assert!(
        matches!(&product.candidate.frame.instances.get(button).unwrap().instance,
        ElementInstance::Pressable(props) if props.a11y.active_descendant == Some(source_button))
    );
    assert_eq!(
        root.read(&app, |view| view.renders.get()).unwrap(),
        root_renders
    );
    assert_eq!(
        child.read(&app, |view| view.renders.get()).unwrap(),
        child_renders + 1
    );
    assert_eq!(services.live, live);
    assert_eq!(services.release_calls, calls);
    assert_eq!(
        windows.publications[&source]
            .candidate
            .tree
            .installed_element_kernel_address(source_button),
        source_address
    );
    assert!(costs.construction.node_constructions > 3);
    assert!(costs.construction.pending_kernel_constructions > 0);
    let parts = candidate.into_parts();
    assert_eq!(
        publish_partial_placement_patch_into(
            &mut windows.publications,
            &mut reporters,
            &mut windows.placement_authoring_routes,
            &mut app,
            &mut services,
            windows.authority.as_ref().unwrap(),
            window,
            source,
            &[placement],
            draft,
            parts,
            Some(&mut costs),
        )
        .unwrap(),
        target
    );
    assert_eq!(costs.construction.physical_owner_handoffs, 0);
    assert_eq!(
        child.read(&app, |view| view.renders.get()).unwrap(),
        child_renders + 1
    );
    assert_eq!(
        root.read(&app, |view| view.renders.get()).unwrap(),
        root_renders
    );
    windows.placement_authoring_routes.insert(placement, route);
    frame.finish().unwrap();
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    windows.shutdown(&mut app, &mut services).unwrap();
    assert!(services.live.is_empty());
}

#[test]
fn physical_publication_rejects_foreign_shared_pins_child_allocations_and_occurrences() {
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        reporters: _reporters,
        child,
        _root,
        scope,
        source,
    } = warm_kernel_publication_source(bounds);
    let current = &windows.publications[&source];
    let clean = current.candidate.frame.instances.iter().find_map(|(node, record)| {
        matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
            .then_some(node)
    }).unwrap();
    let foreign = unrelated_shared_text_handle(current, clean);
    let placement = current
        .placements
        .values()
        .find(|binding| binding.entity == child.id())
        .unwrap()
        .placement;
    let before_live = services.live.clone();
    let before_calls = services.release_calls;
    let mut frame = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    app.bind_window_publication_frame_scope(
        windows.authority.as_ref().unwrap(),
        &draft,
        &mut frame,
    )
    .unwrap();
    let mut route = windows
        .placement_authoring_routes
        .remove(&placement)
        .unwrap();
    let mut candidate = prepare_partial_storage(
        &windows.publications[&source],
        &mut route,
        &mut app,
        &draft,
        &mut frame,
        true,
    );
    let plan = candidate.physical.as_ref().unwrap();
    let product = candidate.build.product.as_mut().unwrap();
    let current = &windows.publications[&source];
    assert!(plan.matches(current, product));
    let expected = product
        .candidate
        .frame
        .staging_mut()
        .instances
        .insert(clean, foreign)
        .unwrap();
    assert_eq!(
        product.retained_field_inventory_with_physical_source(current),
        WindowUiProductInventory::Complete
    );
    assert!(
        !plan.matches(current, product),
        "equal code-free payloads cannot forge the exact Shared block/index"
    );
    product
        .candidate
        .frame
        .staging_mut()
        .instances
        .insert(clean, expected);
    assert!(plan.matches(current, product));
    let root = product.root;
    let children = product.candidate.frame.children.get(root).unwrap();
    let copy: Arc<[NodeId]> = Arc::from(children.to_vec());
    let expected = product
        .candidate
        .frame
        .staging_mut()
        .children
        .insert(root, copy)
        .unwrap();
    assert!(
        !plan.matches(current, product),
        "ordered equality cannot replace the prepared source child allocation"
    );
    product
        .candidate
        .frame
        .staging_mut()
        .children
        .insert(root, expected);
    assert!(plan.matches(current, product));
    let occurrences = std::mem::take(&mut product.candidate.view_placement_elements);
    assert!(
        !plan.matches(current, product),
        "physical reuse needs the complete exact occurrence membership"
    );
    product.candidate.view_placement_elements = occurrences;
    assert!(plan.matches(current, product));
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField)
    );
    drop(candidate);
    drop(draft);
    frame.finish().unwrap();
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
    assert_eq!(services.live, before_live);
    assert_eq!(services.release_calls, before_calls);
    windows.placement_authoring_routes.insert(placement, route);
    windows.shutdown(&mut app, &mut services).unwrap();
    assert!(services.live.is_empty());
}
