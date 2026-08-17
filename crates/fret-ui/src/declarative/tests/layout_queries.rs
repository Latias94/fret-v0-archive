use super::*;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[test]
fn layout_query_bounds_are_frame_lagged_and_invalidate_view_cache_next_frame() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();

    let width = Arc::new(Mutex::new(Px(80.0)));
    let reads = Arc::new(Mutex::new(Vec::<Option<Px>>::new()));
    let cached_reads = Arc::new(Mutex::new(Vec::<Option<Px>>::new()));
    let renders = Arc::new(AtomicUsize::new(0));
    let mut renders_after_settle: usize = 0;

    let mut root: Option<NodeId> = None;

    for frame in 0..4 {
        if frame == 2 {
            *width.lock().unwrap() = Px(140.0);
        }

        let width = width.clone();
        let reads = reads.clone();
        let cached_reads = cached_reads.clone();
        let renders_for_cache = renders.clone();

        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "layout-query-frame-lag",
            move |cx| {
                let w = *width.lock().unwrap();

                let mut region_id: Option<crate::elements::GlobalElementId> = None;
                let region = cx.layout_query_region_with_id(
                    crate::element::LayoutQueryRegionProps::default(),
                    |cx, id| {
                        region_id = Some(id);

                        let mut container = crate::element::ContainerProps::default();
                        container.layout.size.width = Length::Px(w);
                        container.layout.size.height = Length::Px(Px(20.0));

                        vec![cx.container(container, |cx| vec![cx.text("region")])]
                    },
                );
                let region_id = region_id.expect("layout query region id should be recorded");

                let snapshot = cx
                    .layout_query_bounds(region_id, Invalidation::Layout)
                    .map(|r| r.size.width);
                reads.lock().unwrap().push(snapshot);

                let cached = cx.view_cache(crate::element::ViewCacheProps::default(), move |cx| {
                    renders_for_cache.fetch_add(1, Ordering::SeqCst);
                    let snapshot = cx
                        .layout_query_bounds(region_id, Invalidation::Layout)
                        .map(|r| r.size.width);
                    cached_reads.lock().unwrap().push(snapshot);
                    vec![cx.text("cached")]
                });

                vec![region, cached]
            },
        );

        root.get_or_insert(root_node);
        if frame == 0 {
            ui.set_root(root_node);
        }

        ui.layout_all(&mut app, &mut services, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

        app.advance_frame();

        if frame == 1 {
            renders_after_settle = renders.load(Ordering::SeqCst);
        }
        if frame == 2 {
            assert_eq!(
                renders.load(Ordering::SeqCst),
                renders_after_settle,
                "expected view cache reuse in the same frame the region changes (revision is applied after layout)"
            );
        }
    }

    assert_eq!(
        renders.load(Ordering::SeqCst),
        renders_after_settle + 1,
        "expected layout query region size change to invalidate the cached subtree on the next frame"
    );

    let reads = reads.lock().unwrap();
    assert_eq!(reads.len(), 4);

    let width0 = Px(80.0);
    let width1 = Px(140.0);

    let frame1 = reads[1].expect("expected bounds to be available on frame 1");
    assert!(
        (frame1.0 - width0.0).abs() < 0.01,
        "expected frame 1 to see frame 0 bounds"
    );

    let frame2 = reads[2].expect("expected bounds to be available on frame 2");
    assert!(
        (frame2.0 - width0.0).abs() < 0.01,
        "expected frame 2 to see the previous frame bounds (frame lag)"
    );

    let frame3 = reads[3].expect("expected bounds to be available on frame 3");
    assert!(
        (frame3.0 - width1.0).abs() < 0.01,
        "expected frame 3 to see frame 2 bounds"
    );

    let cached_reads = cached_reads.lock().unwrap();
    let last = cached_reads
        .last()
        .copied()
        .expect("expected cached subtree to render at least once");
    let last = last.expect("expected cached subtree to see bounds after settle");
    assert!(
        (last.0 - width1.0).abs() < 0.01,
        "expected cached subtree to observe the resized region after invalidation"
    );
}

#[test]
fn cached_layout_query_region_replays_typed_membership_without_rebuilding() {
    #[derive(Clone, Copy, Default)]
    struct CapturedIds {
        outer: Option<crate::elements::GlobalElementId>,
        inner: Option<crate::elements::GlobalElementId>,
        region: Option<crate::elements::GlobalElementId>,
        leaf: Option<crate::elements::GlobalElementId>,
    }

    struct NestedCacheGlobalProbe;

    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();
    let outer_builds = Arc::new(AtomicUsize::new(0));
    let inner_builds = Arc::new(AtomicUsize::new(0));
    let region_id = Arc::new(Mutex::new(None));
    let captured_ids = Arc::new(Mutex::new(CapturedIds::default()));
    let observed_model = app.models_mut().insert(7_u32);
    let layout_observation_probe = crate::elements::GlobalElementId(0xA11CE);
    let _ = ui.propagate_pending_model_changes(&mut app);
    let mut root = None;
    let mut revisions = Vec::new();
    let mut outer_builds_by_frame = Vec::new();
    let mut inner_builds_by_frame = Vec::new();

    for frame in 0..4 {
        let outer_builds_for_build = outer_builds.clone();
        let inner_builds_for_build = inner_builds.clone();
        let region_id_for_build = region_id.clone();
        let captured_ids_for_build = captured_ids.clone();
        let observed_model_for_build = observed_model.clone();
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "layout-query-typed-cache-membership",
            move |cx| {
                let mut outer_props = crate::element::ViewCacheProps::default();
                outer_props.cache_key = u64::from(frame >= 2);
                vec![cx.view_cache(outer_props, move |cx| {
                    outer_builds_for_build.fetch_add(1, Ordering::SeqCst);
                    captured_ids_for_build.lock().unwrap().outer = Some(cx.root_id());
                    let captured_ids_for_inner = captured_ids_for_build.clone();
                    vec![
                        cx.view_cache(crate::element::ViewCacheProps::default(), move |cx| {
                            inner_builds_for_build.fetch_add(1, Ordering::SeqCst);
                            let inner = cx.root_id();
                            let mut props = crate::element::LayoutQueryRegionProps::default();
                            props.name = Some(Arc::from("cached-region"));
                            let mut region = None;
                            let region_element = cx.layout_query_region_with_id(props, |cx, id| {
                                region = Some(id);
                                vec![cx.text("region")]
                            });
                            let region = region.expect("layout-query region identity");
                            *region_id_for_build.lock().unwrap() = Some(region);

                            let leaf = cx
                                .container(crate::element::ContainerProps::default(), |cx| {
                                    vec![cx.text("cached leaf")]
                                });
                            cx.state_for(leaf.id, || 41_u32, |_| {});
                            cx.action_route_fallback_root(leaf.id);
                            cx.observe_model(&observed_model_for_build, Invalidation::Paint);
                            cx.observe_global::<NestedCacheGlobalProbe>(Invalidation::HitTest);
                            let _ = cx.environment_scale_factor(Invalidation::Paint);
                            cx.observe_layout_query_region(
                                layout_observation_probe,
                                Invalidation::Layout,
                            );

                            let mut ids = captured_ids_for_inner.lock().unwrap();
                            ids.inner = Some(inner);
                            ids.region = Some(region);
                            ids.leaf = Some(leaf.id);
                            vec![region_element, leaf]
                        }),
                    ]
                })]
            },
        );

        if root.is_none() {
            root = Some(root_node);
            ui.set_root(root_node);
        }
        ui.layout_all(&mut app, &mut services, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

        let region = region_id
            .lock()
            .unwrap()
            .expect("the initial cache build should publish its region identity");
        let revision =
            app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _| {
                runtime
                    .for_window(window)
                    .expect("window state")
                    .layout_query_region_revision(region)
            });
        revisions.push(revision);

        let ids = *captured_ids.lock().unwrap();
        let outer = ids.outer.expect("outer cache identity");
        let inner = ids.inner.expect("inner cache identity");
        let leaf = ids.leaf.expect("inner leaf identity");
        assert_eq!(ids.region, Some(region));

        outer_builds_by_frame.push(outer_builds.load(Ordering::SeqCst));
        inner_builds_by_frame.push(inner_builds.load(Ordering::SeqCst));
        assert_eq!(
            crate::elements::action_route_fallback_roots(&mut app, window),
            vec![leaf],
            "frame {frame} should retain the inner ordinary fallback root"
        );

        let observed_global = app.legacy_global_id::<NestedCacheGlobalProbe>();
        crate::elements::with_observed_deps_for_element(
            &mut app,
            window,
            inner,
            |models, globals| {
                assert!(models.contains(&(observed_model.id(), Invalidation::Paint)));
                assert!(globals.contains(&(observed_global, Invalidation::HitTest)));
            },
        );

        let leaf_state_kind = app
            .legacy_element_state_kind_id_if_registered::<u32>()
            .expect("leaf state kind");
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _| {
            let window_state = runtime.for_window(window).expect("window state");
            assert!(window_state.has_current_frame_state(leaf, leaf_state_kind));
            assert!(window_state.authoring_identity_seen_in_current_frame(inner));
            assert!(window_state.authoring_identity_seen_in_current_frame(leaf));
            for cache_root in [outer, inner] {
                let members = window_state
                    .view_cache_elements_for_root(cache_root)
                    .expect("cache membership");
                assert!(members.contains(&inner));
                assert!(members.contains(&region));
                assert!(members.contains(&leaf));
            }
        });

        #[cfg(feature = "diagnostics")]
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _| {
            let snapshot = runtime
                .diagnostics_snapshot(window)
                .expect("window diagnostics");
            let environment = snapshot
                .observed_environment
                .iter()
                .find(|entry| entry.element == inner)
                .expect("inner environment observation");
            assert!(environment.keys.iter().any(|key| {
                key.key.as_ref() == "scale_factor" && key.invalidation == Invalidation::Paint
            }));
            let layout = snapshot
                .observed_layout_queries
                .iter()
                .find(|entry| entry.element == inner)
                .expect("inner layout-query observation");
            assert!(layout.regions.iter().any(|entry| {
                entry.region == layout_observation_probe
                    && entry.invalidation == Invalidation::Layout
            }));
        });

        if matches!(frame, 1 | 3) {
            let stats = ui.debug_stats();
            assert_eq!(
                stats.retained_subtree_membership_scan_roots, 0,
                "typed cache replay must not scan retained topology on a cache hit"
            );
            assert_eq!(
                stats.retained_subtree_membership_scan_nodes, 0,
                "typed cache replay must not visit retained nodes on a cache hit"
            );
        }

        app.advance_frame();
    }

    assert_eq!(outer_builds.load(Ordering::SeqCst), 2);
    assert_eq!(inner_builds.load(Ordering::SeqCst), 1);
    assert_eq!(outer_builds_by_frame, vec![1, 1, 2, 2]);
    assert_eq!(inner_builds_by_frame, vec![1, 1, 1, 1]);
    assert_eq!(revisions, vec![1, 1, 1, 1]);
}

#[test]
fn discarded_layout_query_region_does_not_enter_view_cache_membership() {
    #[derive(Default)]
    struct CapturedIds {
        cache_root: Option<crate::elements::GlobalElementId>,
        region: Option<crate::elements::GlobalElementId>,
    }

    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();
    let builds = Arc::new(AtomicUsize::new(0));
    let captured_ids = Arc::new(Mutex::new(CapturedIds::default()));
    let mut root = None;
    let mut revisions = Vec::new();
    let mut membership = Vec::new();
    #[cfg(feature = "diagnostics")]
    let mut diagnostic_membership = Vec::new();

    for frame in 0..6 {
        let (cache_key, include_region) = match frame {
            0 | 1 => (0, true),
            2..=4 => (1, false),
            5 => (2, true),
            _ => unreachable!(),
        };
        let builds = builds.clone();
        let captured_ids_for_build = captured_ids.clone();
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "layout-query-discarded-cache-member",
            move |cx| {
                let mut cache_props = crate::element::ViewCacheProps::default();
                cache_props.cache_key = cache_key;
                vec![cx.view_cache(cache_props, move |cx| {
                    builds.fetch_add(1, Ordering::SeqCst);
                    captured_ids_for_build.lock().unwrap().cache_root = Some(cx.root_id());

                    let captured_region = captured_ids_for_build.clone();
                    let region = cx.layout_query_region_with_id(
                        crate::element::LayoutQueryRegionProps::default(),
                        move |cx, id| {
                            captured_region.lock().unwrap().region = Some(id);
                            vec![cx.text("region")]
                        },
                    );
                    include_region.then_some(region)
                })]
            },
        );

        if root.is_none() {
            root = Some(root_node);
            ui.set_root(root_node);
        }
        ui.layout_all(&mut app, &mut services, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

        let captured = captured_ids.lock().unwrap();
        let cache_root = captured.cache_root.expect("cache root identity");
        let region = captured.region.expect("constructed region identity");
        drop(captured);
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _| {
            let window_state = runtime.for_window(window).expect("window state");
            revisions.push(window_state.layout_query_region_revision(region));
            let regions = window_state
                .view_cache_layout_query_regions_for_root(cache_root)
                .expect("current cache membership");
            membership.push(regions.contains(&region));

            #[cfg(feature = "diagnostics")]
            diagnostic_membership.push(
                runtime
                    .diagnostics_snapshot(window)
                    .expect("window diagnostics")
                    .layout_query_regions
                    .iter()
                    .any(|record| record.region == region),
            );
        });

        app.advance_frame();
    }

    assert_eq!(builds.load(Ordering::SeqCst), 3);
    assert_eq!(revisions, vec![1, 1, 1, 0, 0, 1]);
    assert_eq!(membership, vec![true, true, false, false, false, true]);
    #[cfg(feature = "diagnostics")]
    assert_eq!(
        diagnostic_membership,
        vec![true, true, false, false, false, true]
    );
}

#[test]
fn bounds_for_element_reflects_current_frame_layout_after_layout_all() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();

    let width = Arc::new(Mutex::new(Px(80.0)));
    let element_id: Arc<Mutex<Option<crate::elements::GlobalElementId>>> =
        Arc::new(Mutex::new(None));
    let mut seen: Vec<Px> = Vec::new();

    let mut root: Option<NodeId> = None;

    for frame in 0..3 {
        if frame == 1 {
            *width.lock().unwrap() = Px(140.0);
        }

        let width = width.clone();
        let element_id_for_render = element_id.clone();

        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "bounds-for-element-current-frame",
            move |cx| {
                let w = *width.lock().unwrap();
                let mut props = crate::element::PressableProps::default();
                props.layout.size.width = Length::Px(w);
                props.layout.size.height = Length::Px(Px(20.0));

                vec![cx.pressable_with_id(props, move |_cx, _st, id| {
                    *element_id_for_render.lock().unwrap() = Some(id);
                    Vec::new()
                })]
            },
        );

        root.get_or_insert(root_node);
        if frame == 0 {
            ui.set_root(root_node);
        }

        ui.layout_all(&mut app, &mut services, bounds, 1.0);

        let id = element_id
            .lock()
            .unwrap()
            .expect("expected element id to be recorded");
        let rect =
            crate::elements::current_bounds_for_element(&mut app, window, id).expect("bounds");
        seen.push(rect.size.width);

        app.advance_frame();
    }

    assert_eq!(
        seen,
        vec![Px(80.0), Px(140.0), Px(140.0)],
        "expected current_bounds_for_element(...) to reflect the latest layout pass, not the previous frame"
    );
}

#[test]
fn layout_query_region_ignores_origin_and_small_size_jitter_for_invalidation() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();

    let width = Arc::new(Mutex::new(Px(100.0)));
    let region_offset_y = Arc::new(Mutex::new(Px(0.0)));
    let region_id: Arc<Mutex<Option<crate::elements::GlobalElementId>>> =
        Arc::new(Mutex::new(None));
    let mut revisions: Vec<u64> = Vec::new();

    let mut root: Option<NodeId> = None;

    for frame in 0..5 {
        match frame {
            1 => *region_offset_y.lock().unwrap() = Px(10.0),
            // Below the EPS (0.5px) threshold: should not invalidate dependents.
            2 => *width.lock().unwrap() = Px(100.25),
            // Above the EPS threshold: should invalidate on the next frame.
            3 => *width.lock().unwrap() = Px(101.0),
            _ => {}
        }

        let width = width.clone();
        let region_offset_y = region_offset_y.clone();
        let region_id_for_render = region_id.clone();

        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "layout-query-jitter-eps",
            move |cx| {
                let w = *width.lock().unwrap();
                let offset_y = *region_offset_y.lock().unwrap();

                let mut region_props = crate::element::LayoutQueryRegionProps::default();
                region_props.layout.margin.top = crate::element::MarginEdge::Px(offset_y);
                let region = cx.layout_query_region_with_id(region_props, |cx, id| {
                    *region_id_for_render.lock().unwrap() = Some(id);

                    let mut container = crate::element::ContainerProps::default();
                    container.layout.size.width = Length::Px(w);
                    container.layout.size.height = Length::Px(Px(20.0));

                    vec![cx.container(container, |cx| vec![cx.text("region")])]
                });
                vec![region]
            },
        );

        root.get_or_insert(root_node);
        if frame == 0 {
            ui.set_root(root_node);
        }

        ui.layout_all(&mut app, &mut services, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

        let region_id = region_id
            .lock()
            .unwrap()
            .expect("layout query region id should be recorded");
        let revision =
            app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |rt, _| {
                let state = rt.for_window(window).expect("window state");
                state.layout_query_region_revision(region_id)
            });
        revisions.push(revision);

        app.advance_frame();
    }

    assert_eq!(
        revisions,
        vec![1, 1, 1, 2, 2],
        "expected origin-only changes and sub-EPS size jitter to not bump region revision"
    );
}
