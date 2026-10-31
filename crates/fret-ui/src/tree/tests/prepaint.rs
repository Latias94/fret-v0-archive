use super::*;

struct VirtualListInteractionWidget;

impl TestNodeBehavior for VirtualListInteractionWidget {
    fn can_scroll_descendant_into_view(&self) -> bool {
        true
    }
}

fn virtual_list_element_record(
    element: GlobalElementId,
    len: usize,
    scroll_handle: crate::scroll::VirtualListScrollHandle,
) -> crate::declarative::frame::FrameElementRecord {
    crate::declarative::frame::FrameElementRecord {
        element,
        instance: crate::declarative::frame::ElementInstance::VirtualList(
            crate::element::VirtualListProps {
                layout: crate::element::LayoutStyle::default(),
                axis: fret_core::Axis::Vertical,
                len,
                items_revision: 1,
                estimate_row_height: Px(10.0),
                measure_mode: crate::element::VirtualListMeasureMode::Fixed,
                key_cache: crate::element::VirtualListKeyCacheMode::VisibleOnly,
                overscan: 10,
                effective_overscan: 10,
                keep_alive: 0,
                scroll_margin: Px(0.0),
                gap: Px(0.0),
                scroll_handle,
                visible_items: Vec::new(),
            },
        ),
        inherited_foreground: None,
        inherited_text_style: None,
        semantics_decoration: None,
        key_context: None,
        layout_direction: fret_core::LayoutDirection::default(),
    }
}

#[test]
fn virtual_list_prepaint_product_follows_production_key_and_node_lifecycle() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let root = ui.create_node(TestStack);
    let element = GlobalElementId(9001);
    let list = ui.create_node_for_element(element, VirtualListInteractionWidget);
    ui.set_root(root);
    ui.add_child(root, list);
    ui.set_node_view_cache_flags(root, true, false, false);

    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(240.0), Px(40.0)));
    ui.nodes[root].bounds = bounds;
    ui.nodes[list].bounds = bounds;

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    crate::declarative::frame::with_window_frame_mut(&mut app, window, |frame| {
        frame.staging_mut().instances.insert(
            list,
            virtual_list_element_record(element, 1000, scroll_handle.clone()),
        );
    });

    let mut services = FakeUiServices;
    ui.prepaint_after_layout(&mut app, PrepaintAfterLayoutInputs::new(&mut services, 1.0));
    assert!(
        ui.test_view_boundary_virtual_list_window(list).is_some(),
        "the production prepaint traversal must publish the concrete VirtualList product"
    );
    assert!(
        ui.view_cache_node_needs_rerender(root),
        "the initial window calculation must request the render pass omitted by this focused harness"
    );
    ui.set_node_view_cache_needs_rerender(root, false);
    let scene_fragment_id = BoundarySceneFragmentId::new(9001);
    let scene_chunk = fret_core::SceneChunk::from_ops(Arc::from([SceneOp::Quad {
        order: DrawOrder(0),
        rect: bounds,
        background: Color::TRANSPARENT.into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    }]));
    ui.publish_scene_fragment_product(
        list,
        BoundarySceneFragmentProduct::try_new(
            1,
            [BoundarySceneFragmentEntry::new(
                scene_fragment_id,
                scene_chunk,
                bounds,
                Point::default(),
            )],
        )
        .expect("unique scene fragment ID"),
    );

    for node in [root, list] {
        ui.test_clear_node_invalidations(node);
    }
    app.advance_frame();
    crate::declarative::frame::with_window_frame_mut(&mut app, window, |frame| {
        let instance = frame
            .staging_mut()
            .instances
            .instance_mut(list)
            .expect("virtual-list record");
        let crate::declarative::frame::ElementInstance::VirtualList(props) = instance else {
            panic!("expected VirtualList instance");
        };
        props.len = 0;
    });
    ui.prepaint_after_layout(&mut app, PrepaintAfterLayoutInputs::new(&mut services, 1.0));
    assert!(
        ui.debug_stats().interaction_cache_hits >= 1,
        "the same-key early-return check must run through production interaction-cache replay"
    );
    assert!(
        ui.test_view_boundary_virtual_list_window(list).is_none(),
        "a same-key production attempt that cannot publish must clear the prior product"
    );
    assert!(
        ui.boundary_scene_fragment_entry(list, scene_fragment_id)
            .is_some(),
        "clearing the VirtualList slot must preserve an independent sealed scene product"
    );

    for node in [root, list] {
        ui.test_clear_node_invalidations(node);
    }
    app.advance_frame();
    crate::declarative::frame::with_window_frame_mut(&mut app, window, |frame| {
        frame.staging_mut().instances.insert(
            list,
            virtual_list_element_record(element, 1000, scroll_handle.clone()),
        );
    });
    ui.prepaint_after_layout(&mut app, PrepaintAfterLayoutInputs::new(&mut services, 1.0));
    assert!(ui.test_view_boundary_virtual_list_window(list).is_some());

    for node in [root, list] {
        ui.test_clear_node_invalidations(node);
    }
    app.advance_frame();
    crate::declarative::frame::with_window_frame_mut(&mut app, window, |frame| {
        frame.staging_mut().instances.remove(list);
    });
    ui.prepaint_after_layout(&mut app, PrepaintAfterLayoutInputs::new(&mut services, 2.0));
    assert!(
        ui.test_view_boundary_virtual_list_window(list).is_none(),
        "a new production key without a current VirtualList record must not retain the old product"
    );

    app.advance_frame();
    crate::declarative::frame::with_window_frame_mut(&mut app, window, |frame| {
        frame.staging_mut().instances.insert(
            list,
            virtual_list_element_record(element, 1000, scroll_handle),
        );
    });
    ui.prepaint_after_layout(&mut app, PrepaintAfterLayoutInputs::new(&mut services, 2.0));
    assert!(ui.test_view_boundary_virtual_list_window(list).is_some());

    assert_eq!(ui.remove_subtree(&mut services, list), vec![list]);
    assert!(!ui.test_view_boundary_exists(list));
}

#[test]
fn prepaint_interaction_cache_replays_for_clean_view_cache_root() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(TestStack);
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);

    ui.set_node_view_cache_flags(cache_root, true, false, false);

    let mut services = FakeUiServices;
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(100.0)),
    );

    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    assert_eq!(ui.debug_stats().interaction_cache_hits, 0);

    app.advance_frame();
    // Force a non-stable layout pass so the test exercises interaction-cache replay.
    //
    // The layout engine can legitimately skip work on a completely stable frame, which would
    // bypass prepaint recording/replay and make `interaction_cache_hits` remain 0.
    ui.invalidate(root, Invalidation::Layout);
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    let stats = ui.debug_stats();
    assert!(stats.interaction_cache_hits >= 1);
    assert!(stats.interaction_cache_replayed_records > 0);
}

#[test]
fn prepaint_interaction_cache_entry_is_owned_by_view_boundary_state() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(TestStack);
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);
    ui.set_node_view_cache_flags(cache_root, true, false, false);

    let mut services = FakeUiServices;
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(100.0)),
    );

    ui.layout_all(&mut app, &mut services, bounds, 1.0);

    assert!(
        ui.test_view_boundary_interaction_cache_has_entry(cache_root),
        "view-cache roots should store interaction replay entries in ViewBoundaryState"
    );
    let boundary = ui
        .debug_boundary_stats()
        .into_iter()
        .find(|boundary| boundary.id == cache_root)
        .expect("cache root boundary stats");
    assert_eq!(
        boundary.interaction_cache_owner,
        "view_boundary_interaction_cache_state"
    );
}

#[test]
fn prepaint_interaction_cache_replay_translates_records_when_cache_root_moves() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(TestStack);
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);
    ui.set_node_view_cache_flags(cache_root, true, false, false);

    ui.nodes[root].bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(100.0)),
    );
    ui.nodes[cache_root].bounds =
        Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(20.0), Px(20.0)));
    ui.nodes[leaf].bounds = ui.nodes[cache_root].bounds;

    let mut services = FakeUiServices;
    let inputs = PrepaintAfterLayoutInputs::new(&mut services, 1.0);
    ui.prepaint_after_layout(&mut app, inputs);
    assert_eq!(ui.debug_stats().interaction_cache_hits, 0);
    for node in [root, cache_root, leaf] {
        ui.test_clear_node_invalidations(node);
    }
    assert_eq!(
        ui.hit_test_layers_cached(&[root], Point::new(Px(10.0), Px(10.0))),
        Some(leaf)
    );

    app.advance_frame();
    ui.clear_hit_test_path_cache();
    let moved_bounds = Rect::new(
        Point::new(Px(100.0), Px(0.0)),
        Size::new(Px(20.0), Px(20.0)),
    );
    ui.nodes[cache_root].bounds = moved_bounds;
    ui.nodes[leaf].bounds = moved_bounds;
    for node in [root, cache_root, leaf] {
        ui.test_clear_node_invalidations(node);
    }

    let inputs = PrepaintAfterLayoutInputs::new(&mut services, 1.0);
    ui.prepaint_after_layout(&mut app, inputs);
    let stats = ui.debug_stats();
    assert!(
        stats.interaction_cache_hits >= 1,
        "expected clean cache root to reuse interaction records after an origin-only move (stats={stats:?})"
    );

    assert_eq!(
        ui.hit_test_layers_cached(&[root], Point::new(Px(110.0), Px(10.0))),
        Some(leaf),
        "replayed interaction records must move with the cache root"
    );
    assert_eq!(
        ui.hit_test_layers_cached(&[root], Point::new(Px(10.0), Px(10.0))),
        Some(root),
        "old cache-root position should no longer hit the moved cached subtree"
    );
}

#[test]
fn prepaint_interaction_cache_root_move_invalidates_stale_root_only_hit_path() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(TestStack);
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);
    ui.set_node_view_cache_flags(cache_root, true, false, false);

    ui.nodes[root].bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(100.0)),
    );
    ui.nodes[cache_root].bounds =
        Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(20.0), Px(20.0)));
    ui.nodes[leaf].bounds = ui.nodes[cache_root].bounds;

    let mut services = FakeUiServices;
    let inputs = PrepaintAfterLayoutInputs::new(&mut services, 1.0);
    ui.prepaint_after_layout(&mut app, inputs);
    for node in [root, cache_root, leaf] {
        ui.test_clear_node_invalidations(node);
    }

    assert_eq!(
        ui.hit_test_layers_cached(&[root], Point::new(Px(60.0), Px(10.0))),
        Some(root),
        "prime a root-only cached path at a point where the cached child is absent"
    );

    app.advance_frame();
    let moved_bounds = Rect::new(Point::new(Px(50.0), Px(0.0)), Size::new(Px(20.0), Px(20.0)));
    ui.nodes[cache_root].bounds = moved_bounds;
    ui.nodes[leaf].bounds = moved_bounds;
    for node in [root, cache_root, leaf] {
        ui.test_clear_node_invalidations(node);
    }

    let inputs = PrepaintAfterLayoutInputs::new(&mut services, 1.0);
    ui.prepaint_after_layout(&mut app, inputs);
    let stats = ui.debug_stats();
    assert!(
        stats.interaction_cache_hits >= 1,
        "expected cache-root movement to reuse translated interaction records (stats={stats:?})"
    );

    let stats_before_rehit = ui.debug_stats();
    assert_eq!(
        ui.hit_test_layers_cached(&[root], Point::new(Px(60.0), Px(10.0))),
        Some(leaf),
        "a stale root-only path cache must not hide a cache-root child that moved under the pointer"
    );
    let stats_after_rehit = ui.debug_stats();
    assert!(
        stats_after_rehit.hit_test_path_cache_misses
            > stats_before_rehit.hit_test_path_cache_misses,
        "expected the stale root-only path cache to miss and force a full hit-test before accepting the moved child"
    );
}

struct PrepaintCountStack {
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl TestNodeBehavior for PrepaintCountStack {
    fn prepaint(&mut self, _cx: &mut crate::widget::PrepaintCx<'_>) {
        use std::sync::atomic::Ordering;
        self.calls.fetch_add(1, Ordering::SeqCst);
    }

    fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        for &child in cx.children {
            let _ = cx.layout_in(child, cx.bounds);
        }
        cx.available
    }
}

#[test]
fn prepaint_hook_runs_for_view_cache_root_even_when_reusing_interaction_cache() {
    use std::sync::atomic::Ordering;

    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(PrepaintCountStack {
        calls: calls.clone(),
    });
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);

    ui.set_node_view_cache_flags(cache_root, true, false, false);

    let mut services = FakeUiServices;
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(100.0)),
    );

    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(ui.debug_stats().interaction_cache_hits, 0);

    app.advance_frame();
    // Force a non-stable layout pass so the test exercises interaction-cache replay (and ensures
    // the view-cache root's prepaint hook still runs under reuse).
    ui.invalidate(root, Invalidation::Layout);
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    assert!(ui.debug_stats().interaction_cache_hits >= 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn prepaint_hook_runs_for_manual_cache_root_when_global_view_cache_is_disabled() {
    use std::sync::atomic::Ordering;

    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(false);

    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(PrepaintCountStack {
        calls: calls.clone(),
    });
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);

    ui.set_node_view_cache_flags(cache_root, true, false, false);

    let mut services = FakeUiServices;
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(100.0)),
    );

    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    app.advance_frame();
    ui.invalidate(root, Invalidation::Layout);
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

struct PrepaintActionStack;

impl TestNodeBehavior for PrepaintActionStack {
    fn prepaint(&mut self, cx: &mut crate::widget::PrepaintCx<'_>) {
        cx.invalidate_self(crate::widget::Invalidation::Paint);
        cx.invalidate_self(crate::widget::Invalidation::HitTestOnly);
        cx.request_redraw();
        cx.request_animation_frame();
    }

    fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        for &child in cx.children {
            let _ = cx.layout_in(child, cx.bounds);
        }
        cx.available
    }
}

#[test]
fn prepaint_actions_are_exported_to_debug_snapshot() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let root = ui.create_node(TestStack);
    let cache_root = ui.create_node(PrepaintActionStack);
    let leaf = ui.create_node(TestStack);
    ui.set_root(root);
    ui.add_child(root, cache_root);
    ui.add_child(cache_root, leaf);
    ui.set_node_view_cache_flags(cache_root, true, false, false);

    let mut services = FakeUiServices;
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(100.0)),
    );

    ui.layout_all(&mut app, &mut services, bounds, 1.0);

    let actions = ui.debug_prepaint_actions();
    assert!(
        actions
            .iter()
            .any(|a| a.kind == crate::tree::UiDebugPrepaintActionKind::Invalidate),
        "expected at least one prepaint invalidate action"
    );
    assert!(
        actions
            .iter()
            .any(|a| a.kind == crate::tree::UiDebugPrepaintActionKind::RequestRedraw),
        "expected at least one prepaint request_redraw action"
    );
    assert!(
        actions
            .iter()
            .any(|a| a.kind == crate::tree::UiDebugPrepaintActionKind::RequestAnimationFrame),
        "expected at least one prepaint request_animation_frame action"
    );
}

#[test]
fn view_boundary_parent_uses_child_edges_under_stale_parent_pointers() {
    let mut app = crate::test_host::TestHost::new();
    let mut ui = UiTree::new();
    ui.set_window(AppWindowId::default());
    ui.set_view_cache_enabled(true);

    let root = ui.create_node(TestStack);
    let actual_parent = ui.create_node(TestStack);
    let stale_parent = ui.create_node(TestStack);
    let child = ui.create_node(TestStack);

    ui.set_root(root);
    ui.set_children(root, vec![actual_parent, stale_parent]);
    ui.set_children(actual_parent, vec![child]);
    ui.set_node_view_cache_flags(actual_parent, true, true, true);
    ui.set_node_view_cache_flags(stale_parent, true, true, true);
    ui.set_node_view_cache_flags(child, true, true, true);

    ui.test_set_node_parent(child, Some(stale_parent));

    let mut services = FakeUiServices;
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(100.0)),
    );

    ui.layout_all(&mut app, &mut services, bounds, 1.0);

    assert_eq!(
        ui.test_view_boundary_parent(child),
        Some(actual_parent),
        "view-boundary parent must follow child-edge topology, not stale retained parents"
    );
}
