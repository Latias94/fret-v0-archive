use super::*;

#[test]
fn retained_virtual_list_updates_visible_range_on_wheel_scroll_without_notifying_view_cache() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(50.0)),
    );
    let mut text = FakeTextService::default();

    let render_calls: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));

    fn build_tree(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        render_calls: Arc<AtomicUsize>,
    ) -> AnyElement {
        let mut cache = crate::element::ViewCacheProps::default();
        cache.layout.size.width = crate::element::Length::Fill;
        cache.layout.size.height = crate::element::Length::Fill;
        cache.cache_key = 1;

        cx.view_cache(cache, move |cx| {
            render_calls.fetch_add(1, Ordering::SeqCst);

            let list_layout = crate::element::LayoutStyle {
                size: crate::element::SizeStyle {
                    width: crate::element::Length::Fill,
                    height: crate::element::Length::Fill,
                    ..Default::default()
                },
                overflow: crate::element::Overflow::Clip,
                ..Default::default()
            };

            let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
                Arc::new(|i| i as crate::ItemKey);
            let row: crate::windowed_surface_host::RetainedVirtualListRowFn =
                Arc::new(|cx, _| cx.text("row"));

            vec![cx.virtual_list_keyed_retained_with_layout(
                list_layout,
                100,
                crate::element::VirtualListOptions::new(Px(10.0), 0),
                scroll_handle,
                key_at,
                row,
            )]
        })
    }

    // Frame 0: establish viewport size so the visible range can be computed.
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-refresh-on-wheel",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    app.advance_frame();

    // Frame 1: mount initial visible rows (0..=4).
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-refresh-on-wheel",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    assert_eq!(ui.children(list_node).len(), 5);
    app.advance_frame();

    // Frame 2: allow layout-driven bookkeeping (viewport/content size) to settle.
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-refresh-on-wheel",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    app.advance_frame();

    // Frame 3: prefer a cache hit; render closure should be skipped.
    let calls_before_wheel = render_calls.load(Ordering::SeqCst);
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-refresh-on-wheel",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before_wheel,
        "expected view-cache root to be a cache hit before wheel scroll"
    );
    let cache_node = ui.children(root)[0];
    let _list_node = ui.children(cache_node)[0];

    // Wheel-scroll far enough that the desired visible range no longer overlaps the mounted rows.
    ui.dispatch_event(
        &mut app,
        &mut text,
        &fret_core::Event::Pointer(fret_core::PointerEvent::Wheel {
            position: fret_core::Point::new(Px(5.0), Px(5.0)),
            delta: fret_core::Point::new(Px(0.0), Px(-80.0)),
            modifiers: fret_core::Modifiers::default(),
            pointer_id: fret_core::PointerId(0),
            pointer_type: fret_core::PointerType::Mouse,
        }),
    );
    assert_eq!(
        scroll_handle.offset().y,
        Px(80.0),
        "expected wheel scroll to update the bound scroll handle"
    );

    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before_wheel,
        "expected retained host to schedule a window update without rerendering the view-cache root"
    );
    assert!(
        ui.should_reuse_view_cache_node(cache_node),
        "expected retained host wheel scroll to avoid `notify()` on the view-cache root"
    );
    app.advance_frame();

    // Frame 4: cache hit again, but the retained host reconcile should attach/detach rows to match
    // the new window without re-running the parent render closure.
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-refresh-on-wheel",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before_wheel,
        "expected retained host window refresh to avoid rerendering the view-cache root"
    );

    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    let props = app.with_global_mut(
        crate::declarative::frame::ElementFrame::default,
        |frame, _app| {
            frame
                .windows
                .get(&window)
                .and_then(|w| w.instances.get(list_node))
                .cloned()
        },
    );
    let crate::declarative::ElementInstance::VirtualList(props) =
        props.expect("list instance exists").instance
    else {
        panic!("expected VirtualList instance");
    };
    assert_eq!(
        props
            .visible_items
            .iter()
            .map(|item| item.index)
            .collect::<Vec<_>>(),
        vec![8, 9, 10, 11, 12],
        "expected retained host reconcile to update the visible-item set after wheel scroll"
    );
    assert_eq!(ui.children(list_node).len(), 5);
}

#[test]
fn retained_visible_only_fixed_virtual_list_defers_first_viewport_overscan() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(50.0)),
    );
    let mut text = FakeTextService::default();

    fn build_tree(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
    ) -> AnyElement {
        let mut cache = crate::element::ViewCacheProps::default();
        cache.layout.size.width = crate::element::Length::Fill;
        cache.layout.size.height = crate::element::Length::Fill;
        cache.cache_key = 1;

        cx.view_cache(cache, move |cx| {
            let list_layout = crate::element::LayoutStyle {
                size: crate::element::SizeStyle {
                    width: crate::element::Length::Fill,
                    height: crate::element::Length::Fill,
                    ..Default::default()
                },
                overflow: crate::element::Overflow::Clip,
                ..Default::default()
            };

            let mut options = crate::element::VirtualListOptions::fixed(Px(10.0), 6);
            options.key_cache = crate::element::VirtualListKeyCacheMode::VisibleOnly;

            let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
                Arc::new(|i| i as crate::ItemKey);
            let row: crate::windowed_surface_host::RetainedVirtualListRowFn =
                Arc::new(|cx, _| cx.text("row"));

            vec![cx.virtual_list_keyed_retained_with_layout(
                list_layout,
                100,
                options,
                scroll_handle,
                key_at,
                row,
            )]
        })
    }

    let read_list_props = |app: &mut TestHost, list_node| {
        let props = app.with_global_mut(
            crate::declarative::frame::ElementFrame::default,
            |frame, _app| {
                frame
                    .windows
                    .get(&window)
                    .and_then(|w| w.instances.get(list_node))
                    .cloned()
            },
        );
        let crate::declarative::ElementInstance::VirtualList(props) =
            props.expect("list instance exists").instance
        else {
            panic!("expected VirtualList instance");
        };
        props
    };

    // Frame 0: establish viewport.
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-visible-only-fixed-first-viewport-overscan",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    assert_eq!(ui.children(list_node).len(), 0);

    // Frame 1: mount only the true visible rows.
    app.advance_frame();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-visible-only-fixed-first-viewport-overscan",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    let props = read_list_props(&mut app, list_node);
    assert_eq!(props.overscan, 6);
    assert_eq!(props.effective_overscan, 0);
    assert_eq!(
        props
            .visible_items
            .iter()
            .map(|item| item.index)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4]
    );
    assert_eq!(ui.children(list_node).len(), 5);

    // Frame 2: large overscan budgets catch up in a bounded step and retained reconciliation
    // observes the same effective window.
    app.advance_frame();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-visible-only-fixed-first-viewport-overscan",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    let props = read_list_props(&mut app, list_node);
    assert_eq!(props.overscan, 6);
    assert_eq!(props.effective_overscan, 3);
    assert_eq!(
        props
            .visible_items
            .iter()
            .map(|item| item.index)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4, 5, 6, 7]
    );
    assert_eq!(ui.children(list_node).len(), 8);

    // Frame 3: the requested steady overscan is fully mounted.
    app.advance_frame();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-visible-only-fixed-first-viewport-overscan",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    let props = read_list_props(&mut app, list_node);
    assert_eq!(props.overscan, 6);
    assert_eq!(props.effective_overscan, 6);
    assert_eq!(
        props
            .visible_items
            .iter()
            .map(|item| item.index)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
}

#[test]
fn retained_virtual_list_prefetches_window_before_escape_without_rerendering_cache_root() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(50.0)),
    );
    let mut text = FakeTextService::default();

    let render_calls: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));

    fn build_tree(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        render_calls: Arc<AtomicUsize>,
    ) -> AnyElement {
        let mut cache = crate::element::ViewCacheProps::default();
        cache.layout.size.width = crate::element::Length::Fill;
        cache.layout.size.height = crate::element::Length::Fill;
        cache.cache_key = 1;

        cx.view_cache(cache, move |cx| {
            render_calls.fetch_add(1, Ordering::SeqCst);

            let list_layout = crate::element::LayoutStyle {
                size: crate::element::SizeStyle {
                    width: crate::element::Length::Fill,
                    height: crate::element::Length::Fill,
                    ..Default::default()
                },
                overflow: crate::element::Overflow::Clip,
                ..Default::default()
            };

            let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
                Arc::new(|i| i as crate::ItemKey);
            let row: crate::windowed_surface_host::RetainedVirtualListRowFn =
                Arc::new(|cx, i| cx.text(format!("row {i}")));

            // Overscan > 0 is required to test staged prefetch (shift before escape).
            let options = crate::element::VirtualListOptions::new(Px(10.0), 4);
            vec![cx.virtual_list_keyed_retained_with_layout(
                list_layout,
                100,
                options,
                scroll_handle,
                key_at,
                row,
            )]
        })
    }

    // Establish viewport and mount initial children.
    for _frame in 0..3 {
        let root = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "mvp50-vlist-retained-prefetch",
            |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        app.advance_frame();
    }

    // Prefer a cache hit before changing the scroll offset.
    let calls_before_scroll = render_calls.load(Ordering::SeqCst);
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-prefetch",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before_scroll,
        "expected a cache hit before prefetching"
    );
    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    let list_element = app
        .with_global_mut(
            crate::declarative::frame::ElementFrame::default,
            |frame, _app| {
                frame
                    .windows
                    .get(&window)
                    .and_then(|w| w.instances.get(list_node))
                    .map(|record| record.element)
            },
        )
        .expect("list instance exists");

    // Move near the overscan boundary but stay within it so this is a prefetch (not an escape).
    scroll_handle.set_offset(fret_core::Point::new(Px(0.0), Px(30.0)));
    app.advance_frame();

    // Frame: cache hit; prepaint should request a prefetch reconcile.
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-prefetch",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    // Ensure prepaint still observes a lagging "render window" (the previous window) while the
    // scroll offset and ideal window have advanced. This matches the steady-state cache-hit case
    // we care about: prepaint should request a staged prefetch reconcile without forcing the
    // cache-root subtree to rerender.
    crate::elements::with_virtual_list_state(&mut app, window, list_element, |state| {
        state.render_window_range = Some(crate::virtual_list::VirtualRange {
            start_index: 0,
            end_index: 4,
            overscan: 4,
            count: 100,
        });
    });
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before_scroll,
        "expected staged prefetch to avoid rerendering the view-cache root"
    );
    let last_window = ui
        .debug_virtual_list_windows()
        .iter()
        .rev()
        .find(|w| {
            matches!(
                w.source,
                crate::tree::UiDebugVirtualListWindowSource::Prepaint
            )
        })
        .expect("expected a prepaint virtual list window debug record");
    assert!(
        !last_window.window_mismatch,
        "expected prefetch to occur while still within the rendered prefetch window"
    );
    assert_eq!(
        last_window.window_shift_kind,
        crate::tree::UiDebugVirtualListWindowShiftKind::Prefetch,
        "expected prepaint to stage a prefetch window shift (record={last_window:?})"
    );

    // Next frame: reconcile executes (still cache-hit) and is attributed as a prefetch.
    app.advance_frame();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "mvp50-vlist-retained-prefetch",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before_scroll,
        "expected staged prefetch reconcile to avoid rerendering the view-cache root"
    );
    assert!(
        ui.debug_retained_virtual_list_reconciles()
            .iter()
            .any(|r| r.reconcile_kind
                == crate::tree::UiDebugRetainedVirtualListReconcileKind::Prefetch),
        "expected at least one prefetch-attributed retained virtual-list reconcile"
    );
}

#[test]
fn retained_virtual_list_keep_alive_reuses_detached_items_when_scrolling_back() {
    #[derive(Default)]
    struct DiscardedRawStateProbe {
        authored: std::sync::atomic::AtomicBool,
        drops: AtomicUsize,
    }

    struct DropProbe(Arc<DiscardedRawStateProbe>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Clone, Copy)]
    struct RowProducts {
        boundary: crate::elements::GlobalElementId,
        element: crate::elements::GlobalElementId,
        region: crate::elements::GlobalElementId,
        text: crate::elements::GlobalElementId,
        leaf: crate::elements::GlobalElementId,
    }

    #[derive(Clone, Copy)]
    struct RawRowProducts {
        boundary: crate::elements::GlobalElementId,
        element: crate::elements::GlobalElementId,
        slot: crate::elements::GlobalElementId,
        discarded: crate::elements::GlobalElementId,
    }

    #[derive(Default)]
    struct CapturedProducts {
        list: Option<crate::elements::GlobalElementId>,
        rows: std::collections::HashMap<usize, RowProducts>,
        raw_row: Option<RawRowProducts>,
    }

    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(50.0)),
    );
    let mut text = FakeTextService::default();
    let captured = Arc::new(std::sync::Mutex::new(CapturedProducts::default()));
    let outer_builds = Arc::new(AtomicUsize::new(0));
    let retained_command_calls = Arc::new(AtomicUsize::new(0));
    let discarded_raw_state_probe = Arc::new(DiscardedRawStateProbe::default());

    fn build_tree(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        captured: &Arc<std::sync::Mutex<CapturedProducts>>,
        outer_cache_key: u64,
        outer_builds: &Arc<AtomicUsize>,
        retained_command_calls: &Arc<AtomicUsize>,
        discarded_raw_state_probe: &Arc<DiscardedRawStateProbe>,
    ) -> AnyElement {
        let mut cache = crate::element::ViewCacheProps::default();
        cache.layout.size.width = crate::element::Length::Fill;
        cache.layout.size.height = crate::element::Length::Fill;
        cache.cache_key = outer_cache_key;

        cx.view_cache(cache, move |cx| {
            outer_builds.fetch_add(1, Ordering::SeqCst);
            let list_layout = crate::element::LayoutStyle {
                size: crate::element::SizeStyle {
                    width: crate::element::Length::Fill,
                    height: crate::element::Length::Fill,
                    ..Default::default()
                },
                overflow: crate::element::Overflow::Clip,
                ..Default::default()
            };

            let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
                Arc::new(|i| i as crate::ItemKey);
            let captured_for_rows = Arc::clone(captured);
            let retained_command_calls_for_rows = Arc::clone(retained_command_calls);
            let discarded_raw_state_probe_for_rows = Arc::clone(discarded_raw_state_probe);
            let row: crate::windowed_surface_host::RetainedVirtualListRowFn =
                Arc::new(move |cx, i| {
                    let captured = Arc::clone(&captured_for_rows);
                    let retained_command_calls = Arc::clone(&retained_command_calls_for_rows);
                    let boundary = cx.root_id();
                    if i == 0 {
                        let element = cx.explicit_keyed_element_id(&"raw-retained-row");
                        let slot = cx.slot_id();
                        let discarded = cx.explicit_keyed_element_id(&"discarded-raw-retained-row");
                        cx.state_for(boundary, || 73_u32, |_| {});
                        cx.state_for(element, || 97_u64, |_| {});
                        cx.state_for(slot, || 31_u16, |_| {});
                        if !discarded_raw_state_probe_for_rows
                            .authored
                            .swap(true, Ordering::SeqCst)
                        {
                            cx.state_for(
                                discarded,
                                || DropProbe(Arc::clone(&discarded_raw_state_probe_for_rows)),
                                |_| {},
                            );
                        }
                        captured.lock().expect("capture raw retained row").raw_row =
                            Some(RawRowProducts {
                                boundary,
                                element,
                                slot,
                                discarded,
                            });
                        let mut props = crate::element::ContainerProps::default();
                        props.layout.size.width = crate::element::Length::Fill;
                        props.layout.size.height = crate::element::Length::Px(Px(10.0));
                        return AnyElement::new(
                            element,
                            crate::element::ElementKind::Container(props),
                            Vec::new(),
                        );
                    }
                    let mut region = None;
                    let mut text = None;
                    let mut leaf = None;
                    let element = cx.container(crate::element::ContainerProps::default(), |cx| {
                        let region_element = cx.layout_query_region_with_id(
                            crate::element::LayoutQueryRegionProps {
                                name: Some(Arc::from(format!("keep-alive row {i}"))),
                                ..Default::default()
                            },
                            |cx, id| {
                                region = Some(id);
                                let element = cx.text(format!("row {i}"));
                                text = Some(element.id);
                                vec![element]
                            },
                        );
                        let leaf_element =
                            cx.container(crate::element::ContainerProps::default(), |_| Vec::new());
                        leaf = Some(leaf_element.id);
                        vec![region_element, leaf_element]
                    });
                    let region = region.expect("keep-alive layout-query region");
                    let text = text.expect("keep-alive row text");
                    let leaf = leaf.expect("keep-alive row leaf");
                    cx.state_for(boundary, || 73_u32, |_| {});
                    cx.command_add_on_command_for(
                        leaf,
                        Arc::new(move |_, command| {
                            if i != 1 || command.as_str() != "test.retained_keep_alive" {
                                return false;
                            }
                            retained_command_calls.fetch_add(1, Ordering::SeqCst);
                            true
                        }),
                    );
                    cx.command_on_command_availability_for(
                        leaf,
                        Arc::new(move |_, command| {
                            if i == 1 && command.as_str() == "test.retained_keep_alive" {
                                crate::widget::CommandAvailability::Available
                            } else {
                                crate::widget::CommandAvailability::NotHandled
                            }
                        }),
                    );
                    cx.action_route_fallback_root(leaf);
                    captured
                        .lock()
                        .expect("capture retained row products")
                        .rows
                        .insert(
                            i,
                            RowProducts {
                                boundary,
                                element: element.id,
                                region,
                                text,
                                leaf,
                            },
                        );
                    element
                });

            let options = crate::element::VirtualListOptions::new(Px(10.0), 0).keep_alive(32);
            let list = cx.virtual_list_keyed_retained_with_layout(
                list_layout,
                100,
                options,
                scroll_handle,
                key_at,
                row,
            );
            captured.lock().expect("capture retained list").list = Some(list.id);
            vec![list]
        })
    }

    fn target_is_kept_alive(
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        list: crate::elements::GlobalElementId,
        key: crate::ItemKey,
    ) -> bool {
        let Some(state_kind) = app.legacy_element_state_kind_id_if_registered::<
            crate::windowed_surface_host::RetainedVirtualListKeepAliveState,
        >() else {
            return false;
        };
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _| {
            let window_state = runtime.for_window_mut(window);
            window_state
                .try_with_state_mut::<
                    crate::windowed_surface_host::RetainedVirtualListKeepAliveState,
                    _,
                >(list, state_kind, |state| state.by_key.contains_key(&key))
                .unwrap_or(false)
        })
    }

    fn target_is_attached(
        app: &mut fret_runtime::Application,
        ui: &UiTree,
        window: AppWindowId,
        list: crate::elements::GlobalElementId,
        target: crate::elements::GlobalElementId,
    ) -> bool {
        let Some(list_node) =
            crate::declarative::node_for_element_in_window_frame(app, window, list)
        else {
            return false;
        };
        let Some(target_node) =
            crate::declarative::node_for_element_in_window_frame(app, window, target)
        else {
            return false;
        };
        ui.children(list_node).contains(&target_node)
    }

    fn assert_row_products(
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        products: RowProducts,
        phase: &str,
    ) {
        assert!(
            crate::elements::action_route_fallback_roots(app, window).contains(&products.leaf),
            "{phase}: retained row fallback root must remain admitted"
        );
        let boundary_state_kind = app
            .legacy_element_state_kind_id_if_registered::<u32>()
            .expect("retained row boundary state kind");
        let command_state_kind = app
            .legacy_element_state_kind_id_if_registered::<crate::action::CommandActionHooks>()
            .expect("retained row command state kind");
        let availability_state_kind = app
            .legacy_element_state_kind_id_if_registered::<
                crate::action::CommandAvailabilityActionHooks,
            >()
            .expect("retained row command availability state kind");
        crate::elements::with_window_state(app, window, |window_state| {
            assert!(
                window_state.has_current_frame_state(products.boundary, boundary_state_kind),
                "{phase}: retained row state for {:?} must remain in the current frame",
                products.boundary
            );
            assert_eq!(
                window_state.try_with_current_frame_state::<crate::action::CommandActionHooks, _>(
                    products.leaf,
                    command_state_kind,
                    |hooks| hooks.on_command.is_some(),
                ),
                Some(true),
                "{phase}: retained row command hook state must remain live"
            );
            assert_eq!(
                window_state.try_with_current_frame_state::<
                    crate::action::CommandAvailabilityActionHooks,
                    _,
                >(
                    products.leaf,
                    availability_state_kind,
                    |hooks| hooks.on_command_availability.is_some(),
                ),
                Some(true),
                "{phase}: retained row command-availability hook must remain live"
            );
            for identity in [
                products.boundary,
                products.element,
                products.region,
                products.text,
                products.leaf,
            ] {
                assert!(
                    window_state.authoring_identity_seen_in_current_frame(identity),
                    "{phase}: retained row identity {identity:?} must remain current"
                );
            }
            let mut actual = window_state
                .retained_subtree_elements_for_boundary(products.boundary)
                .expect("retained row element membership")
                .to_vec();
            actual.sort_by_key(|element| element.0);
            let mut expected = vec![
                products.element,
                products.region,
                products.text,
                products.leaf,
            ];
            expected.sort_by_key(|element| element.0);
            assert_eq!(
                actual, expected,
                "{phase}: retained row element membership must be exact"
            );
            assert!(
                window_state.layout_query_region_revision(products.region) > 0,
                "{phase}: retained row layout-query region must remain live"
            );
        });
    }

    fn assert_raw_row_products(
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        products: RawRowProducts,
        phase: &str,
    ) {
        let boundary_state_kind = app
            .legacy_element_state_kind_id_if_registered::<u32>()
            .expect("raw boundary state kind");
        let element_state_kind = app
            .legacy_element_state_kind_id_if_registered::<u64>()
            .expect("raw element state kind");
        let slot_state_kind = app
            .legacy_element_state_kind_id_if_registered::<u16>()
            .expect("raw slot state kind");
        let discarded_state_kind = app
            .legacy_element_state_kind_id_if_registered::<DropProbe>()
            .expect("discarded raw state kind");
        crate::elements::with_window_state(app, window, |window_state| {
            assert!(
                window_state.has_current_frame_state(products.boundary, boundary_state_kind),
                "{phase}: raw retained row boundary state must remain current"
            );
            assert!(
                window_state.has_current_frame_state(products.element, element_state_kind),
                "{phase}: raw retained row element state must remain current"
            );
            assert!(
                window_state.has_current_frame_state(products.slot, slot_state_kind),
                "{phase}: raw retained row owner-scoped slot state must remain current"
            );
            for identity in [products.boundary, products.element] {
                assert!(
                    window_state.authoring_identity_seen_in_current_frame(identity),
                    "{phase}: raw retained row identity {identity:?} must remain current"
                );
            }
            assert_eq!(
                window_state.retained_subtree_elements_for_boundary(products.boundary),
                Some(&[products.element][..]),
                "{phase}: raw retained row membership must remain exact"
            );
            assert!(
                !window_state.retained_subtree_has_state_access(
                    products.boundary,
                    products.discarded,
                    discarded_state_kind,
                ),
                "{phase}: rejected raw element state must not enter the retained product"
            );
        });
    }

    // Establish viewport and mount initial children.
    for _frame in 0..3 {
        let scroll_handle_for_render = scroll_handle.clone();
        let captured_for_render = Arc::clone(&captured);
        let outer_builds_for_render = Arc::clone(&outer_builds);
        let retained_command_calls_for_render = Arc::clone(&retained_command_calls);
        let discarded_raw_state_probe_for_render = Arc::clone(&discarded_raw_state_probe);
        let root = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-keep-alive",
            move |cx| {
                vec![build_tree(
                    cx,
                    &scroll_handle_for_render,
                    &captured_for_render,
                    1,
                    &outer_builds_for_render,
                    &retained_command_calls_for_render,
                    &discarded_raw_state_probe_for_render,
                )]
            },
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        app.advance_frame();
    }
    assert!(
        discarded_raw_state_probe.authored.load(Ordering::SeqCst),
        "the discarded raw state probe must be authored before release frames begin"
    );
    for _release_frame in 0..2 {
        let scroll_handle_for_render = scroll_handle.clone();
        let captured_for_render = Arc::clone(&captured);
        let outer_builds_for_render = Arc::clone(&outer_builds);
        let retained_command_calls_for_render = Arc::clone(&retained_command_calls);
        let discarded_raw_state_probe_for_render = Arc::clone(&discarded_raw_state_probe);
        let root = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-keep-alive",
            move |cx| {
                vec![build_tree(
                    cx,
                    &scroll_handle_for_render,
                    &captured_for_render,
                    1,
                    &outer_builds_for_render,
                    &retained_command_calls_for_render,
                    &discarded_raw_state_probe_for_render,
                )]
            },
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        assert!(
            discarded_raw_state_probe.authored.load(Ordering::SeqCst),
            "discarded raw state must remain authored during release frames"
        );
        let raw_products = captured
            .lock()
            .expect("captured retained row products during release")
            .raw_row
            .expect("raw retained row products during release");
        assert_raw_row_products(
            &mut app,
            window,
            raw_products,
            &format!("discarded raw state release frame {_release_frame}"),
        );
        app.advance_frame();
    }
    assert_eq!(
        discarded_raw_state_probe.drops.load(Ordering::SeqCst),
        1,
        "unmounted raw element state must be released after the authored candidate is rejected"
    );

    let (list, target_products, raw_products) = {
        let captured = captured.lock().expect("captured retained row products");
        (
            captured.list.expect("retained list identity"),
            *captured.rows.get(&1).expect("initial row products"),
            captured.raw_row.expect("raw retained row products"),
        )
    };

    // Scroll down across the window boundary (forces reconcile + detach).
    scroll_handle.set_offset(fret_core::Point::new(Px(0.0), Px(60.0)));
    let mut kept_alive_any = false;
    let mut fully_detached_frames = 0;
    let mut raw_fully_detached_frames = 0;
    for frame in 0..3 {
        let detached_before = target_is_kept_alive(&mut app, window, list, 1);
        let raw_detached_before = target_is_kept_alive(&mut app, window, list, 0);
        let scroll_handle_for_render = scroll_handle.clone();
        let captured_for_render = Arc::clone(&captured);
        let outer_builds_for_render = Arc::clone(&outer_builds);
        let retained_command_calls_for_render = Arc::clone(&retained_command_calls);
        let discarded_raw_state_probe_for_render = Arc::clone(&discarded_raw_state_probe);
        let root = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-keep-alive",
            move |cx| {
                vec![build_tree(
                    cx,
                    &scroll_handle_for_render,
                    &captured_for_render,
                    1,
                    &outer_builds_for_render,
                    &retained_command_calls_for_render,
                    &discarded_raw_state_probe_for_render,
                )]
            },
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        kept_alive_any |= ui
            .debug_retained_virtual_list_reconciles()
            .iter()
            .any(|r| r.kept_alive_items > 0);
        let detached_after = target_is_kept_alive(&mut app, window, list, 1);
        let raw_detached_after = target_is_kept_alive(&mut app, window, list, 0);
        let attached_after =
            target_is_attached(&mut app, &ui, window, list, target_products.element);
        let raw_attached_after = ui
            .resolve_live_attached_node_for_element(&mut app, Some(window), raw_products.element)
            .is_some();
        assert!(
            !(detached_after && attached_after),
            "scroll-away frame {frame}: row one cannot be kept alive and attached"
        );
        assert!(
            !(raw_detached_after && raw_attached_after),
            "raw scroll-away frame {frame}: row zero cannot be kept alive and attached"
        );
        if detached_before && detached_after && !attached_after {
            fully_detached_frames += 1;
        }
        if raw_detached_before && raw_detached_after && !raw_attached_after {
            raw_fully_detached_frames += 1;
        }
        if detached_after || attached_after {
            assert_row_products(
                &mut app,
                window,
                target_products,
                &format!(
                    "scroll-away frame {frame} (attached_after={attached_after}, detached_before={detached_before}, detached_after={detached_after})"
                ),
            );
        }
        if raw_detached_after || raw_attached_after {
            assert_raw_row_products(
                &mut app,
                window,
                raw_products,
                &format!(
                    "raw scroll-away frame {frame} (attached_after={raw_attached_after}, detached_before={raw_detached_before}, detached_after={raw_detached_after})"
                ),
            );
        }
        app.advance_frame();
    }
    assert!(
        kept_alive_any,
        "expected reconcile to retain some keep-alive items"
    );
    assert!(
        fully_detached_frames >= 1,
        "expected row one to remain detached for at least one complete frame"
    );
    assert!(
        raw_fully_detached_frames >= 1,
        "expected raw row zero to remain detached for at least one complete frame"
    );
    assert!(
        target_is_kept_alive(&mut app, window, list, 1),
        "expected row one to remain in keep-alive before forcing an outer-cache rebuild"
    );
    assert!(
        target_is_kept_alive(&mut app, window, list, 0),
        "expected raw row zero to remain in keep-alive before forcing an outer-cache rebuild"
    );

    let builds_before_forced_rebuild = outer_builds.load(Ordering::SeqCst);
    let scroll_handle_for_render = scroll_handle.clone();
    let captured_for_render = Arc::clone(&captured);
    let outer_builds_for_render = Arc::clone(&outer_builds);
    let retained_command_calls_for_render = Arc::clone(&retained_command_calls);
    let discarded_raw_state_probe_for_render = Arc::clone(&discarded_raw_state_probe);
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-virt-keep-alive",
        move |cx| {
            vec![build_tree(
                cx,
                &scroll_handle_for_render,
                &captured_for_render,
                2,
                &outer_builds_for_render,
                &retained_command_calls_for_render,
                &discarded_raw_state_probe_for_render,
            )]
        },
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert!(
        outer_builds.load(Ordering::SeqCst) > builds_before_forced_rebuild,
        "expected the outer cache to rebuild after its cache key changed"
    );
    assert!(
        target_is_kept_alive(&mut app, window, list, 1),
        "expected row one to remain in keep-alive across the outer-cache rebuild"
    );
    assert!(
        target_is_kept_alive(&mut app, window, list, 0),
        "expected raw row zero to remain in keep-alive across the outer-cache rebuild"
    );
    assert_row_products(
        &mut app,
        window,
        target_products,
        "forced outer-cache rebuild while detached",
    );
    assert_raw_row_products(
        &mut app,
        window,
        raw_products,
        "forced outer-cache rebuild while raw row is detached",
    );
    app.advance_frame();

    // Scroll back to the top; the host should reuse some kept-alive items instead of mounting them
    // again from scratch.
    scroll_handle.set_offset(fret_core::Point::new(Px(0.0), Px(0.0)));
    let mut reused_any = false;
    let mut attached_frames_after_detach = 0;
    let mut raw_attached_frames_after_detach = 0;
    let mut dispatched_after_reattach = false;
    for frame in 0..4 {
        let scroll_handle_for_render = scroll_handle.clone();
        let captured_for_render = Arc::clone(&captured);
        let outer_builds_for_render = Arc::clone(&outer_builds);
        let retained_command_calls_for_render = Arc::clone(&retained_command_calls);
        let discarded_raw_state_probe_for_render = Arc::clone(&discarded_raw_state_probe);
        let root = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-keep-alive",
            move |cx| {
                vec![build_tree(
                    cx,
                    &scroll_handle_for_render,
                    &captured_for_render,
                    2,
                    &outer_builds_for_render,
                    &retained_command_calls_for_render,
                    &discarded_raw_state_probe_for_render,
                )]
            },
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        reused_any |= ui
            .debug_retained_virtual_list_reconciles()
            .iter()
            .any(|r| r.reused_from_keep_alive_items > 0);
        let detached_after = target_is_kept_alive(&mut app, window, list, 1);
        let raw_detached_after = target_is_kept_alive(&mut app, window, list, 0);
        let attached_after =
            target_is_attached(&mut app, &ui, window, list, target_products.element);
        let raw_attached_after = ui
            .resolve_live_attached_node_for_element(&mut app, Some(window), raw_products.element)
            .is_some();
        assert!(
            !(detached_after && attached_after),
            "scroll-back frame {frame}: row one cannot be kept alive and attached"
        );
        assert!(
            !(raw_detached_after && raw_attached_after),
            "raw scroll-back frame {frame}: row zero cannot be kept alive and attached"
        );
        if attached_after {
            attached_frames_after_detach += 1;
        }
        if raw_attached_after {
            raw_attached_frames_after_detach += 1;
        }
        if detached_after || attached_after {
            assert_row_products(
                &mut app,
                window,
                target_products,
                &format!(
                    "scroll-back frame {frame} (attached_after={attached_after}, detached_after={detached_after})"
                ),
            );
        }
        if raw_detached_after || raw_attached_after {
            assert_raw_row_products(
                &mut app,
                window,
                raw_products,
                &format!(
                    "raw scroll-back frame {frame} (attached_after={raw_attached_after}, detached_after={raw_detached_after})"
                ),
            );
        }
        if attached_frames_after_detach == 2 {
            assert!(
                ui.resolve_live_attached_node_for_element(
                    &mut app,
                    Some(window),
                    target_products.leaf,
                )
                .is_some(),
                "expected the retained row command leaf to resolve after reattachment"
            );
            assert_eq!(
                ui.command_availability(&mut app, &CommandId::from("test.retained_keep_alive"),),
                crate::widget::CommandAvailability::Available,
                "expected the retained row availability hook to participate after reattachment"
            );
            assert!(
                ui.dispatch_command(
                    &mut app,
                    &mut text,
                    &CommandId::from("test.retained_keep_alive"),
                ),
                "expected the retained row command hook to handle dispatch after reattachment"
            );
            assert_eq!(
                retained_command_calls.load(Ordering::SeqCst),
                1,
                "expected the retained row command hook to execute exactly once"
            );
            dispatched_after_reattach = true;
        }
        app.advance_frame();
    }
    assert!(
        reused_any,
        "expected reconcile to reuse items from the keep-alive bucket when scrolling back"
    );
    assert!(
        attached_frames_after_detach >= 2,
        "expected the reused row products to survive reattachment and one following frame"
    );
    assert!(
        raw_attached_frames_after_detach >= 2,
        "expected the raw accepted root to survive reattachment and one following frame (attached_frames={raw_attached_frames_after_detach})"
    );
    assert!(
        dispatched_after_reattach,
        "expected command dispatch after the retained row survived a following attached frame"
    );
}

#[test]
fn retained_virtual_list_reconcile_waits_for_authoritative_viewport_before_consuming_pending() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(50.0)),
    );
    let mut text = FakeTextService::default();

    fn build_tree(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
    ) -> AnyElement {
        let mut cache = crate::element::ViewCacheProps::default();
        cache.layout.size.width = crate::element::Length::Fill;
        cache.layout.size.height = crate::element::Length::Fill;
        cache.cache_key = 1;

        cx.view_cache(cache, move |cx| {
            let list_layout = crate::element::LayoutStyle {
                size: crate::element::SizeStyle {
                    width: crate::element::Length::Fill,
                    height: crate::element::Length::Fill,
                    ..Default::default()
                },
                overflow: crate::element::Overflow::Clip,
                ..Default::default()
            };

            let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
                Arc::new(|i| i as crate::ItemKey);
            let row: crate::windowed_surface_host::RetainedVirtualListRowFn =
                Arc::new(|cx, i| cx.text(format!("row {i}")));

            vec![cx.virtual_list_keyed_retained_with_layout(
                list_layout,
                100,
                crate::element::VirtualListOptions::new(Px(10.0), 0),
                scroll_handle,
                key_at,
                row,
            )]
        })
    }

    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-virt-pending-reconcile-awaits-viewport",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);

    let cache_node = ui.children(root)[0];
    let list_node = ui.children(cache_node)[0];
    let list_element = app
        .with_global_mut(
            crate::declarative::frame::ElementFrame::default,
            |frame, _app| {
                frame
                    .windows
                    .get(&window)
                    .and_then(|w| w.instances.get(list_node))
                    .map(|record| record.element)
            },
        )
        .expect("expected retained virtual list element");

    crate::elements::with_virtual_list_state(&mut app, window, list_element, |state| {
        state.viewport_h = Px(0.0);
        state.window_range = None;
        state.render_window_range = None;
        state.has_final_viewport = false;
    });
    crate::elements::with_window_state(&mut app, window, |window_state| {
        window_state.mark_retained_virtual_list_needs_reconcile(
            list_element,
            crate::tree::UiDebugRetainedVirtualListReconcileKind::Escape,
        );
    });

    app.advance_frame();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-virt-pending-reconcile-awaits-viewport",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);
    assert!(
        ui.debug_retained_virtual_list_reconciles().is_empty(),
        "expected pending reconcile to defer while viewport/window range are still unavailable"
    );

    app.advance_frame();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-virt-pending-reconcile-awaits-viewport",
        |cx| vec![build_tree(cx, &scroll_handle)],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);

    assert!(
        ui.debug_retained_virtual_list_reconciles()
            .iter()
            .any(|r| r.element == list_element
                && r.reconcile_kind
                    == crate::tree::UiDebugRetainedVirtualListReconcileKind::Escape),
        "expected deferred retained-host reconcile to survive the viewport-unknown frame and complete once layout produced an authoritative viewport"
    );
}

#[test]
fn retained_virtual_list_host_updates_window_without_rerendering_view_cache_root() {
    struct PostLayoutGlobalProbe;

    #[derive(Default)]
    struct CapturedIds {
        cache_root: Option<crate::elements::GlobalElementId>,
        boundaries: std::collections::HashMap<usize, crate::elements::GlobalElementId>,
        rows: std::collections::HashMap<usize, crate::elements::GlobalElementId>,
        layout_query_regions: std::collections::HashMap<usize, crate::elements::GlobalElementId>,
        observe_rows: bool,
    }

    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(30.0)),
    );
    let mut text = FakeTextService::default();
    let captured_ids = Arc::new(std::sync::Mutex::new(CapturedIds::default()));

    fn build_list(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        captured_ids: &Arc<std::sync::Mutex<CapturedIds>>,
    ) -> AnyElement {
        let mut options = crate::element::VirtualListOptions::new(Px(10.0), 0);
        options.measure_mode = crate::element::VirtualListMeasureMode::Fixed;
        let mut layout = crate::element::LayoutStyle::default();
        layout.size.height = crate::element::Length::Fill;

        {
            let mut captured = captured_ids.lock().expect("capture cache root");
            captured.cache_root = Some(cx.root_id());
        }

        let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
            Arc::new(|i| i as crate::ItemKey);

        let row_ids = Arc::clone(captured_ids);
        let row: crate::windowed_surface_host::RetainedVirtualListRowFn =
            Arc::new(move |cx, index| {
                let boundary = cx.root_id();
                row_ids
                    .lock()
                    .expect("capture retained row boundary")
                    .boundaries
                    .insert(index, boundary);
                let mut style = crate::element::LayoutStyle::default();
                style.size.height = crate::element::Length::Px(Px(10.0));
                let row_ids = Arc::clone(&row_ids);
                let region_ids = Arc::clone(&row_ids);
                let observation_ids = Arc::clone(&row_ids);
                let element = cx.layout_query_region_with_id(
                    crate::element::LayoutQueryRegionProps {
                        name: Some(Arc::<str>::from(format!("Row {index}"))),
                        ..Default::default()
                    },
                    move |cx, region_id| {
                        region_ids
                            .lock()
                            .expect("capture layout-query region id")
                            .layout_query_regions
                            .insert(index, region_id);
                        vec![cx.semantics_with_id(
                            crate::element::SemanticsProps {
                                role: fret_core::SemanticsRole::ListItem,
                                label: Some(Arc::<str>::from(format!("Row {index}"))),
                                ..Default::default()
                            },
                            move |cx, id| {
                                row_ids
                                    .lock()
                                    .expect("capture row id")
                                    .rows
                                    .insert(index, id);
                                vec![cx.container(
                                    crate::element::ContainerProps {
                                        layout: style,
                                        ..Default::default()
                                    },
                                    |cx| vec![cx.text(format!("Row {index}"))],
                                )]
                            },
                        )]
                    },
                );
                let observation = {
                    let captured = observation_ids.lock().expect("capture row observations");
                    captured.observe_rows.then(|| {
                        *captured
                            .layout_query_regions
                            .get(&index)
                            .expect("post-layout layout-query region")
                    })
                };
                if let Some(region) = observation {
                    cx.observe_global::<PostLayoutGlobalProbe>(Invalidation::HitTest);
                    let _ = cx.environment_scale_factor(Invalidation::Paint);
                    cx.observe_layout_query_region(region, Invalidation::Layout);
                }
                element
            });

        cx.virtual_list_keyed_retained_with_layout(
            layout,
            200,
            options,
            scroll_handle,
            Arc::clone(&key_at),
            Arc::clone(&row),
        )
    }

    fn build_cached_list(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        captured_ids: &Arc<std::sync::Mutex<CapturedIds>>,
        renders: Option<Arc<AtomicUsize>>,
    ) -> AnyElement {
        cx.view_cache(crate::element::ViewCacheProps::default(), move |cx| {
            if let Some(renders) = renders.as_ref() {
                renders.fetch_add(1, Ordering::SeqCst);
            }
            vec![build_list(cx, scroll_handle, captured_ids)]
        })
    }

    // Virtual lists need a "viewport-known" render to mount their first visible window. Keep all
    // frames on the same `view_cache` helper callsite so this test exercises one stable cache root.
    for _frame in 0..2 {
        let scroll_handle = scroll_handle.clone();
        let captured_ids = Arc::clone(&captured_ids);
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-003",
            move |cx| vec![build_cached_list(cx, &scroll_handle, &captured_ids, None)],
        );

        ui.set_root(root_node);
        ui.request_semantics_snapshot();
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut text, bounds, &mut scene, 1.0);
        app.advance_frame();
    }

    ui.set_view_cache_enabled(true);
    let renders = Arc::new(AtomicUsize::new(0));

    // Establish cache-hit steady state: the view-cache closure should only run once.
    for _frame in 0..6 {
        let renders = Arc::clone(&renders);
        let scroll_handle = scroll_handle.clone();
        let captured_ids = Arc::clone(&captured_ids);
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-003",
            move |cx| {
                vec![build_cached_list(
                    cx,
                    &scroll_handle,
                    &captured_ids,
                    Some(renders),
                )]
            },
        );

        ui.set_root(root_node);
        ui.request_semantics_snapshot();
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut text, bounds, &mut scene, 1.0);
        app.advance_frame();
    }

    let baseline_renders = renders.load(Ordering::SeqCst);
    assert!(
        baseline_renders <= 2,
        "expected view-cache warmup to stabilize quickly (renders={baseline_renders})"
    );

    let (cache_root_before_scroll, layout_query_regions_before_scroll) = {
        let cache_root = captured_ids
            .lock()
            .expect("captured ids before scroll")
            .cache_root
            .expect("cache root id before scroll");
        let regions = crate::elements::with_window_state(&mut app, window, |window_state| {
            window_state
                .view_cache_layout_query_regions_for_root(cache_root)
                .expect("layout-query membership before scroll")
        });
        (cache_root, regions)
    };
    assert!(
        !layout_query_regions_before_scroll.is_empty(),
        "expected cached visible rows to register layout-query regions"
    );

    let (vlist_element, vlist_instances) =
        crate::declarative::with_window_frame(&mut app, window, |window_frame| {
            let window_frame = window_frame?;
            let vlists = window_frame
                .instances
                .iter()
                .filter_map(|(_, record)| {
                    matches!(
                        record.instance,
                        crate::declarative::frame::ElementInstance::VirtualList(_)
                    )
                    .then_some(record.element)
                })
                .collect::<Vec<_>>();
            Some(vlists)
        })
        .map(|vlists| {
            let first = *vlists.first().expect("virtual list instance");
            (first, vlists.len())
        })
        .expect("window frame");
    assert_eq!(
        vlist_instances, 1,
        "expected a single virtual list instance"
    );

    assert!(
        crate::elements::has_element_state::<
            crate::windowed_surface_host::RetainedVirtualListHostMarker,
        >(&mut app, window, vlist_element),
        "expected retained virtual list host marker state to exist"
    );

    let vlist_node =
        crate::declarative::node_for_element_in_window_frame(&mut app, window, vlist_element)
            .expect("virtual list node exists");

    let bound = crate::declarative::frame::bound_elements_for_scroll_handle(
        &mut app,
        window,
        scroll_handle.base_handle().binding_key(),
    );
    assert!(
        bound.contains(&vlist_element),
        "expected the virtual list element to be bound to the scroll handle (bound={bound:?})"
    );

    let (registry_frame_id, registry_handles, registry_by_handle) = app.with_global_mut_untracked(
        crate::declarative::frame::ScrollHandleRegistry::default,
        |registry, _| {
            let window_registry = registry
                .windows
                .get(&window)
                .expect("scroll handle registry window");
            (
                window_registry.frame_id,
                window_registry.handles.len(),
                window_registry.by_handle.len(),
            )
        },
    );
    assert!(
        registry_handles > 0,
        "expected scroll handle registry to have handles after warmup (frame_id={registry_frame_id:?}, handles={registry_handles}, by_handle={registry_by_handle})"
    );

    captured_ids
        .lock()
        .expect("enable post-layout row observations")
        .observe_rows = true;

    // Jump outside the previously rendered overscan window (e.g. 0..=2 -> 3..=5).
    //
    // Use a relative delta so we guarantee an actual offset change even if a previous frame
    // adjusted the handle internally (e.g. clamping).
    let prev_offset = scroll_handle.offset();
    let prev_revision = scroll_handle.revision();
    let next_offset = Px(prev_offset.y.0 + 30.0);
    scroll_handle.set_offset(fret_core::Point::new(prev_offset.x, next_offset));
    assert_ne!(
        scroll_handle.revision(),
        prev_revision,
        "expected set_offset to bump the scroll handle revision (prev_offset={prev_offset:?}, next_offset={:?})",
        scroll_handle.offset(),
    );

    let expected_start = (next_offset.0 / 10.0) as usize;
    let boundary_window_range = crate::virtual_list::VirtualRange {
        start_index: expected_start,
        end_index: expected_start + 2,
        overscan: 0,
        count: 200,
    };
    ui.set_virtual_list_prepaint_window(
        vlist_node,
        crate::tree::VirtualListPrepaintWindowOutput {
            element: vlist_element,
            axis: fret_core::Axis::Vertical,
            len: 200,
            items_revision: 0,
            measure_mode: crate::element::VirtualListMeasureMode::Fixed,
            overscan: 0,
            estimate_row_height: Px(10.0),
            gap: Px(0.0),
            scroll_margin: Px(0.0),
            visible_range: Some(boundary_window_range),
            window_range: Some(boundary_window_range),
            viewport: Px(30.0),
            offset: next_offset,
            window_shift_kind: crate::tree::UiDebugVirtualListWindowShiftKind::Escape,
        },
    );
    crate::elements::with_virtual_list_state(&mut app, window, vlist_element, |state| {
        let stale = crate::virtual_list::VirtualRange {
            start_index: 0,
            end_index: 199,
            overscan: 0,
            count: 200,
        };
        state.window_range = Some(stale);
        state.render_window_range = Some(stale);
    });
    crate::elements::with_window_state(&mut app, window, |window_state| {
        window_state.test_schedule_retained_virtual_list_dual_seed_fault(vlist_element);
        window_state.mark_retained_virtual_list_needs_reconcile(
            vlist_element,
            crate::tree::UiDebugRetainedVirtualListReconcileKind::Escape,
        );
    });

    let mut renders_after_scroll_frames: Vec<usize> = Vec::new();
    for _frame in 0..2 {
        let renders_for_closure = Arc::clone(&renders);
        let scroll_handle = scroll_handle.clone();
        let captured_ids_for_render = Arc::clone(&captured_ids);
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-virt-003",
            move |cx| {
                vec![build_cached_list(
                    cx,
                    &scroll_handle,
                    &captured_ids_for_render,
                    Some(renders_for_closure),
                )]
            },
        );
        if renders_after_scroll_frames.is_empty() {
            assert_eq!(
                ui.resolve_live_attached_node_for_element_seeded(vlist_element, None),
                None,
                "the production-path fault must remove both normal identity seeds before frame fallback"
            );
            crate::elements::with_window_state(&mut app, window, |window_state| {
                assert_eq!(
                    window_state
                        .node_entry(vlist_element)
                        .map(|entry| entry.node),
                    Some(vlist_node),
                    "the frame index must reseed the live retained host during the faulted reconcile"
                );
            });
        }
        ui.set_root(root_node);
        ui.request_semantics_snapshot();
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut text, bounds, &mut scene, 1.0);
        renders_after_scroll_frames.push(renders.load(Ordering::SeqCst));

        #[cfg(feature = "diagnostics")]
        if _frame == 0 {
            let synthetic_boundaries = captured_ids
                .lock()
                .expect("captured retained row boundaries")
                .boundaries
                .values()
                .copied()
                .collect::<std::collections::HashSet<_>>();
            app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _| {
                let snapshot = runtime
                    .diagnostics_snapshot(window)
                    .expect("post-layout row diagnostics");
                assert!(
                    !snapshot
                        .observed_globals
                        .iter()
                        .any(|(element, _)| synthetic_boundaries.contains(element))
                        && !snapshot
                            .observed_environment
                            .iter()
                            .any(|entry| synthetic_boundaries.contains(&entry.element))
                        && !snapshot
                            .observed_layout_queries
                            .iter()
                            .any(|entry| synthetic_boundaries.contains(&entry.element)),
                    "synthetic retained-row boundaries must never own observations"
                );
                assert!(
                    snapshot.observed_globals.iter().any(|(element, deps)| {
                        *element == vlist_element
                            && deps
                                .iter()
                                .any(|(_, invalidation)| *invalidation == Invalidation::HitTest)
                    }),
                    "post-layout global observations must belong to the mounted list host"
                );
                assert!(
                    snapshot.observed_environment.iter().any(|entry| {
                        entry.element == vlist_element
                            && entry.keys.iter().any(|key| {
                                key.key.as_ref() == "scale_factor"
                                    && key.invalidation == Invalidation::Paint
                            })
                    }),
                    "post-layout environment observations must belong to the mounted list host"
                );
                assert!(
                    snapshot.observed_layout_queries.iter().any(|entry| {
                        entry.element == vlist_element
                            && entry
                                .regions
                                .iter()
                                .any(|region| region.invalidation == Invalidation::Layout)
                    }),
                    "post-layout layout-query observations must belong to the mounted list host"
                );
            });
        }

        app.advance_frame();
    }

    assert_eq!(
        renders_after_scroll_frames.len(),
        2,
        "expected two scroll frames"
    );
    crate::elements::with_window_state(&mut app, window, |window_state| {
        assert_eq!(
            window_state
                .node_entry(vlist_element)
                .map(|entry| entry.node),
            Some(vlist_node),
            "the frame index must reseed the live retained host after a ViewCache hit omits its NodeEntry"
        );
    });
    assert_eq!(
        renders_after_scroll_frames[0], renders_after_scroll_frames[1],
        "expected scroll frames to stabilize after the first frame (renders_after_scroll_frames={renders_after_scroll_frames:?})"
    );
    assert!(
        renders_after_scroll_frames[1] <= baseline_renders.saturating_add(1),
        "expected retained host reconciliation to avoid repeated rerendering the cache root (baseline_renders={baseline_renders}, renders_after_scroll_frames={renders_after_scroll_frames:?})"
    );

    let vlist_node =
        crate::declarative::node_for_element_in_window_frame(&mut app, window, vlist_element)
            .expect("virtual list node exists after scroll reconcile");
    let (visible_indices, frame_children_len, ui_children_len): (Vec<usize>, usize, usize) =
        crate::declarative::with_window_frame(&mut app, window, |window_frame| {
            let window_frame = window_frame?;
            let record = window_frame.instances.get(vlist_node)?;
            let crate::declarative::frame::ElementInstance::VirtualList(props) = &record.instance
            else {
                return None;
            };
            let visible_indices = props
                .visible_items
                .iter()
                .map(|item| item.index)
                .collect::<Vec<_>>();
            let frame_children_len = window_frame
                .children
                .get(vlist_node)
                .map(|c| c.len())
                .unwrap_or(0);
            Some((
                visible_indices,
                frame_children_len,
                ui.children(vlist_node).len(),
            ))
        })
        .expect("window frame");

    assert!(
        !visible_indices.is_empty(),
        "expected virtual list to have visible items after scroll (expected_start={expected_start}, ui_children_len={ui_children_len}, frame_children_len={frame_children_len})"
    );
    let expected_indices =
        (boundary_window_range.start_index..=boundary_window_range.end_index).collect::<Vec<_>>();
    assert_eq!(
        visible_indices, expected_indices,
        "expected retained reconcile to consume the precise boundary-owned prepaint window instead of the intentionally stale VirtualListState window"
    );
    assert!(
        visible_indices.contains(&expected_start),
        "expected the reconciled window to include index {expected_start} (visible_indices={visible_indices:?})"
    );
    assert!(
        visible_indices.contains(&(expected_start + 1)),
        "expected the reconciled window to include index {} (visible_indices={visible_indices:?})",
        expected_start + 1
    );
    assert!(
        visible_indices.contains(&(expected_start + 2)),
        "expected the reconciled window to include index {} (visible_indices={visible_indices:?})",
        expected_start + 2
    );

    let (cache_root, expected_row_membership, expected_layout_query_membership) = {
        let captured = captured_ids.lock().expect("captured row ids");
        (
            captured.cache_root.expect("cache root id"),
            expected_indices
                .iter()
                .map(|index| {
                    (
                        *index,
                        *captured
                            .rows
                            .get(index)
                            .expect("captured id for expected row"),
                    )
                })
                .collect::<Vec<_>>(),
            expected_indices
                .iter()
                .map(|index| {
                    (
                        *index,
                        *captured
                            .layout_query_regions
                            .get(index)
                            .expect("captured layout-query id for expected row"),
                    )
                })
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(cache_root, cache_root_before_scroll);
    let expected_layout_query_regions = expected_layout_query_membership
        .iter()
        .map(|(_, region)| *region)
        .collect::<std::collections::HashSet<_>>();
    let stale_layout_query_regions = layout_query_regions_before_scroll
        .iter()
        .copied()
        .filter(|region| !expected_layout_query_regions.contains(region))
        .collect::<Vec<_>>();
    assert!(
        !stale_layout_query_regions.is_empty(),
        "expected the retained reconcile to remove at least one old visible layout-query region"
    );

    app.with_global_mut(crate::elements::ElementRuntime::new, |runtime, _app| {
        let window_state = runtime.for_window_mut(window);
        let elements = window_state
            .view_cache_elements_for_root(cache_root)
            .expect("expected cache-root membership after retained-host reconcile");

        for (index, row_id) in &expected_row_membership {
            assert!(
                elements.contains(row_id),
                "expected cache-root membership to refresh after retained-host reconcile; missing row index {index} id {row_id:?} from {elements:?}"
            );
        }

        let actual_regions = window_state
            .view_cache_layout_query_regions_for_root(cache_root)
            .expect("expected layout-query membership after retained-host reconcile");
        assert_eq!(
            actual_regions.iter().copied().collect::<std::collections::HashSet<_>>(),
            expected_layout_query_regions,
            "expected retained reconcile to replace cache-root layout-query membership from the authoritative post-reconcile subtree"
        );
        for (index, region) in &expected_layout_query_membership {
            assert!(
                window_state.layout_query_region_revision(*region) > 0,
                "expected newly attached or preserved row {index} layout-query region to have a live revision"
            );
        }
        for stale_region in &stale_layout_query_regions {
            assert!(
                !actual_regions.contains(stale_region),
                "removed row layout-query region {stale_region:?} must not remain in cache membership"
            );
        }
    });

    let cache_node =
        crate::declarative::node_for_element_in_window_frame(&mut app, window, cache_root)
            .expect("cache root node exists after retained-host reconcile");
    let cache_reusable_before_settle = ui.should_reuse_view_cache_node(cache_node);
    assert!(
        cache_reusable_before_settle,
        "expected cache root to remain reusable before the retained virtual-list settle frame (layout_invalidated={}, subtree_dirty={}, subtree_dirty_count={}, needs_rerender={})",
        ui.node_layout_invalidated(cache_node),
        ui.node_subtree_layout_dirty(cache_node),
        ui.node_subtree_layout_dirty_count(cache_node),
        ui.view_cache_node_needs_rerender(cache_node)
    );

    let renders_before_settle = renders.load(Ordering::SeqCst);
    crate::virtual_list::debug_reset_virtual_list_layout_in_calls();
    let renders_for_closure = Arc::clone(&renders);
    let scroll_handle = scroll_handle.clone();
    let captured_ids = Arc::clone(&captured_ids);
    let root_node = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-virt-003",
        move |cx| {
            vec![build_cached_list(
                cx,
                &scroll_handle,
                &captured_ids,
                Some(renders_for_closure),
            )]
        },
    );
    ui.set_root(root_node);
    ui.request_semantics_snapshot();
    ui.layout_all(&mut app, &mut text, bounds, 1.0);

    let cache_root_stats_after_settle = ui.debug_cache_root_stats();
    assert_eq!(
        renders.load(Ordering::SeqCst),
        renders_before_settle,
        "expected the retained virtual-list scroll settle frame to keep the cache root as a hit (cache_root_stats_after_settle={cache_root_stats_after_settle:?})"
    );
    assert_eq!(
        crate::virtual_list::debug_virtual_list_layout_in_calls(),
        0,
        "expected the retained virtual-list scroll settle frame to skip clean child layout-in calls"
    );
    crate::elements::with_window_state(&mut app, window, |window_state| {
        for stale_region in &stale_layout_query_regions {
            assert_eq!(
                window_state.layout_query_region_revision(*stale_region),
                0,
                "removed row layout-query region {stale_region:?} must be destroyed after one complete absent frame"
            );
        }
        for (index, region) in &expected_layout_query_membership {
            assert!(
                window_state.layout_query_region_revision(*region) > 0,
                "current row {index} layout-query region must survive the cache-hit settle frame"
            );
        }
    });
    #[cfg(feature = "diagnostics")]
    app.with_global_mut(crate::elements::ElementRuntime::new, |runtime, _app| {
        let snapshot = runtime
            .diagnostics_snapshot(window)
            .expect("window diagnostics after retained reconcile settle");
        let diagnostic_regions = snapshot
            .layout_query_regions
            .iter()
            .map(|region| region.region)
            .collect::<std::collections::HashSet<_>>();
        for (_, region) in &expected_layout_query_membership {
            assert!(
                diagnostic_regions.contains(region),
                "current layout-query region {region:?} must remain visible in typed diagnostics"
            );
        }
        for stale_region in &stale_layout_query_regions {
            assert!(
                !diagnostic_regions.contains(stale_region),
                "destroyed layout-query region {stale_region:?} must not survive in diagnostics"
            );
        }
    });
}

#[test]
fn retained_fixed_virtual_list_skips_clean_child_layout_in_on_steady_frame() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);
    ui.set_view_cache_enabled(true);
    ui.set_debug_enabled(true);

    let scroll_handle = crate::scroll::VirtualListScrollHandle::new();
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(200.0), Px(50.0)),
    );
    let mut text = FakeTextService::default();

    let render_calls = Arc::new(AtomicUsize::new(0));

    fn build_tree(
        cx: &mut ElementContext<'_>,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        render_calls: Arc<AtomicUsize>,
    ) -> AnyElement {
        cx.view_cache(crate::element::ViewCacheProps::default(), move |cx| {
            render_calls.fetch_add(1, Ordering::SeqCst);

            let mut list_layout = crate::element::LayoutStyle::default();
            list_layout.size.width = crate::element::Length::Fill;
            list_layout.size.height = crate::element::Length::Fill;
            list_layout.overflow = crate::element::Overflow::Clip;

            let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn =
                Arc::new(|i| i as crate::ItemKey);
            let row: crate::windowed_surface_host::RetainedVirtualListRowFn = Arc::new(|cx, _| {
                let mut style = crate::element::LayoutStyle::default();
                style.size.height = crate::element::Length::Px(Px(10.0));
                cx.container(
                    crate::element::ContainerProps {
                        layout: style,
                        ..Default::default()
                    },
                    |cx| vec![cx.text("row")],
                )
            });

            vec![cx.virtual_list_keyed_retained_with_layout(
                list_layout,
                100,
                crate::element::VirtualListOptions::fixed(Px(10.0), 0),
                scroll_handle,
                key_at,
                row,
            )]
        })
    }

    for _ in 0..5 {
        let root = render_root(
            &mut ui,
            &mut app,
            &mut text,
            window,
            bounds,
            "retained-fixed-vlist-clean-layout-skip",
            |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
        );
        ui.set_root(root);
        ui.layout_all(&mut app, &mut text, bounds, 1.0);
        app.advance_frame();
    }

    let calls_before = render_calls.load(Ordering::SeqCst);
    crate::virtual_list::debug_reset_virtual_list_layout_in_calls();
    let root = render_root(
        &mut ui,
        &mut app,
        &mut text,
        window,
        bounds,
        "retained-fixed-vlist-clean-layout-skip",
        |cx| vec![build_tree(cx, &scroll_handle, Arc::clone(&render_calls))],
    );
    ui.set_root(root);
    ui.layout_all(&mut app, &mut text, bounds, 1.0);

    assert_eq!(
        render_calls.load(Ordering::SeqCst),
        calls_before,
        "expected the view-cache root to be a cache hit on the steady frame"
    );
    assert_eq!(
        crate::virtual_list::debug_virtual_list_layout_in_calls(),
        0,
        "expected fixed retained virtual list to skip clean child layout-in calls on the steady frame"
    );
}
