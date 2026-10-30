//! Bounded failure and input gates through the real fixed-physical publication transaction.

use super::*;

fn physical_test_bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    )
}

#[test]
fn physical_publication_rejects_stale_dependencies_without_touching_source_custody() {
    for failure in [
        CandidateFailure::StaleEntity,
        CandidateFailure::StaleResource,
    ] {
        let window = AppWindowId::default();
        let bounds = physical_test_bounds();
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
        let app_scope = app.app_scope();
        let resource_drops = app
            .read_resource(app_scope, COUNTER, |counter| Rc::clone(&counter.drops))
            .unwrap();
        let (button, placement) = {
            let current = &windows.publications[&source];
            (
                current
                    .candidate
                    .frame
                    .instances
                    .iter()
                    .find_map(|(node, record)| {
                        matches!(record.instance, ElementInstance::Pressable(_)).then_some(node)
                    })
                    .unwrap(),
                current
                    .placements
                    .values()
                    .find(|binding| binding.entity == child.id())
                    .unwrap()
                    .placement,
            )
        };
        let button_bounds = windows.publications[&source]
            .candidate
            .tree
            .node_bounds(button)
            .unwrap();
        assert!(button_bounds.size.width.0 > 0.0 && button_bounds.size.height.0 > 0.0);
        let position = Point::new(
            Px(button_bounds.origin.x.0 + button_bounds.size.width.0 / 2.0),
            Px(button_bounds.origin.y.0 + button_bounds.size.height.0 / 2.0),
        );
        windows
            .publications
            .get_mut(&source)
            .unwrap()
            .candidate
            .tree
            .set_focus(Some(button));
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
        let before_snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
        // Record physical child buffers and kernel Boxes as well as generational Node identity.
        let snapshot_nodes = |current: &WindowUiPublication| {
            let tree = &current.candidate.tree;
            current
                .candidate
                .frame
                .instances
                .iter()
                .map(|(node, record)| {
                    assert_eq!(
                        current
                            .candidate
                            .frame
                            .instances
                            .node_for_element(record.element),
                        Some(node)
                    );
                    let handle = tree.stable_node_handle_for_node(node).unwrap();
                    assert!(handle.is_current(tree));
                    (
                        record.element,
                        node,
                        handle,
                        tree.children_ref(node).as_ptr(),
                        tree.installed_element_kernel_address(node).unwrap(),
                        tree.node_bounds(node).unwrap(),
                        tree.node_text_wrap_none_measure_cache(node),
                    )
                })
                .collect::<Vec<_>>()
        };
        let nodes = snapshot_nodes(&windows.publications[&source]);
        let tree = &windows.publications[&source].candidate.tree;
        assert_eq!(tree.captured_for(POINTER), Some(button));
        assert_eq!(tree.debug_pointer_gesture_down_count(button), Some(1));
        assert_eq!(tree.focus(), Some(button));
        let before_live = services.live.clone();
        let before_released = services.released.clone();
        let before_calls = services.release_calls;
        let before_prepares = services.next_blob;
        assert!(!before_live.is_empty());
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
        let candidate = prepare_partial_storage(
            &windows.publications[&source],
            &mut route,
            &mut app,
            &draft,
            &mut frame,
            true,
        );
        let product = candidate.build.product.as_ref().unwrap();
        assert!(product.candidate.physical_pending);
        assert!(product.candidate.tree.fixed_physical_scratch_is_cold());
        assert_eq!(services.next_blob, before_prepares);
        assert_eq!(services.release_calls, before_calls);
        assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
        let parts = candidate.into_parts();
        // Only dependency authority changes after preparation; the physical candidate stays cold.
        let (expected_generation, expected_resource) = match failure {
            CandidateFailure::StaleEntity => {
                child
                    .update(&mut app, |view, _| view.generation = 2)
                    .unwrap();
                (2, 7)
            }
            CandidateFailure::StaleResource => {
                app.update_resource(app_scope, COUNTER, |counter, _| counter.value = 17)
                    .unwrap();
                (1, 17)
            }
            CandidateFailure::Abort => unreachable!(),
        };
        assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
        assert_eq!(snapshot_nodes(&windows.publications[&source]), nodes);
        assert_eq!(
            windows.publications[&source]
                .candidate
                .tree
                .captured_for(POINTER),
            Some(button)
        );
        assert_eq!(
            windows.publications[&source].candidate.tree.focus(),
            Some(button)
        );
        assert_eq!(services.live, before_live);
        assert_eq!(services.released, before_released);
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
        assert_eq!(route.anchor_publication(), source);
        assert!(
            windows
                .placement_authoring_routes
                .insert(placement, route)
                .is_none()
        );
        frame.finish().unwrap();
        assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
        assert_eq!(windows.publications.len(), 1);
        assert!(!windows.publications.contains_key(&target));
        assert_eq!(reporters.len(), 1);
        assert_eq!(reporters[0].0, source);
        assert!(
            windows
                .placement_authoring_routes
                .values()
                .all(|route| route.anchor_publication() == source)
        );
        assert_eq!(
            windows.current_snapshot(&app, window).unwrap().unwrap(),
            before_snapshot
        );
        let current = &windows.publications[&source];
        assert!(
            !current.candidate.physical_pending && !current.candidate.physical_geometry_pending
        );
        assert_eq!(snapshot_nodes(current), nodes);
        let tree = &current.candidate.tree;
        assert_eq!(tree.captured_for(POINTER), Some(button));
        assert_eq!(tree.debug_pointer_gesture_down_count(button), Some(1));
        assert_eq!(tree.focus(), Some(button));
        assert_eq!(
            current.retained_field_inventory(None),
            WindowUiProductInventory::Complete
        );
        assert_eq!(services.live, before_live);
        assert_eq!(services.released, before_released);
        assert_eq!(services.release_calls, before_calls);
        assert_eq!(services.next_blob, before_prepares);
        assert_eq!(resource_drops.get(), 0);
        assert_eq!(
            child.read(&app, |view| view.generation).unwrap(),
            expected_generation
        );
        assert_eq!(
            app.read_resource(app_scope, COUNTER, |counter| counter.value)
                .unwrap(),
            expected_resource
        );
        assert_eq!(app.restart_reason(), None);

        // The source's real pending gesture survives a reversible rejection and still completes.
        windows
            .dispatch_window_event(
                &mut app,
                window,
                &mut services,
                &Event::Pointer(PointerEvent::Up {
                    pointer_id: POINTER,
                    position,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    is_click: true,
                    click_count: 1,
                    pointer_type: PointerType::Mouse,
                }),
            )
            .unwrap();
        assert_eq!(child.read(&app, |view| view.activations).unwrap(), 1);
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
        let current = windows.publications.get_mut(&source).unwrap();
        current
            .candidate
            .tree
            .cleanup_subtree(&mut services, current.root);
        assert!(services.live.is_empty());
        assert!(before_live.is_subset(&services.released));
        assert_eq!(services.release_calls, before_calls + before_live.len());
        let calls = services.release_calls;
        current
            .candidate
            .tree
            .cleanup_subtree(&mut services, current.root);
        assert_eq!(
            services.release_calls, calls,
            "current cleanup cannot release a blob twice"
        );
        assert_eq!(
            windows
                .shutdown(&mut app, &mut services)
                .unwrap()
                .closed_windows(),
            1
        );
        assert_eq!(
            services.release_calls, calls,
            "shutdown cannot retry completed cleanup"
        );
        assert_eq!(resource_drops.get(), 0);
        app.remove_resource(app_scope, COUNTER).unwrap();
        assert_eq!(resource_drops.get(), 1);
        assert_eq!(app.restart_reason(), None);
    }
}

struct PhysicalProgrammaticFocusRoot {
    child: Entity<ButtonView>,
}

impl View for PhysicalProgrammaticFocusRoot {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut props = PressableProps::default();
        props.focusable = false;
        props.a11y.test_id = Some(Arc::from("physical-programmatic-focus"));
        ElementNode::new(ElementKind::Stack(StackProps::default()))
            .child(pressable(props).child(text("preserved resource")))
            // The dirty button is the topmost hit target where these Stack children overlap.
            .child(self.child.clone())
    }
}

#[test]
fn physical_commit_preserves_programmatic_focus_but_rejects_old_input_and_pending_geometry() {
    let window = AppWindowId::default();
    let bounds = physical_test_bounds();
    let KernelPublicationSource {
        mut app,
        mut windows,
        mut services,
        mut reporters,
        child,
        _root,
        scope,
        source: _,
    } = warm_kernel_publication_source(bounds);
    let root = app
        .new_entity(PhysicalProgrammaticFocusRoot {
            child: child.clone(),
        })
        .unwrap();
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
    let (button, button_element, old_binding, focus, focus_element, text_node, placement) = {
        let current = &windows.publications[&source];
        let (button, button_element) = current
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(&record.instance, ElementInstance::Pressable(props)
                if props.a11y.test_id.as_deref() == Some("storage-button"))
                .then_some((node, record.element))
            })
            .unwrap();
        let (focus, focus_element) = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Pressable(props) if props.enabled && !props.focusable)
                .then_some((node, record.element))
        }).unwrap();
        let text_node = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
                .then_some(node)
        }).unwrap();
        (
            button,
            button_element,
            current
                .candidate
                .tree
                .activation_handler_for_node(button)
                .unwrap(),
            focus,
            focus_element,
            text_node,
            current
                .placements
                .values()
                .find(|binding| binding.entity == child.id())
                .unwrap()
                .placement,
        )
    };
    let tree = &windows.publications[&source].candidate.tree;
    let focus_address = tree.installed_element_kernel_address(focus).unwrap();
    let text_address = tree.installed_element_kernel_address(text_node).unwrap();
    let button_bounds = tree.node_bounds(button).unwrap();
    let clean_blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, text_node);
    assert!(button_bounds.size.width.0 > 0.0 && button_bounds.size.height.0 > 0.0);
    let position = Point::new(
        Px(button_bounds.origin.x.0 + button_bounds.size.width.0 / 2.0),
        Px(button_bounds.origin.y.0 + button_bounds.size.height.0 / 2.0),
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
    let tree = &mut windows
        .publications
        .get_mut(&source)
        .unwrap()
        .candidate
        .tree;
    assert_eq!(tree.captured_for(POINTER), Some(button));
    assert_eq!(tree.debug_pointer_gesture_down_count(button), Some(1));
    // Traversal eligibility must not decide whether exact programmatic focus can cross commit.
    tree.set_focus(Some(focus));
    assert_eq!(tree.focus(), Some(focus));
    child
        .update(&mut app, |view, _| view.generation = 1)
        .unwrap();
    let before_prepares = services.next_blob;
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
    let target = draft.id();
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
    let product = candidate.build.product.as_ref().unwrap();
    assert!(product.candidate.physical_pending);
    assert!(product.candidate.tree.fixed_physical_scratch_is_cold());
    assert!(
        !candidate
            .physical
            .as_ref()
            .unwrap()
            .source_nodes_for_test()
            .contains(&focus)
    );
    assert_eq!(services.next_blob, before_prepares);
    assert_eq!(services.release_calls, before_calls);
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
    assert_eq!(reporters[0].0, target);
    let current = &windows.publications[&target];
    let tree = &current.candidate.tree;
    assert!(!current.candidate.physical_pending && current.candidate.physical_geometry_pending);
    assert_eq!(
        current
            .candidate
            .frame
            .instances
            .node_for_element(focus_element),
        Some(focus)
    );
    assert_eq!(
        current
            .candidate
            .frame
            .instances
            .node_for_element(button_element),
        Some(button)
    );
    assert_eq!(tree.focus(), Some(focus));
    assert_eq!(
        tree.installed_element_kernel_address(focus),
        Some(focus_address)
    );
    assert_eq!(
        tree.installed_element_kernel_address(text_node),
        Some(text_address)
    );
    assert_eq!(tree.captured_for(POINTER), None);
    assert_eq!(tree.debug_pointer_gesture_down_count(button), Some(0));
    assert!(services.live.contains(&clean_blob) && !services.released.contains(&clean_blob));
    let calls = services.release_calls;
    let entered = Cell::new(false);
    let assert_layout_pending = |error: AuthoringError| {
        assert!(matches!(error,
            AuthoringError::PhysicalWindowLayoutPending { window: actual } if actual == window
        ));
    };
    for phase in [
        UiWindowExecutionPhase::Publication,
        UiWindowExecutionPhase::Paint,
        UiWindowExecutionPhase::Render,
        UiWindowExecutionPhase::Present,
        UiWindowExecutionPhase::Dispatch,
        UiWindowExecutionPhase::PlatformTextInput,
    ] {
        assert_layout_pending(
            with_current_product_phase(
                &mut windows.publications,
                &mut app,
                windows.authority.as_ref().unwrap(),
                window,
                phase,
                None,
                |_, _, _| entered.set(true),
            )
            .unwrap_err(),
        );
    }
    assert!(
        !entered.get(),
        "geometry admission rejects before executing the closure"
    );
    let mut scene = Scene::default();
    assert_layout_pending(
        windows
            .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
            .unwrap_err(),
    );
    assert_layout_pending(
        windows
            .dispatch_window_event(&mut app, window, &mut services, &delayed_up)
            .unwrap_err(),
    );
    assert_layout_pending(
        windows
            .query_window_platform_text_input(
                &mut app,
                window,
                &mut services,
                1.0,
                &fret_runtime::PlatformTextInputQuery::CharacterIndexForPoint { point: position },
            )
            .unwrap_err(),
    );
    assert!(scene.text_blob_ids().is_empty());
    assert_eq!(services.next_blob, before_prepares);
    assert_eq!(services.release_calls, calls);
    assert_eq!(app.restart_reason(), None);

    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    assert!(
        !windows.publications[&target]
            .candidate
            .physical_geometry_pending
    );
    assert_eq!(
        windows.publications[&target].candidate.tree.focus(),
        Some(focus)
    );
    windows
        .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
        .unwrap();
    assert!(scene.text_blob_ids().contains(&clean_blob));
    windows
        .dispatch_window_event(&mut app, window, &mut services, &delayed_up)
        .unwrap();
    assert_eq!(child.read(&app, |view| view.activations).unwrap(), 0);
    assert_eq!(
        app.read_resource(app.app_scope(), COUNTER, |counter| counter.value)
            .unwrap(),
        7
    );
    let stale = old_binding
        .invoke_activate(&mut app, window, button_element, ActivateReason::Pointer)
        .unwrap_err();
    assert!(matches!(stale,
        WindowPublicationError::StalePublication { publication } if publication == source
    ));
    assert_eq!(child.read(&app, |view| view.activations).unwrap(), 0);
    windows
        .dispatch_window_event(&mut app, window, &mut services, &down)
        .unwrap();
    assert_eq!(
        windows.publications[&target]
            .candidate
            .tree
            .captured_for(POINTER),
        Some(button)
    );
    windows
        .dispatch_window_event(&mut app, window, &mut services, &delayed_up)
        .unwrap();
    assert_eq!(child.read(&app, |view| view.activations).unwrap(), 1);
    assert_eq!(
        app.read_resource(app.app_scope(), COUNTER, |counter| counter.value)
            .unwrap(),
        8
    );
    assert_eq!(
        windows.publications[&target]
            .candidate
            .tree
            .captured_for(POINTER),
        None
    );
    assert_eq!(
        windows.publications[&target]
            .candidate
            .tree
            .debug_pointer_gesture_down_count(button),
        Some(0)
    );
    let calls = services.release_calls;
    let live = services.live.len();
    assert_eq!(
        windows
            .shutdown(&mut app, &mut services)
            .unwrap()
            .closed_windows(),
        1
    );
    assert!(services.live.is_empty());
    assert_eq!(services.release_calls, calls + live);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn physical_retirement_release_panic_keeps_the_new_owner_and_fences_every_later_entry() {
    let window = AppWindowId::default();
    let bounds = physical_test_bounds();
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
    let (text_node, text_element, dirty_text, placement) = {
        let current = &windows.publications[&source];
        let (node, element) = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "preserved resource")
                .then_some((node, record.element))
        }).unwrap();
        let dirty = current.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.starts_with("generation "))
                .then_some(node)
        }).unwrap();
        let placement = current
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .unwrap()
            .placement;
        (node, element, dirty, placement)
    };
    let tree = &windows.publications[&source].candidate.tree;
    let address = tree.installed_element_kernel_address(text_node).unwrap();
    let handle = tree.stable_node_handle_for_node(text_node).unwrap();
    let clean_blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, text_node);
    let dirty_blob = paint_preserved_text_blob(&mut app, &mut windows, &mut services, dirty_text);
    assert_ne!(clean_blob, dirty_blob);
    assert!(services.live.contains(&dirty_blob));
    child
        .update(&mut app, |view, _| view.generation = 1)
        .unwrap();
    let before_prepares = services.next_blob;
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
    let target = draft.id();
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
    let product = candidate.build.product.as_ref().unwrap();
    assert!(product.candidate.physical_pending);
    assert!(product.candidate.tree.fixed_physical_scratch_is_cold());
    let dirty_nodes = candidate.physical.as_ref().unwrap().source_nodes_for_test();
    assert!(dirty_nodes.contains(&dirty_text) && !dirty_nodes.contains(&text_node));
    assert_eq!(services.next_blob, before_prepares);
    assert_eq!(services.release_calls, before_calls);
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
    assert_eq!(
        services.panic_after_release, None,
        "the service completed release before panicking"
    );
    assert!(services.release_calls > before_calls);
    assert!(services.released.contains(&dirty_blob) && !services.live.contains(&dirty_blob));
    assert!(services.live.contains(&clean_blob) && !services.released.contains(&clean_blob));
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert!(!windows.publications.contains_key(&source));
    assert_eq!(windows.publications.len(), 1);
    assert_eq!(route.anchor_publication(), target);
    assert!(
        windows
            .placement_authoring_routes
            .insert(placement, route)
            .is_none()
    );
    assert!(
        windows
            .placement_authoring_routes
            .values()
            .all(|route| route.anchor_publication() == target)
    );
    assert_eq!(reporters.len(), 1);
    assert_eq!(reporters[0].0, target);
    let current = &windows.publications[&target];
    let tree = &current.candidate.tree;
    assert!(!current.candidate.physical_pending && current.candidate.physical_geometry_pending);
    assert_eq!(
        current
            .candidate
            .frame
            .instances
            .node_for_element(text_element),
        Some(text_node)
    );
    assert_eq!(tree.stable_node_handle_for_node(text_node), Some(handle));
    assert!(handle.is_current(tree));
    assert_eq!(
        tree.installed_element_kernel_address(text_node),
        Some(address)
    );
    assert_eq!(tree.pending_element_kernel_nodes().next(), None);
    assert_eq!(
        current.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let reason = fret_runtime::RuntimeRestartReason::UiPublicationRetirementFailed {
        window: scope,
        publication: source,
    };
    assert_eq!(app.restart_reason(), Some(reason.clone()));
    let calls = services.release_calls;
    let live = services.live.clone();
    let released = services.released.clone();
    let _settlement = frame.finish();
    let assert_fenced = |error: AuthoringError| {
        assert!(matches!(error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                fret_runtime::RuntimeEntryError::RestartPending { reason: actual }
            )) if actual == reason
        ));
    };
    let entered = Cell::new(false);
    for phase in [
        UiWindowExecutionPhase::Publication,
        UiWindowExecutionPhase::Layout,
        UiWindowExecutionPhase::Paint,
        UiWindowExecutionPhase::Render,
        UiWindowExecutionPhase::Present,
        UiWindowExecutionPhase::Dispatch,
        UiWindowExecutionPhase::PlatformTextInput,
    ] {
        assert_fenced(
            with_current_product_phase(
                &mut windows.publications,
                &mut app,
                windows.authority.as_ref().unwrap(),
                window,
                phase,
                None,
                |_, _, _| entered.set(true),
            )
            .unwrap_err(),
        );
        assert_eq!(services.release_calls, calls);
    }
    assert!(
        !entered.get(),
        "restart admission precedes any kernel execution"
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
    assert_fenced(
        windows
            .publish_window(
                &mut app,
                &mut services,
                window,
                bounds,
                ROOT_NAME,
                root.clone(),
            )
            .unwrap_err(),
    );
    assert_eq!(
        services.release_calls, calls,
        "fenced phases and the next publication cannot retry cleanup"
    );
    assert_eq!(services.next_blob, before_prepares);
    assert_eq!(services.live, live);
    assert_eq!(services.released, released);
    assert!(scene.text_blob_ids().is_empty());
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
    assert!(!windows.publications.contains_key(&source));
    assert_eq!(
        windows.publications[&target]
            .candidate
            .tree
            .installed_element_kernel_address(text_node),
        Some(address)
    );
    assert!(services.live.contains(&clean_blob) && !services.released.contains(&clean_blob));
    assert_eq!(app.restart_reason(), Some(reason));
    // Recovery retains the remaining owner; neither source restoration nor manual cleanup is valid.
}

#[test]
fn physical_install_fault_after_a_destructive_move_keeps_custody_and_never_activates() {
    use crate::publication::physical_reuse::{PhysicalInstallFault, inject_install_fault};
    for fault in [
        PhysicalInstallFault::AfterCoreMove,
        PhysicalInstallFault::AfterDirtyPatch,
    ] {
        let window = AppWindowId::default();
        let bounds = physical_test_bounds();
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
        let target = draft.id();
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
        let parts = candidate.into_parts();
        let live = services.live.clone();
        let released = services.released.clone();
        let calls = services.release_calls;
        let prepares = services.next_blob;
        let injected = inject_install_fault(fault);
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
        drop(injected);
        assert!(
            matches!(error, AuthoringError::WindowPublicationRetirementRestartRequired {
            publication, retired } if publication == target && retired == source)
        );
        assert_eq!(route.anchor_publication(), target);
        windows.placement_authoring_routes.insert(placement, route);
        assert_eq!(app.window_publication_head(scope).unwrap(), Some(target));
        assert!(!windows.publications.contains_key(&source));
        assert!(windows.publications[&target].candidate.physical_pending);
        assert_eq!(
            windows.publications[&target].retained_field_inventory(None),
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField)
        );
        assert_eq!(services.live, live);
        assert_eq!(services.released, released);
        assert_eq!(services.release_calls, calls);
        assert_eq!(services.next_blob, prepares);
        let reason = fret_runtime::RuntimeRestartReason::UiPublicationRetirementFailed {
            window: scope,
            publication: source,
        };
        assert_eq!(app.restart_reason(), Some(reason.clone()));
        let _settlement = frame.finish();
        let entered = Cell::new(false);
        for phase in [
            UiWindowExecutionPhase::Layout,
            UiWindowExecutionPhase::Paint,
            UiWindowExecutionPhase::Dispatch,
            UiWindowExecutionPhase::PlatformTextInput,
        ] {
            let error = with_current_product_phase(
                &mut windows.publications,
                &mut app,
                windows.authority.as_ref().unwrap(),
                window,
                phase,
                None,
                |_, _, _| entered.set(true),
            )
            .unwrap_err();
            assert!(
                matches!(error, AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                fret_runtime::RuntimeEntryError::RestartPending { reason: actual })) if actual == reason)
            );
        }
        assert!(!entered.get());
        assert_eq!(services.live, live);
        assert_eq!(services.released, released);
        assert_eq!(services.release_calls, calls);
        assert_eq!(services.next_blob, prepares);
        // The failed installation deliberately retains the plan and old fragments for restart.
        // An ordinary resource cleanup retry cannot resolve an ambiguous owner partition.
    }
}
