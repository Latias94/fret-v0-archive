use super::*;

#[test]
fn element_state_does_not_resurrect_after_one_unrendered_frame() {
    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();

    let observed = Arc::new(std::sync::Mutex::new(Vec::<u64>::new()));
    let mut root: Option<NodeId> = None;

    for frame in 0..4 {
        let observed = observed.clone();
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "element-state-no-resurrection",
            move |cx| {
                if frame == 0 || frame == 3 {
                    let leaf = cx.named("leaf", |cx| cx.text("leaf"));
                    let value = cx.state_for(
                        leaf.id,
                        || 0u64,
                        |value| {
                            *value = value.saturating_add(1);
                            *value
                        },
                    );
                    observed.lock().unwrap().push(value);
                    vec![leaf]
                } else {
                    vec![]
                }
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
    }

    assert_eq!(
        *observed.lock().unwrap(),
        vec![1, 1],
        "state without an explicit owner or cache must not resurrect after an unrendered frame"
    );
}

#[test]
fn unrendered_element_state_drops_at_the_next_frame_boundary() {
    struct DropProbe(Arc<std::sync::atomic::AtomicUsize>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    let mut app = TestHost::new();
    let mut ui: UiTree = UiTree::new();
    let window = AppWindowId::default();
    ui.set_window(window);

    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(240.0), Px(120.0)),
    );
    let mut services = FakeTextService::default();

    let drops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut root: Option<NodeId> = None;

    for frame in 0..3 {
        let state_drops = drops.clone();
        let root_node = render_root(
            &mut ui,
            &mut app,
            &mut services,
            window,
            bounds,
            "element-state-drop-boundary",
            move |cx| {
                if frame == 0 {
                    let leaf = cx.named("leaf", |cx| cx.text("leaf"));
                    cx.state_for(leaf.id, || DropProbe(state_drops), |_| {});
                    vec![leaf]
                } else {
                    vec![]
                }
            },
        );

        root.get_or_insert(root_node);
        if frame == 0 {
            ui.set_root(root_node);
        }
        ui.layout_all(&mut app, &mut services, bounds, 1.0);
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);

        let expected_drops = usize::from(frame == 2);
        assert_eq!(
            drops.load(std::sync::atomic::Ordering::SeqCst),
            expected_drops,
            "unrendered state must drop when the following frame begins"
        );
        app.advance_frame();
    }
}
